// SPDX-License-Identifier: GPL-3.0-or-later

use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProperties {
    owner: Option<String>,
    group: Option<String>,
    uid: u32,
    gid: u32,
    mode: u32,
    identity: FileIdentity,
    can_change_permissions: bool,
}

#[derive(Deserialize, PartialEq, Serialize)]
pub struct FileIdentity {
    device: String,
    inode: String,
}

#[derive(Deserialize)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct PermissionEdit {
    identity: FileIdentity,
    changed: u32,
}

#[derive(Deserialize)]
#[serde(untagged)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum ExecutableMode {
    Toggle(bool),
    Bits(u32),
}

#[cfg(target_os = "linux")]
pub(super) fn strip_trailing_separators(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/"
    } else {
        trimmed
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertiesMetadata {
    path: String,
    name: String,
    ext: Option<String>,
    size: u64,
    allocated_size: u64,
    is_dir: bool,
    is_file: bool,
    link_target: Option<String>,
    created_time: u64,
    modified_time: u64,
    accessed_time: u64,
}

#[derive(Deserialize)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct RecursivePermissions {
    files: u32,
    folders: u32,
}

#[derive(Serialize)]
pub struct PermissionFailure {
    path: String,
    message: String,
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{
        strip_trailing_separators, ExecutableMode, FileIdentity, FileProperties, PermissionEdit,
        PermissionFailure, PropertiesMetadata, RecursivePermissions,
    };
    use crate::system_integration::linux_fs::{fd_path, mount_id, open_entry};
    use crate::utils::{allocated_file_bytes, metadata_times_unix_ms, path_extension_lowercase};
    use nix::unistd::{Gid, Group, Uid, User};
    use std::{
        fs::{self, File, Metadata, Permissions},
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::{Path, PathBuf},
    };

    const CHMOD_BITS: u32 = 0o7777;
    const EXECUTE_BITS: u32 = 0o111;
    const ITEM_CHANGED: &str = "file-properties-changed";

    pub(super) fn metadata(path: String) -> Result<PropertiesMetadata, String> {
        let path = strip_trailing_separators(&path).to_owned();
        let entry = Path::new(&path);
        let describe = |error| format!("{}: {error}", entry.display());
        let metadata = fs::symlink_metadata(entry).map_err(describe)?;
        let name = entry
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&path)
            .to_owned();
        let link_target = metadata
            .is_symlink()
            .then(|| fs::read_link(entry).map(|target| target.to_string_lossy().into_owned()))
            .transpose()
            .map_err(describe)?;
        let (modified_time, accessed_time, created_time) = metadata_times_unix_ms(&metadata);
        Ok(PropertiesMetadata {
            name,
            ext: path_extension_lowercase(entry),
            path,
            size: metadata.len(),
            allocated_size: allocated_file_bytes(&metadata),
            is_dir: metadata.is_dir(),
            is_file: metadata.is_file(),
            link_target,
            created_time,
            modified_time,
            accessed_time,
        })
    }

    fn identity(metadata: &Metadata) -> FileIdentity {
        FileIdentity {
            device: metadata.dev().to_string(),
            inode: metadata.ino().to_string(),
        }
    }

    pub(super) fn get(path: &Path) -> Result<FileProperties, String> {
        let metadata =
            fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let uid = metadata.uid();
        let gid = metadata.gid();
        let mode = metadata.mode() & CHMOD_BITS;

        let owner = User::from_uid(Uid::from_raw(uid))
            .ok()
            .flatten()
            .map(|user| user.name);
        let group = Group::from_gid(Gid::from_raw(gid))
            .ok()
            .flatten()
            .map(|group| group.name);

        Ok(FileProperties {
            owner,
            group,
            uid,
            gid,
            mode,
            identity: identity(&metadata),
            can_change_permissions: Uid::effective().is_root() || Uid::effective().as_raw() == uid,
        })
    }

    fn open_for_edit(
        path: &Path,
        edit: Option<&PermissionEdit>,
    ) -> Result<(File, Metadata), String> {
        let (file, metadata) = open_entry(path).map_err(|error| {
            if edit.is_some() && error.kind() == std::io::ErrorKind::NotFound {
                ITEM_CHANGED.to_owned()
            } else {
                format!("{}: {error}", path.display())
            }
        })?;
        if edit.is_some_and(|edit| edit.identity != identity(&metadata)) {
            return Err(ITEM_CHANGED.into());
        }
        Ok((file, metadata))
    }

    fn merge_mode(metadata: &Metadata, wanted: u32, changed: u32) -> u32 {
        (metadata.mode() & CHMOD_BITS & !changed) | (wanted & changed)
    }

    fn chmod(file: &File, mode: u32) -> std::io::Result<()> {
        // O_PATH pins the file during chmod and also works on files with no read permissions.
        fs::set_permissions(fd_path(file), Permissions::from_mode(mode))
    }

    struct PermissionWalk {
        mount: u64,
        modes: RecursivePermissions,
        failures: Vec<PermissionFailure>,
    }

    impl PermissionWalk {
        fn record(&mut self, path: &Path, error: std::io::Error) {
            self.failures.push(PermissionFailure {
                path: path.to_string_lossy().into_owned(),
                message: error.to_string(),
            });
        }

        fn visit(&mut self, file: &File, metadata: &Metadata, path: &Path) {
            if metadata.is_symlink() {
                return;
            }
            match mount_id(file) {
                Ok(id) if id == self.mount => {}
                Ok(_) => return,
                Err(error) => {
                    self.record(path, error);
                    return;
                }
            }
            let mode = if metadata.is_dir() {
                (self.modes.folders & 0o777) | (metadata.mode() & 0o3000)
            } else {
                self.modes.files & 0o777
            };
            let chmod_first = metadata.is_dir() && mode & 0o500 == 0o500;
            if chmod_first {
                if let Err(error) = chmod(file, mode) {
                    self.record(path, error);
                }
            }
            if metadata.is_dir() {
                if let Err(error) = self.children(file, path) {
                    self.record(path, error);
                }
            }
            if !chmod_first {
                if let Err(error) = chmod(file, mode) {
                    self.record(path, error);
                }
            }
        }

        fn children(&mut self, directory: &File, path: &Path) -> std::io::Result<()> {
            for entry in fs::read_dir(fd_path(directory))? {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        self.record(path, error);
                        continue;
                    }
                };
                let display = path.join(entry.file_name());
                match open_entry(&entry.path()) {
                    Ok((file, metadata)) => self.visit(&file, &metadata, &display),
                    Err(error) => self.record(&display, error),
                }
            }
            Ok(())
        }
    }

    pub(super) fn set(
        path: &Path,
        mode: u32,
        recursive: Option<RecursivePermissions>,
        edit: Option<PermissionEdit>,
    ) -> Result<Vec<PermissionFailure>, String> {
        if mode & !CHMOD_BITS != 0
            || recursive
                .as_ref()
                .is_some_and(|modes| (modes.files | modes.folders) & !CHMOD_BITS != 0)
        {
            return Err("Permission bits must be in the range 0000 to 7777".into());
        }
        if recursive
            .as_ref()
            .is_some_and(|modes| modes.files & !0o777 != 0)
        {
            return Err("Recursive file permissions must be in the range 0000 to 0777".into());
        }
        if edit
            .as_ref()
            .is_some_and(|edit| recursive.is_some() || edit.changed & !CHMOD_BITS != 0)
        {
            return Err("Permission edits require a single item and valid permission bits".into());
        }
        let path = path.components().collect::<PathBuf>();
        let describe = |error| format!("{}: {error}", path.display());
        let (root, metadata) = open_for_edit(&path, edit.as_ref())?;
        if metadata.is_symlink() {
            return Err(format!(
                "Cannot change permissions on a symbolic link: {}",
                path.display()
            ));
        }
        if let Some(modes) = recursive {
            let mut walk = PermissionWalk {
                mount: mount_id(&root).map_err(describe)?,
                modes,
                failures: Vec::new(),
            };
            walk.visit(&root, &metadata, &path);
            return Ok(walk.failures);
        }
        let changed = edit.map_or(CHMOD_BITS, |edit| edit.changed);
        chmod(&root, merge_mode(&metadata, mode, changed)).map_err(describe)?;
        Ok(Vec::new())
    }

    pub(super) fn set_executable(
        path: &Path,
        executable: ExecutableMode,
        edit: Option<PermissionEdit>,
    ) -> Result<(), String> {
        let describe = |error| format!("{}: {error}", path.display());
        let changed = edit.as_ref().map_or(EXECUTE_BITS, |edit| edit.changed);
        let wanted = match executable {
            ExecutableMode::Toggle(true) => EXECUTE_BITS,
            ExecutableMode::Toggle(false) => 0,
            ExecutableMode::Bits(mode) => mode,
        };
        if (wanted | changed) & !EXECUTE_BITS != 0 {
            return Err("Only execute bits can be changed by this command".into());
        }
        let (file, metadata) = open_for_edit(path, edit.as_ref())?;
        if !metadata.is_file() {
            return Err(format!("{} is not a regular file", path.display()));
        }
        chmod(&file, merge_mode(&metadata, wanted, changed)).map_err(describe)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn metadata_reads_the_link_itself_and_reports_its_target() {
            use std::os::unix::fs::symlink;

            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("link");
            symlink("missing", &path).unwrap();

            let entry = metadata(format!("{}/", path.display())).unwrap();
            assert_eq!(entry.path, path.to_str().unwrap());
            assert_eq!(entry.link_target.as_deref(), Some("missing"));
            assert_eq!(entry.size, 7);
            assert!(!entry.is_file && !entry.is_dir);
        }

        #[test]
        fn permission_edits_preserve_bits_changed_since_loading() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("file");
            fs::write(&path, []).unwrap();
            fs::set_permissions(&path, Permissions::from_mode(0o646)).unwrap();
            let edit = PermissionEdit {
                identity: get(&path).unwrap().identity,
                changed: 0o644 ^ 0o604,
            };
            set(&path, 0o604, None, Some(edit)).unwrap();
            assert_eq!(get(&path).unwrap().mode, 0o606);

            fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
            let edit = PermissionEdit {
                identity: get(&path).unwrap().identity,
                changed: 0o744 ^ 0o644,
            };
            set_executable(&path, ExecutableMode::Toggle(false), Some(edit)).unwrap();
            assert_eq!(get(&path).unwrap().mode, 0o655);

            let edit = PermissionEdit {
                identity: get(&path).unwrap().identity,
                changed: 0o655 ^ 0o754,
            };
            set_executable(&path, ExecutableMode::Bits(0o110), Some(edit)).unwrap();
            assert_eq!(get(&path).unwrap().mode, 0o754);
        }

        #[test]
        fn permission_edits_refuse_a_replaced_file() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("file");
            fs::write(&path, []).unwrap();
            let edit = PermissionEdit {
                identity: get(&path).unwrap().identity,
                changed: 0o200,
            };
            fs::rename(&path, temp.path().join("old")).unwrap();
            fs::write(&path, []).unwrap();
            fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
            assert!(
                matches!(set(&path, 0o444, None, Some(edit)), Err(error) if error == ITEM_CHANGED)
            );
            assert_eq!(get(&path).unwrap().mode, 0o644);
        }

        #[test]
        fn recursive_chmod_changes_children_but_skips_symlinks() {
            let temp = tempfile::tempdir().unwrap();
            let folder = temp.path().join("folder");
            let child = folder.join("child");
            let outside = temp.path().join("outside");
            fs::create_dir(&folder).unwrap();
            fs::write(&child, []).unwrap();
            fs::write(&outside, []).unwrap();
            fs::set_permissions(&outside, Permissions::from_mode(0o600)).unwrap();
            std::os::unix::fs::symlink(&outside, folder.join("link")).unwrap();

            let nested = folder.join("nested");
            fs::create_dir(&nested).unwrap();
            fs::set_permissions(&folder, Permissions::from_mode(0o3755)).unwrap();
            let failures = set(
                &folder,
                0,
                Some(RecursivePermissions {
                    files: 0o640,
                    folders: 0o3750,
                }),
                None,
            )
            .unwrap();
            assert!(failures.is_empty());
            assert_eq!(get(&folder).unwrap().mode, 0o3750);
            assert_eq!(get(&nested).unwrap().mode, 0o750);
            assert_eq!(get(&child).unwrap().mode, 0o640);
            set_executable(&child, ExecutableMode::Toggle(true), None).unwrap();
            assert_eq!(get(&outside).unwrap().mode, 0o600);
            set_executable(&child, ExecutableMode::Toggle(false), None).unwrap();
            assert_eq!(get(&child).unwrap().mode, 0o640);
            assert!(set(&folder.join("link"), 0o777, None, None).is_err());
            assert!(set(&folder, 0o10000, None, None).is_err());
            assert!(set(
                &folder,
                0,
                Some(RecursivePermissions {
                    files: 0o4640,
                    folders: 0o750
                }),
                None,
            )
            .is_err());
        }

        #[test]
        fn recursive_chmod_skips_other_mounts_and_collects_errors() {
            let temp = tempfile::tempdir().unwrap();
            let folder = temp.path().join("folder");
            let accessible = temp.path().join("accessible");
            fs::create_dir(&folder).unwrap();
            fs::write(&accessible, []).unwrap();
            fs::set_permissions(&accessible, Permissions::from_mode(0o600)).unwrap();
            let (file, metadata) = open_entry(&accessible).unwrap();
            let mount = mount_id(&file).unwrap();
            let mut walk = PermissionWalk {
                mount: mount + 1,
                modes: RecursivePermissions {
                    files: 0o640,
                    folders: 0o750,
                },
                failures: Vec::new(),
            };
            walk.visit(&file, &metadata, &accessible);
            assert_eq!(get(&accessible).unwrap().mode, 0o600);
            walk.mount = mount;

            if !Uid::effective().is_root() {
                let child = folder.join("child");
                fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
                fs::write(&child, []).unwrap();
                fs::set_permissions(&folder, Permissions::from_mode(0o000)).unwrap();
                let failures = set(
                    temp.path(),
                    0,
                    Some(RecursivePermissions {
                        files: 0o640,
                        folders: 0o750,
                    }),
                    None,
                )
                .unwrap();
                assert!(failures.is_empty());
                assert_eq!(get(&folder).unwrap().mode, 0o750);
                assert_eq!(get(&child).unwrap().mode, 0o640);
            } else {
                walk.visit(&file, &metadata, &accessible);
            }
            assert_eq!(get(&accessible).unwrap().mode, 0o640);
        }
    }
}

#[tauri::command]
pub async fn get_properties_metadata(
    paths: Vec<String>,
) -> Result<Vec<Result<PropertiesMetadata, String>>, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        paths.into_iter().map(linux::metadata).collect()
    })
    .await
    .map_err(|error| error.to_string());
    #[cfg(not(target_os = "linux"))]
    {
        let _ = paths;
        Err("Use the native Properties dialog on this platform".into())
    }
}

#[tauri::command]
pub async fn get_file_properties(path: String) -> Result<FileProperties, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        linux::get(std::path::Path::new(strip_trailing_separators(&path)))
    })
    .await
    .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        Err("Use the native Properties dialog on this platform".into())
    }
}

#[tauri::command]
pub async fn set_file_permissions(
    path: String,
    mode: u32,
    recursive: Option<RecursivePermissions>,
    edit: Option<PermissionEdit>,
) -> Result<Vec<PermissionFailure>, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        linux::set(
            std::path::Path::new(strip_trailing_separators(&path)),
            mode,
            recursive,
            edit,
        )
    })
    .await
    .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, mode, recursive, edit);
        Err("Changing Unix permissions is unsupported on this platform".into())
    }
}

#[tauri::command]
pub async fn set_file_executable(
    path: String,
    executable: ExecutableMode,
    edit: Option<PermissionEdit>,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        linux::set_executable(
            std::path::Path::new(strip_trailing_separators(&path)),
            executable,
            edit,
        )
    })
    .await
    .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, executable, edit);
        Err("Setting Unix executable permissions is unsupported on this platform".into())
    }
}
