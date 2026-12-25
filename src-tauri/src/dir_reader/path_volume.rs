// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(windows)]
pub(crate) fn resolve_path_volume_case_sensitive(_path: &str) -> Result<bool, String> {
    Ok(false)
}

#[cfg(target_os = "linux")]
pub(crate) fn resolve_path_volume_case_sensitive(_path: &str) -> Result<bool, String> {
    Ok(true)
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub(crate) fn resolve_path_volume_case_sensitive(_path: &str) -> Result<bool, String> {
    Ok(true)
}

#[cfg(target_os = "linux")]
fn deepest_mount_is_network(path: &str, mounts: impl Iterator<Item = (String, bool)>) -> bool {
    let mut deepest: Option<(usize, bool)> = None;
    for (mount_point, is_network) in mounts {
        let contains_path =
            path == mount_point || crate::utils::path_is_descendant_of(path, &mount_point);
        if contains_path && deepest.map_or(true, |(length, _)| mount_point.len() > length) {
            deepest = Some((mount_point.len(), is_network));
        }
    }
    deepest.map(|(_, is_network)| is_network).unwrap_or(false)
}

#[cfg(windows)]
pub(crate) fn path_is_on_network_volume(path: &str) -> bool {
    const DRIVE_REMOTE: u32 = 4;

    let normalized = crate::utils::normalize_path(path);
    normalized.starts_with("//") || drive_type(&normalized) == Some(DRIVE_REMOTE)
}

/// USB sticks and memory cards; only known on Windows.
pub(crate) fn path_is_on_removable_drive(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        const DRIVE_REMOVABLE: u32 = 2;
        drive_type(&crate::utils::normalize_path(&path.to_string_lossy())) == Some(DRIVE_REMOVABLE)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

#[cfg(windows)]
fn drive_type(normalized_path: &str) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;

    let bytes = normalized_path.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let root: Vec<u16> = format!("{}:\\", bytes[0] as char)
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    Some(unsafe { GetDriveTypeW(PCWSTR::from_raw(root.as_ptr())) })
}

/// The file system of the deepest mount that holds the path.
#[cfg(target_os = "linux")]
fn file_system_of(path: &str) -> Option<String> {
    file_system_in(super::mount::read_linux_mounts().ok()?, path)
}

#[cfg(target_os = "linux")]
fn file_system_in(mounts: Vec<super::mount::LinuxMount>, path: &str) -> Option<String> {
    let path = std::path::Path::new(path);
    mounts
        .into_iter()
        .filter(|mount| path.starts_with(&mount.path))
        .max_by_key(|mount| mount.path.as_os_str().len())
        .map(|mount| mount.filesystem)
}

#[cfg(target_os = "linux")]
pub(crate) fn path_is_on_network_volume(path: &str) -> bool {
    file_system_of(path)
        .is_some_and(|file_system| super::drives_platform::is_network_filesystem(&file_system))
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub(crate) fn path_is_on_network_volume(_path: &str) -> bool {
    false
}

/// Whether the path is on a Fylvo Desktop drive, where reading a file downloads it.
#[cfg(target_os = "linux")]
pub(crate) fn path_is_on_fylvo_drive(path: &str) -> bool {
    file_system_of(path).as_deref() == Some(super::drives_platform::FYLVO_FILESYSTEM)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn path_is_on_fylvo_drive(_path: &str) -> bool {
    false
}

/// Whether opening the path could wait for a network or a FUSE program. Reads only the mount table;
/// links in the path are not followed.
#[cfg(target_os = "linux")]
pub(crate) fn path_may_hang(path: &str) -> bool {
    file_system_of(path).is_none_or(|file_system| skipped_on_this_pc(&file_system))
}

/// Mount points that "This PC" does not enter: network file systems, FUSE file systems without
/// a disk behind them (their speed is unknown, they may hang) and automounts.
#[cfg(target_os = "linux")]
pub(crate) fn this_pc_skipped_mount_points() -> Vec<std::path::PathBuf> {
    super::mount::read_linux_mounts()
        .unwrap_or_default()
        .into_iter()
        .filter(|mount| skipped_on_this_pc(&mount.filesystem))
        .map(|mount| mount.path)
        .collect()
}

#[cfg(target_os = "linux")]
fn skipped_on_this_pc(file_system: &str) -> bool {
    super::drives_platform::is_network_filesystem(file_system)
        || file_system == "fuse"
        || file_system.starts_with("fuse.")
        || file_system == "autofs"
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn this_pc_skipped_mount_points() -> Vec<std::path::PathBuf> {
    Vec::new()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{file_system_in, skipped_on_this_pc};

    #[test]
    fn the_deepest_mount_decides_without_touching_it() {
        let table = "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n\
            2 1 0:50 / /mnt/my\\040nas rw - nfs4 nas:/ rw\n\
            3 2 8:2 / /mnt/my\\040nas/local rw - ext4 /dev/sdb1 rw\n";
        let file_system = |path| {
            let mounts = super::super::mount::read_mounts_from(table.as_bytes()).unwrap();
            file_system_in(mounts, path).unwrap()
        };
        assert_eq!(file_system("/mnt/my nas/a.pdf"), "nfs4");
        assert_eq!(file_system("/mnt/my nas/local/a.pdf"), "ext4");
        assert_eq!(file_system("/mnt/my nas 2/a.pdf"), "ext4");
    }

    #[test]
    fn this_pc_skips_network_fuse_and_automounts_only() {
        for file_system in ["nfs4", "cifs", "fuse.sshfs", "fuse.fylvo", "fuse", "autofs"] {
            assert!(skipped_on_this_pc(file_system), "{file_system}");
        }
        for file_system in ["ext4", "btrfs", "vfat", "ntfs3", "fuseblk", "xfs"] {
            assert!(!skipped_on_this_pc(file_system), "{file_system}");
        }
    }
}
