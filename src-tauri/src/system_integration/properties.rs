// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Serialize;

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

#[cfg(target_os = "linux")]
mod linux {
    use super::FileProperties;
    use nix::unistd::{Gid, Group, Uid, User};
    use std::{
        fs::{self, File, Metadata, OpenOptions, Permissions},
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        },
        path::Path,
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
            .map_err(|error| format!("Could not look up user {uid}: {error}"))?
            .map(|owner| owner.name);
        let group = Group::from_gid(Gid::from_raw(gid))
            .map_err(|error| format!("Could not look up group {gid}: {error}"))?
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

    fn open_entry(path: &Path, display: &Path) -> Result<(File, Metadata), String> {
        let describe = |error| format!("{}: {error}", display.display());
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(path)
            .map_err(describe)?;
        let metadata = file.metadata().map_err(describe)?;
        Ok((file, metadata))
    }

    fn chmod(file: &File, path: &Path, mode: u32) -> Result<(), String> {
        // O_PATH pins the file during chmod and also works on files with no read permissions.
        fs::set_permissions(fd_path(file), Permissions::from_mode(mode))
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    fn fd_path(file: &File) -> std::path::PathBuf {
        format!("/proc/self/fd/{}", file.as_raw_fd()).into()
    }

    fn chmod_children(directory: &File, path: &Path, mode: u32) -> Result<(), String> {
        let describe = |error| format!("{}: {error}", path.display());
        for entry in fs::read_dir(fd_path(directory)).map_err(describe)? {
            let entry = entry.map_err(describe)?;
            let display = path.join(entry.file_name());
            let (child, metadata) = open_entry(&entry.path(), &display)?;
            if metadata.is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                chmod_children(&child, &display, mode)?;
            }
            chmod(&child, &display, mode)?;
        }
        Ok(())
    }

    pub(super) fn set(path: &Path, mode: u32, recursive: bool) -> Result<(), String> {
        if mode & !CHMOD_BITS != 0 {
            return Err("Permission bits must be in the range 0000 to 7777".into());
        }
        let path = path.components().collect::<std::path::PathBuf>();
        let (root, metadata) = open_entry(&path, &path)?;
        if metadata.is_symlink() {
            return Err(format!(
                "Cannot change permissions on a symbolic link: {}",
                path.display()
            ));
        }
        if recursive && metadata.is_dir() {
            chmod_children(&root, &path, mode)?;
        }
        chmod(&root, &path, mode)
    }

    pub(super) fn set_executable(path: &Path, executable: bool) -> Result<(), String> {
        let (file, metadata) = open_entry(path, path)?;
        if !metadata.is_file() {
            return Err(format!("{} is not a regular file", path.display()));
        }
        let mode = metadata.mode() & CHMOD_BITS;
        let mode = if executable {
            mode | 0o111
        } else {
            mode & !0o111
        };
        chmod(&file, path, mode)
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

            set(&folder, 0o750, true).unwrap();
            assert_eq!(get(&folder).unwrap().mode, 0o750);
            assert_eq!(get(&child).unwrap().mode, 0o750);
            assert_eq!(get(&outside).unwrap().mode, 0o600);
            set_executable(&child, false).unwrap();
            assert_eq!(get(&child).unwrap().mode, 0o640);
            assert!(set(&folder.join("link"), 0o777, false).is_err());
            assert!(set(&folder, 0o10000, false).is_err());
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
pub async fn set_file_permissions(path: String, mode: u32, recursive: bool) -> Result<(), String> {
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
