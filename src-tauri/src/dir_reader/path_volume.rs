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
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;

    const DRIVE_REMOTE: u32 = 4;

    let normalized = crate::utils::normalize_path(path);
    if normalized.starts_with("//") {
        return true;
    }
    let bytes = normalized.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    let root: Vec<u16> = format!("{}:\\", bytes[0] as char)
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe { GetDriveTypeW(PCWSTR::from_raw(root.as_ptr())) == DRIVE_REMOTE }
}

#[cfg(target_os = "linux")]
pub(crate) fn path_is_on_network_volume(path: &str) -> bool {
    let path = std::path::Path::new(path);
    super::mount::read_linux_mounts().is_ok_and(|mounts| {
        mounts
            .iter()
            .filter(|mount| path.starts_with(&mount.path))
            .max_by_key(|mount| mount.path.as_os_str().len())
            .is_some_and(|mount| super::drives_platform::is_network_filesystem(&mount.filesystem))
    })
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub(crate) fn path_is_on_network_volume(_path: &str) -> bool {
    false
}

/// Mount points of network file systems. Windows network drives have their own letters.
#[cfg(target_os = "linux")]
pub(crate) fn network_mount_points() -> Vec<std::path::PathBuf> {
    super::mount::read_linux_mounts()
        .unwrap_or_default()
        .into_iter()
        .filter(|mount| super::drives_platform::is_network_filesystem(&mount.filesystem))
        .map(|mount| mount.path)
        .collect()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn network_mount_points() -> Vec<std::path::PathBuf> {
    Vec::new()
}
