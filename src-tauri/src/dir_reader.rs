// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod blocking_timeout;
mod commands;
mod drives;
mod drives_platform;
mod entry_table;
pub(crate) mod mount;
mod mountable;
mod network_shares;
pub use network_shares::ConnectionRequests;
#[cfg(windows)]
pub(crate) use network_shares::MOUNT_CHANGED;
mod path_helpers;
mod path_volume;
mod read;
mod types;

#[cfg(target_os = "linux")]
pub(crate) use drives_platform::is_linux_gvfs_path;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use drives_platform::linux_gvfs_root;
pub(crate) use entry_table::serialize_entries;
pub use read::{listed_entry, read_basic_entry};
#[allow(unused_imports)]
pub use types::{
    ArchiveFolder, DirContents, DirEntry, DriveInfo, DriveLists, MountableDevice,
    OpenedDirectoryTimes,
};

pub use commands::*;
pub(crate) use path_volume::{
    path_is_on_fylvo_drive, path_is_on_network_volume, path_is_on_removable_drive,
    this_pc_skipped_mount_points,
};

#[cfg(all(test, windows))]
mod tests {
    use super::drives_platform::decode_windows_command_output;
    use super::read::{
        get_dir_entry, is_blacklisted_windows_system_path, resolve_windows_directory_shortcut,
        resolve_windows_local_file_shortcut, windows_system_drive_root,
    };
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use tempfile::tempdir;

    fn create_windows_shortcut(shortcut_path: &Path, target_path: &Path) {
        let escaped_shortcut_path = shortcut_path.to_string_lossy().replace('\'', "''");
        let escaped_target_path = target_path.to_string_lossy().replace('\'', "''");
        let command = format!(
            "$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut('{escaped_shortcut_path}'); $shortcut.TargetPath = '{escaped_target_path}'; $shortcut.Save()"
        );
        let command_status = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &command])
            .status()
            .expect("shortcut creation command should run");

        assert!(command_status.success());
    }

    #[test]
    fn blacklisted_windows_system_root_entries_are_filtered() {
        let system_drive_root = windows_system_drive_root();
        let blacklisted_paths = [
            format!("{system_drive_root}hiberfil.sys"),
            format!("{system_drive_root}pagefile.sys"),
            format!("{system_drive_root}swapfile.sys"),
            format!("{system_drive_root}dumpstack.log.tmp"),
            format!("{system_drive_root}documents and settings"),
            format!("{system_drive_root}$Recycle.Bin"),
            format!("{system_drive_root}Config.Msi"),
            format!("{system_drive_root}System Volume Information"),
            format!("{system_drive_root}OneDriveTemp"),
            format!("{system_drive_root}Recovery"),
            "D:/pagefile.sys".to_string(),
            "D:/$RECYCLE.BIN".to_string(),
        ];

        for blacklisted_path in blacklisted_paths {
            assert!(is_blacklisted_windows_system_path(Path::new(
                &blacklisted_path
            )));
        }
    }

    #[test]
    fn non_blacklisted_paths_are_not_filtered() {
        let system_drive_root = windows_system_drive_root();
        let visible_paths = [
            format!("{system_drive_root}users"),
            format!("{system_drive_root}documents"),
            format!("{system_drive_root}documents and settings/desktop"),
            format!("{system_drive_root}ProgramData"),
            "D:/Apps".to_string(),
            "D:/Games".to_string(),
        ];

        for visible_path in visible_paths {
            assert!(!is_blacklisted_windows_system_path(Path::new(
                &visible_path
            )));
        }
    }

    #[test]
    fn windows_command_output_decodes_utf16le() {
        let utf16le_output = [
            b'U', 0, b'b', 0, b'u', 0, b'n', 0, b't', 0, b'u', 0, b'-', 0, b'2', 0, b'4', 0, b'.',
            0, b'0', 0, b'4', 0, b'\r', 0, b'\n', 0,
        ];

        assert_eq!(
            decode_windows_command_output(&utf16le_output),
            "Ubuntu-24.04\r\n"
        );
    }

    #[test]
    fn drive_root_dir_entry_can_be_read() {
        let drive_root = windows_system_drive_root();
        let dir_entry =
            get_dir_entry(drive_root.clone()).expect("drive root dir entry should exist");

        assert!(dir_entry.is_dir);
        assert_eq!(dir_entry.path, drive_root);
        assert!(!dir_entry.name.is_empty());
    }

    #[test]
    fn directory_shortcuts_resolve_to_target_directories() {
        let temp_directory = tempdir().expect("temp dir should be created");
        let target_directory = temp_directory.path().join("target-directory");
        let shortcut_path = temp_directory.path().join("target-directory.lnk");
        fs::create_dir(&target_directory).expect("target directory should be created");
        create_windows_shortcut(&shortcut_path, &target_directory);

        let resolved_path =
            resolve_windows_directory_shortcut(shortcut_path.to_string_lossy().into_owned())
                .expect("shortcut resolution should succeed")
                .expect("shortcut should point to a directory");

        // The temp dir can be an 8.3 short path (C:/Users/RUNNER~1/...), so compare real paths.
        assert_eq!(
            dunce::canonicalize(resolved_path).expect("resolved path should exist"),
            dunce::canonicalize(&target_directory).expect("target path should exist")
        );
    }

    #[test]
    fn local_file_shortcut_reveals_only_an_existing_file() {
        let temp = tempdir().unwrap();
        let target = temp.path().join("Ziel ä.txt");
        let shortcut = temp.path().join("shortcut.LNK");
        fs::write(&target, "test").unwrap();
        create_windows_shortcut(&shortcut, &target);
        let resolve = || resolve_windows_local_file_shortcut(shortcut.to_str().unwrap().to_owned());
        assert_eq!(
            resolve().unwrap(),
            crate::utils::normalize_path(dunce::canonicalize(&target).unwrap().to_str().unwrap())
        );
        fs::remove_file(&target).unwrap();
        assert_eq!(resolve(), None);
        fs::create_dir(&target).unwrap();
        assert_eq!(resolve(), None);
    }

    #[test]
    fn file_shortcuts_are_not_treated_as_directory_shortcuts() {
        let temp_directory = tempdir().expect("temp dir should be created");
        let target_file = temp_directory.path().join("target-file.txt");
        let shortcut_path = temp_directory.path().join("target-file.lnk");
        fs::write(&target_file, "test").expect("target file should be created");
        create_windows_shortcut(&shortcut_path, &target_file);

        let resolved_path =
            resolve_windows_directory_shortcut(shortcut_path.to_string_lossy().into_owned())
                .expect("shortcut resolution should succeed");

        assert_eq!(resolved_path, None);
    }
}
