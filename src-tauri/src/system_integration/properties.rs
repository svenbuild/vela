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
    symbolic_mode: String,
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
    use super::{FileProperties, PermissionFailure, RecursivePermissions};
    use crate::system_integration::linux_fs::{fd_path, mount_id, open_entry};
    use nix::unistd::{Gid, Group, Uid, User};
    use std::{
        fs::{self, File, Metadata, Permissions},
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::{Path, PathBuf},
    };

    const CHMOD_BITS: u32 = 0o7777;

    fn symbolic_mode(mode: u32) -> String {
        let mut text = String::with_capacity(9);
        for (shift, special, set, unset) in [
            (6, 0o4000, 's', 'S'),
            (3, 0o2000, 's', 'S'),
            (0, 0o1000, 't', 'T'),
        ] {
            text.push(if mode & (4 << shift) != 0 { 'r' } else { '-' });
            text.push(if mode & (2 << shift) != 0 { 'w' } else { '-' });
            let executable = mode & (1 << shift) != 0;
            text.push(match (mode & special != 0, executable) {
                (true, true) => set,
                (true, false) => unset,
                (false, true) => 'x',
                (false, false) => '-',
            });
        }
        text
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
            symbolic_mode: symbolic_mode(mode),
        })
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
        let path = path.components().collect::<PathBuf>();
        let describe = |error| format!("{}: {error}", path.display());
        let (root, metadata) = open_entry(&path).map_err(describe)?;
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
        chmod(&root, mode).map_err(describe)?;
        Ok(Vec::new())
    }

    pub(super) fn set_executable(path: &Path, executable: bool) -> Result<(), String> {
        let describe = |error| format!("{}: {error}", path.display());
        let (file, metadata) = open_entry(path).map_err(describe)?;
        if !metadata.is_file() {
            return Err(format!("{} is not a regular file", path.display()));
        }
        let mode = metadata.mode() & CHMOD_BITS;
        let mode = if executable {
            mode | 0o111
        } else {
            mode & !0o111
        };
        chmod(&file, mode).map_err(describe)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn permissions_format_including_special_bits() {
            assert_eq!(symbolic_mode(0o754), "rwxr-xr--");
            assert_eq!(symbolic_mode(0o7644), "rwSr-Sr-T");
            assert_eq!(symbolic_mode(0o7777), "rwsrwsrwt");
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
            )
            .unwrap();
            assert!(failures.is_empty());
            assert_eq!(get(&folder).unwrap().mode, 0o3750);
            assert_eq!(get(&nested).unwrap().mode, 0o750);
            assert_eq!(get(&child).unwrap().mode, 0o640);
            set_executable(&child, true).unwrap();
            assert_eq!(get(&outside).unwrap().mode, 0o600);
            set_executable(&child, false).unwrap();
            assert_eq!(get(&child).unwrap().mode, 0o640);
            assert!(set(&folder.join("link"), 0o777, None).is_err());
            assert!(set(&folder, 0o10000, None).is_err());
            assert!(set(
                &folder,
                0,
                Some(RecursivePermissions {
                    files: 0o4640,
                    folders: 0o750
                })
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
pub async fn get_file_properties(path: String) -> Result<FileProperties, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || linux::get(path.as_ref()))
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
) -> Result<Vec<PermissionFailure>, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        linux::set(path.as_ref(), mode, recursive)
    })
    .await
    .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, mode, recursive);
        Err("Changing Unix permissions is unsupported on this platform".into())
    }
}

#[tauri::command]
pub async fn set_file_executable(path: String, executable: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        linux::set_executable(path.as_ref(), executable)
    })
    .await
    .map_err(|error| error.to_string())?;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (path, executable);
        Err("Setting Unix executable permissions is unsupported on this platform".into())
    }
}
