// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(windows)]
use crate::utils::normalize_path;

#[cfg(any(target_os = "linux", windows))]
use super::types::DriveInfo;

// ---------------------------------------------------------------------------
// Linux: mount filtering and display names
// ---------------------------------------------------------------------------

#[cfg(any(target_os = "linux", test))]
pub(super) fn is_virtual_filesystem(file_system: &str) -> bool {
    let fs_lower = file_system.to_lowercase();
    let virtual_fs: [&str; 24] = [
        "tmpfs",
        "cgroup",
        "cgroup2",
        "sysfs",
        "proc",
        "devtmpfs",
        "securityfs",
        "debugfs",
        "configfs",
        "fusectl",
        "mqueue",
        "hugetlbfs",
        "devpts",
        "bpf",
        "tracefs",
        "pstore",
        "efivarfs",
        "squashfs",
        "overlay",
        "fuse.portal",
        "portal",
        "autofs",
        "ramfs",
        "rpc_pipefs",
    ];
    virtual_fs.iter().any(|virtual_fs_type| {
        fs_lower.starts_with(virtual_fs_type) || fs_lower.contains(virtual_fs_type)
    })
}

/// The drive Fylvo Desktop mounts: the server's files, downloaded when a program reads them.
#[cfg(any(target_os = "linux", test))]
pub(super) const FYLVO_FILESYSTEM: &str = "fuse.fylvo";

#[cfg(any(target_os = "linux", test))]
pub(super) fn is_network_filesystem(file_system: &str) -> bool {
    matches!(
        file_system.to_ascii_lowercase().as_str(),
        "9p" | "afs"
            | "ceph"
            | "cifs"
            | "coda"
            | "davfs"
            | "gfs2"
            | "glusterfs"
            | "ncpfs"
            | "nfs"
            | "nfs4"
            | "ocfs2"
            | "smb3"
            | "smbfs"
            | "fuse.sshfs"
            | "fuse.rclone"
            | "fuse.gvfsd-fuse"
    )
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn should_skip_linux_mount(file_system: &str, name: &str, mount_point: &str) -> bool {
    if is_virtual_filesystem(file_system) {
        return true;
    }
    if file_system == "fuse.gvfsd-fuse" {
        return true;
    }
    if name.to_lowercase() == "none" {
        return true;
    }
    if mount_point.starts_with("/dev/") && !mount_point.starts_with("/dev/pts") {
        return true;
    }
    let is_user_mount = mount_point.starts_with("/media/")
        || mount_point.starts_with("/mnt/")
        || mount_point.starts_with("/run/media/");
    if mount_point == "/" || is_user_mount || is_network_filesystem(file_system) {
        return false;
    }
    true
}

#[cfg(target_os = "linux")]
pub(super) fn linux_gvfs_root() -> std::path::PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(|| {
            std::path::PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }))
        })
        .join("gvfs")
}

/// Whether the path is on a network folder of the desktop. Looks at the path only.
#[cfg(target_os = "linux")]
pub(crate) fn is_linux_gvfs_path(path: &str) -> bool {
    std::path::Path::new(path).starts_with(linux_gvfs_root())
}

#[cfg(any(target_os = "linux", test))]
const GVFS_NETWORK_MOUNT_TYPES: [&str; 8] = [
    "smb-share",
    "sftp",
    "ftp",
    "ftps",
    "dav",
    "davs",
    "nfs",
    "afp-volume",
];

#[cfg(any(target_os = "linux", test))]
fn gvfs_mount_field<'a>(details: &'a str, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    let value = details.split(',').find_map(|pair| {
        let (field, value) = pair.split_once('=')?;
        (field == key).then_some(value)
    })?;
    Some(urlencoding::decode(value).unwrap_or(std::borrow::Cow::Borrowed(value)))
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn gvfs_network_mount_display_name(mount_name: &str) -> Option<String> {
    let (mount_type, details) = mount_name.split_once(':')?;

    if !GVFS_NETWORK_MOUNT_TYPES.contains(&mount_type) {
        return None;
    }

    let value_of = |key: &str| gvfs_mount_field(details, key);
    let server = value_of("server").or_else(|| value_of("host"))?;
    if mount_type == "sftp" {
        let port = value_of("port").and_then(|port| port.parse().ok());
        return Some(sftp_display_name(
            &server,
            value_of("user").as_deref(),
            port,
        ));
    }
    let share = value_of("share")
        .or_else(|| value_of("volume"))
        .or_else(|| {
            value_of("prefix").and_then(|prefix| {
                prefix
                    .rsplit('/')
                    .find(|segment| !segment.is_empty())
                    .map(|segment| std::borrow::Cow::Owned(segment.to_string()))
            })
        });

    Some(match share {
        Some(share) => format!("{} ({})", share, server),
        None => server.into_owned(),
    })
}

#[cfg(any(target_os = "linux", test))]
pub(super) fn sftp_display_name(host: &str, user: Option<&str>, port: Option<u16>) -> String {
    let host = super::network_shares::bracket_ipv6(host.trim_matches(['[', ']']));
    let port = port
        .filter(|&port| port != 22)
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let user = user
        .filter(|user| !user.is_empty())
        .map(|user| format!("{user}@"))
        .unwrap_or_default();
    format!("{user}{host}{port} (SFTP)")
}

#[cfg(target_os = "linux")]
pub(super) fn gvfs_network_mount_uri(mount_name: &str) -> Option<String> {
    use super::network_shares::{bracket_ipv6, encode_path};

    let (mount_type, details) = mount_name.split_once(':')?;
    let value_of = |key: &str| gvfs_mount_field(details, key);
    let (scheme, host, path) = match mount_type {
        "smb-share" => ("smb", value_of("server")?, value_of("share")?),
        "sftp" => (
            "sftp",
            value_of("host")?,
            value_of("prefix").unwrap_or_default(),
        ),
        "nfs" => ("nfs", value_of("host")?, value_of("prefix")?),
        _ => return None,
    };
    let host = bracket_ipv6(&host);
    let user = value_of("user")
        .map(|user| {
            let domain = value_of("domain")
                .map(|domain| format!("{};", urlencoding::encode(&domain)))
                .unwrap_or_default();
            format!("{domain}{}@", urlencoding::encode(&user))
        })
        .unwrap_or_default();
    let port = value_of("port")
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let path = encode_path(path.trim_matches('/'));
    Some(format!("{scheme}://{user}{host}{port}/{path}"))
}

#[cfg(target_os = "linux")]
pub(super) fn append_linux_gvfs_network_mounts(
    drives: &mut Vec<DriveInfo>,
    seen_paths: &mut std::collections::HashSet<String>,
) {
    use super::network_shares::gvfs;

    let root = linux_gvfs_root();
    let Some(kernel_id) = gvfs::fuse_mount_id(&root) else {
        return;
    };
    for mount in gvfs::list_mounts() {
        let mount_name = mount.name.as_str();
        let Some(display_name) = gvfs_network_mount_display_name(mount_name) else {
            continue;
        };
        if std::path::Path::new(&mount.path).parent() != Some(root.as_path()) {
            continue;
        }
        let mount_point = mount.path.clone();

        if !seen_paths.insert(mount_point.clone()) {
            continue;
        }

        drives.push(DriveInfo {
            name: display_name,
            path: mount_point.clone(),
            mount_point: mount_point.clone(),
            file_system: mount_name
                .split_once(':')
                .map(|(mount_type, _)| mount_type.to_string())
                .unwrap_or_default(),
            drive_type: "Network".to_string(),
            total_space: 0,
            available_space: 0,
            used_space: 0,
            percent_used: 0.0,
            is_removable: false,
            is_read_only: false,
            is_mounted: true,
            device_path: mount_point,
            can_disconnect: Some(true),
            network_uri: gvfs_network_mount_uri(mount_name),
            mount_id: Some(mount.id(kernel_id)),
            can_eject: false,
        });
    }
}

// ---------------------------------------------------------------------------
// Windows: drive letters that are no volume (mapped DRIVE_REMOTE and subst drives)
// ---------------------------------------------------------------------------

/// The folder of a `subst` drive, from the QueryDosDevice target of its letter.
#[cfg(any(windows, test))]
pub(super) fn subst_target(dos_device_target: &str) -> Option<&str> {
    dos_device_target
        .strip_prefix(r"\??\")
        // Other tools also link letters to `\??\` devices that are no folder.
        .filter(|target| target.get(1..2) == Some(":"))
}

/// Name of a drive letter, letter first: "C: Windows", "H: homes$". An empty label takes the fallback.
#[cfg(any(windows, test))]
pub(super) fn letter_drive_name(letter: &str, label: &str, fallback: &str) -> String {
    let label = if label.is_empty() { fallback } else { label };
    format!("{letter} {label}")
}

/// Lists network and subst drives. sysinfo finds volumes only, so it misses both.
///
/// The Windows calls block for minutes on a drive of a hung server, so every letter is read on
/// its own thread. The list waits at most `LETTER_TIMEOUT` and keeps the last result of a slower
/// letter. A late result that changes the drive refreshes the list.
#[cfg(windows)]
pub(super) fn append_windows_letter_drives(
    drives: &mut Vec<DriveInfo>,
    seen_paths: &mut std::collections::HashSet<String>,
) {
    use std::sync::PoisonError;
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;

    let present = unsafe { GetLogicalDrives() };
    let letters: Vec<u8> = (b'A'..=b'Z')
        .filter(|letter| present & (1 << (letter - b'A')) != 0)
        .collect();
    let (probes, finished) = &LETTER_PROBES;
    let mut probes = probes.lock().unwrap_or_else(PoisonError::into_inner);
    probes.retain(|letter, _| letters.contains(letter));
    let mut started = Vec::new();
    for &letter in &letters {
        let probe = probes.entry(letter).or_default();
        if !probe.reading {
            probe.reading = std::thread::Builder::new()
                .spawn(move || read_letter_in_background(letter))
                .is_ok();
            started.push(letter);
        }
    }
    let (probes, _) = finished
        .wait_timeout_while(probes, LETTER_TIMEOUT, |probes| {
            started
                .iter()
                .any(|letter| probes.get(letter).is_some_and(|probe| probe.reading))
        })
        .unwrap_or_else(PoisonError::into_inner);
    for drive in probes.values().filter_map(|probe| probe.drive.as_ref()) {
        if seen_paths.insert(drive.path.clone()) {
            drives.push(drive.clone());
        }
    }
}

/// Name of a share, such as "Z: media" or "media (\\nas)" without a letter, and its smb URI.
#[cfg(any(windows, test))]
pub(super) fn network_share_name_and_uri(
    remote: &str,
    letter: Option<&str>,
) -> Option<(String, String)> {
    let (host, share) = remote
        .strip_prefix(r"\\")?
        .trim_end_matches('\\')
        .split_once('\\')?;
    let host = host.to_ascii_lowercase();
    let share = share.replace('\\', "/");
    let name = share.split('/').next().unwrap_or(&share);
    // The server stays in the tooltip (the URI); without a letter it tells shares apart.
    let label = match letter {
        Some(letter) => letter_drive_name(letter, name, ""),
        None => format!(r"{name} (\\{host})"),
    };
    let path = super::network_shares::encode_path(&share);
    Some((label, format!("smb://{host}/{path}")))
}

/// Lists share connections without a drive letter, as Windows has no volume for them.
#[cfg(windows)]
pub(super) fn append_windows_unc_connections(
    drives: &mut Vec<DriveInfo>,
    seen_paths: &mut std::collections::HashSet<String>,
) {
    use super::network_shares::windows::{deviceless_connections, drive_root};

    for remote in deviceless_connections() {
        let Some((name, uri)) = network_share_name_and_uri(&remote, None) else {
            continue;
        };
        let path = drive_root(&remote);
        if !seen_paths.insert(path.clone()) {
            continue;
        }
        // No size query: it would block on a server that does not answer.
        drives.push(DriveInfo {
            name,
            path,
            mount_point: format!(r"{}\", remote.trim_end_matches('\\')),
            file_system: "Network".to_string(),
            drive_type: "Network".to_string(),
            total_space: 0,
            available_space: 0,
            used_space: 0,
            percent_used: 0.0,
            is_removable: false,
            is_read_only: false,
            is_mounted: true,
            device_path: remote,
            can_disconnect: Some(true),
            network_uri: Some(uri),
            mount_id: None,
            can_eject: false,
        });
    }
}

#[cfg(windows)]
const LETTER_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);

#[cfg(windows)]
#[derive(Default)]
struct LetterProbe {
    drive: Option<DriveInfo>,
    reading: bool,
}

#[cfg(windows)]
type LetterProbes = std::sync::Mutex<std::collections::BTreeMap<u8, LetterProbe>>;

#[cfg(windows)]
static LETTER_PROBES: (LetterProbes, std::sync::Condvar) = (
    std::sync::Mutex::new(std::collections::BTreeMap::new()),
    std::sync::Condvar::new(),
);

#[cfg(windows)]
fn read_letter_in_background(letter: u8) {
    let started = std::time::Instant::now();
    let drive = read_letter_drive(letter);
    let (probes, finished) = &LETTER_PROBES;
    let mut changed = false;
    if let Some(probe) = probes
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_mut(&letter)
    {
        changed = probe.drive != drive;
        probe.drive = drive;
        probe.reading = false;
    }
    finished.notify_all();
    if changed && started.elapsed() > LETTER_TIMEOUT {
        crate::drive_watcher::notify();
    }
}

#[cfg(windows)]
fn read_letter_drive(letter: u8) -> Option<DriveInfo> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::MAX_PATH;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW, QueryDosDeviceW,
    };

    const DRIVE_REMOTE: u32 = 4;
    const FILE_READ_ONLY_VOLUME: u32 = 0x00080000;

    let root_path_str = format!("{}:\\", letter as char);
    let root_wide: Vec<u16> = root_path_str
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let root_pcwstr = PCWSTR::from_raw(root_wide.as_ptr());

    let device = format!("{}:", letter as char);
    let device_wide: Vec<u16> = device.encode_utf16().chain(std::iter::once(0)).collect();
    let mut target = [0u16; 1024];
    let length =
        unsafe { QueryDosDeviceW(PCWSTR::from_raw(device_wide.as_ptr()), Some(&mut target)) }
            as usize;
    // The first of the null terminated targets is the current one.
    let target = target[..length]
        .split(|&character| character == 0)
        .next()
        .map(String::from_utf16_lossy)
        .unwrap_or_default();
    // A subst of a folder on a network drive also reports DRIVE_REMOTE.
    let subst = subst_target(&target).map(str::to_owned);
    if subst.is_none() && unsafe { GetDriveTypeW(root_pcwstr) } != DRIVE_REMOTE {
        return None;
    }

    let remote = if subst.is_none() {
        super::network_shares::windows::drive_letter_remote_name(&device)
    } else {
        None
    };
    let mount_point = root_path_str.clone();
    let path = normalize_path(&mount_point);

    let mut name_buf = [0u16; MAX_PATH as usize + 1];
    let mut fs_buf = [0u16; 32];
    let mut flags = 0u32;

    let got_info = unsafe {
        GetVolumeInformationW(
            root_pcwstr,
            Some(&mut name_buf),
            None,
            None,
            Some(&mut flags),
            Some(&mut fs_buf),
        )
        .is_ok()
    };

    let volume_name = if got_info {
        let length = name_buf
            .iter()
            .position(|&character| character == 0)
            .unwrap_or(name_buf.len());
        String::from_utf16_lossy(&name_buf[..length])
    } else {
        String::new()
    };

    let file_system = if got_info {
        let length = fs_buf
            .iter()
            .position(|&character| character == 0)
            .unwrap_or(fs_buf.len());
        String::from_utf16_lossy(&fs_buf[..length])
    } else if subst.is_some() {
        String::new()
    } else {
        "Network".to_string()
    };

    let mut total_size: u64 = 0;
    let mut free_space: u64 = 0;

    let got_size = unsafe {
        GetDiskFreeSpaceExW(
            root_pcwstr,
            None,
            Some(&mut total_size),
            Some(&mut free_space),
        )
        .is_ok()
    };

    let used_space = total_size.saturating_sub(free_space);
    let percent_used = if got_size && total_size != 0 {
        ((used_space as f64 / total_size as f64) * 100.0).round()
    } else {
        0.0
    };

    let is_read_only = (flags & FILE_READ_ONLY_VOLUME) != 0;

    let (name, drive_type, device_path, can_disconnect, network_uri) = match subst {
        Some(folder) => (
            letter_drive_name(&device, &volume_name, "Local Disk"),
            "Subst",
            folder,
            None,
            None,
        ),
        None => {
            let (name, network_uri) = remote
                .as_deref()
                .and_then(|remote| network_share_name_and_uri(remote, Some(&device)))
                .map(|(name, uri)| (name, Some(uri)))
                .unwrap_or_else(|| {
                    (
                        letter_drive_name(&device, &volume_name, "Network Drive"),
                        None,
                    )
                });
            let can_disconnect = Some(remote.is_some());
            (
                name,
                "Network",
                remote.unwrap_or_default(),
                can_disconnect,
                network_uri,
            )
        }
    };

    Some(DriveInfo {
        name,
        path,
        mount_point,
        file_system,
        drive_type: drive_type.to_string(),
        total_space: total_size,
        available_space: free_space,
        used_space,
        percent_used,
        is_removable: false,
        is_read_only,
        is_mounted: true,
        device_path,
        can_disconnect,
        network_uri,
        mount_id: None,
        can_eject: false,
    })
}

#[cfg(windows)]
pub(super) fn decode_windows_command_output(output: &[u8]) -> String {
    if output.len() >= 2 && output.len().is_multiple_of(2) {
        let utf16_units: Vec<u16> = output
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        let decoded = String::from_utf16_lossy(&utf16_units);

        if decoded.chars().any(|character| !character.is_control()) {
            return decoded;
        }
    }

    String::from_utf8_lossy(output).to_string()
}

#[cfg(windows)]
struct WslCacheEntry {
    distributions: Vec<String>,
    last_refresh_time: std::time::Instant,
    is_refreshing: bool,
}

#[cfg(windows)]
static WSL_CACHE: std::sync::OnceLock<std::sync::Mutex<WslCacheEntry>> = std::sync::OnceLock::new();

#[cfg(windows)]
const WSL_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(windows)]
fn wsl_cache() -> &'static std::sync::Mutex<WslCacheEntry> {
    WSL_CACHE.get_or_init(|| {
        std::sync::Mutex::new(WslCacheEntry {
            distributions: Vec::new(),
            last_refresh_time: std::time::Instant::now() - WSL_CACHE_TTL,
            is_refreshing: false,
        })
    })
}

#[cfg(windows)]
struct WslRefreshGuard {
    cache: &'static std::sync::Mutex<WslCacheEntry>,
}

#[cfg(windows)]
impl Drop for WslRefreshGuard {
    fn drop(&mut self) {
        let mut guard = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.is_refreshing = false;
    }
}

#[cfg(windows)]
fn get_windows_wsl_distributions() -> Vec<String> {
    let cache = wsl_cache();

    {
        let mut guard = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if guard.last_refresh_time.elapsed() < WSL_CACHE_TTL || guard.is_refreshing {
            return guard.distributions.clone();
        }

        guard.is_refreshing = true;
    }

    let refresh_guard = WslRefreshGuard { cache };
    let fetch_result = fetch_wsl_distributions();
    drop(refresh_guard);

    let mut guard = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    guard.last_refresh_time = std::time::Instant::now();

    match fetch_result {
        Ok(distributions) => {
            guard.distributions = distributions.clone();
            distributions
        }
        Err(fetch_error) => {
            eprintln!("Failed to refresh WSL distributions: {fetch_error:?}");
            guard.distributions.clone()
        }
    }
}

#[cfg(windows)]
const WSL_LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

#[cfg(windows)]
fn fetch_wsl_distributions() -> Result<Vec<String>, crate::process_runner::ProcessRunError> {
    use crate::process_runner::run_command_blocking;

    let command_output = run_command_blocking("wsl", &["-l", "-q"], WSL_LIST_TIMEOUT)?;

    if !command_output.is_success() {
        return Ok(Vec::new());
    }

    Ok(decode_windows_command_output(&command_output.stdout)
        .lines()
        .map(|line| line.replace('\0', "").trim().to_string())
        .filter(|line| !line.is_empty())
        .collect())
}

#[cfg(windows)]
pub(super) fn create_windows_wsl_drive_info(distribution_name: &str) -> DriveInfo {
    let mount_point = format!(r"\\wsl.localhost\{distribution_name}\");
    let normalized_mount_point = normalize_path(&mount_point);

    DriveInfo {
        name: distribution_name.to_string(),
        path: normalized_mount_point.clone(),
        mount_point: normalized_mount_point.clone(),
        file_system: "WSL".to_string(),
        drive_type: "WSL".to_string(),
        total_space: 0,
        available_space: 0,
        used_space: 0,
        percent_used: 0.0,
        is_removable: false,
        is_read_only: false,
        is_mounted: true,
        device_path: normalized_mount_point,
        can_disconnect: Some(false),
        network_uri: None,
        mount_id: None,
        can_eject: false,
    }
}

#[cfg(windows)]
pub(super) fn append_windows_wsl_drives(
    drives: &mut Vec<DriveInfo>,
    seen_paths: &mut std::collections::HashSet<String>,
) {
    for distribution_name in get_windows_wsl_distributions() {
        let drive_info = create_windows_wsl_drive_info(&distribution_name);

        if !seen_paths.insert(drive_info.path.clone()) {
            continue;
        }

        drives.push(drive_info);
    }
}

// ---------------------------------------------------------------------------
// Display name helpers (per-platform)
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
pub(super) fn mount_point_last_component(mount_point: &str) -> String {
    mount_point
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or(mount_point)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_mount_filter_keeps_root_filesystem() {
        assert!(!should_skip_linux_mount("ext4", "/dev/nvme0n1p2", "/"));
    }

    #[test]
    fn linux_mount_filter_skips_virtual_root_filesystem() {
        assert!(should_skip_linux_mount("tmpfs", "tmpfs", "/"));
    }

    #[test]
    fn linux_mount_filter_skips_the_gvfs_root() {
        assert!(should_skip_linux_mount(
            "fuse.gvfsd-fuse",
            "gvfsd-fuse",
            "/run/user/1000/gvfs"
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_paths_in_the_gvfs_folder_are_gvfs_paths() {
        let root = super::linux_gvfs_root();
        let is_gvfs = |path: std::path::PathBuf| super::is_linux_gvfs_path(&path.to_string_lossy());
        assert!(is_gvfs(root.join("smb-share:server=nas,share=media/a.txt")));
        assert!(!is_gvfs(root.with_file_name("gvfs-copy").join("a.txt")));
        assert!(!is_gvfs("/home/user/gvfs/a.txt".into()));
    }

    #[test]
    fn gvfs_network_mounts_get_readable_names() {
        assert_eq!(
            gvfs_network_mount_display_name("smb-share:server=192.168.1.5,share=media,user=alex"),
            Some("media (192.168.1.5)".to_string())
        );
        assert_eq!(
            gvfs_network_mount_display_name("sftp:host=build.lan,user=alex,port=2222"),
            Some("alex@build.lan:2222 (SFTP)".to_string())
        );
        assert_eq!(
            gvfs_network_mount_display_name("nfs:host=nas,prefix=%2Fexport%2Fbackups"),
            Some("backups (nas)".to_string())
        );
        assert_eq!(
            gvfs_network_mount_display_name("mtp:host=Google_Pixel_7_ABC123"),
            None
        );
    }

    #[test]
    fn subst_drives_are_found_by_their_dos_device_target() {
        assert_eq!(
            subst_target(r"\??\C:\Projects\vela"),
            Some(r"C:\Projects\vela")
        );
        assert_eq!(subst_target(r"\Device\HarddiskVolume3"), None);
        assert_eq!(
            subst_target(r"\Device\LanmanRedirector\;Z:0\nas\share"),
            None
        );
        assert_eq!(subst_target(r"\??\"), None);
        assert_eq!(
            subst_target(r"\??\Volume{2b3c4d5e-0000-0000-0000-100000000000}"),
            None
        );
        assert_eq!(subst_target(""), None);
    }

    #[test]
    fn letter_drives_put_the_letter_first() {
        assert_eq!(
            letter_drive_name("C:", "Windows", "Local Disk"),
            "C: Windows"
        );
        assert_eq!(letter_drive_name("D:", "", "Local Disk"), "D: Local Disk");
        assert_eq!(
            letter_drive_name("Y:", "", "Network Drive"),
            "Y: Network Drive"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_drives_keep_their_mount_folder_name() {
        assert_eq!(mount_point_last_component("/media/aleks/Backup"), "Backup");
        assert_eq!(mount_point_last_component("/"), "/");
    }

    #[test]
    fn network_shares_get_explorer_style_names_and_uris() {
        assert_eq!(
            network_share_name_and_uri(r"\\NAS\Media", Some("Z:")),
            Some(("Z: Media".to_string(), "smb://nas/Media".to_string()))
        );
        assert_eq!(
            network_share_name_and_uri(r"\\nas\My Files\Photos\", None),
            Some((
                r"My Files (\\nas)".to_string(),
                "smb://nas/My%20Files/Photos".to_string()
            ))
        );
        assert_eq!(
            network_share_name_and_uri(r"\\vefs001\homes$", Some("H:")),
            Some((
                "H: homes$".to_string(),
                "smb://vefs001/homes%24".to_string()
            ))
        );
        assert_eq!(network_share_name_and_uri(r"\\nas", None), None);
        assert_eq!(network_share_name_and_uri(r"C:\folder", None), None);
    }

    #[test]
    fn linux_mount_filter_keeps_user_mounts() {
        assert!(!should_skip_linux_mount(
            "ext4",
            "/dev/sdb1",
            "/media/aleks/Backup"
        ));
    }
}
