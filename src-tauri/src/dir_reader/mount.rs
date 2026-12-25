// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(unix)]
use crate::process_runner::{run_command_captured, CapturedOutput, ProcessRunError};
#[cfg(unix)]
use std::process::Command;
#[cfg(unix)]
use std::time::Duration;

#[cfg(target_os = "linux")]
pub(super) const DEVICE_MOUNT_TIMEOUT: Duration = Duration::from_secs(120);
#[cfg(unix)]
const UNMOUNT_TIMEOUT: Duration = Duration::from_secs(60);

#[cfg(unix)]
pub(super) fn run_program(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<CapturedOutput, ProcessRunError> {
    let mut command = Command::new(program);
    command.args(args);
    run_command_captured(command, None, timeout)
}

#[cfg(unix)]
fn run_tool(program: &str, args: &[&str], timeout: Duration) -> Result<CapturedOutput, String> {
    run_program(program, args, timeout).map_err(|run_error| run_error.describe(program))
}

#[cfg(target_os = "linux")]
fn clean_dbus_error(error_text: &str) -> String {
    let trimmed = error_text.trim();

    trimmed
        .find("GDBus.Error:")
        .and_then(|error_start| {
            trimmed[error_start..]
                .split_once(": ")
                .map(|(_, message)| message.trim().to_string())
        })
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| trimmed.to_string())
}

/// Reports a busy device with the shared error key, other errors unchanged.
#[cfg(target_os = "linux")]
fn busy_or(error_text: String) -> String {
    if error_text.contains("UDisks2.Error.DeviceBusy") || error_text.contains("target is busy") {
        crate::drive_removal::DRIVE_BUSY.into()
    } else {
        error_text
    }
}

#[cfg(target_os = "linux")]
fn parse_udisks_mount_point(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .find_map(|line| {
            line.trim()
                .split_once(" at ")
                .map(|(_, mount_point)| mount_point)
        })
        .map(|mount_point| mount_point.trim().trim_end_matches('.').to_string())
        .filter(|mount_point| mount_point.starts_with('/'))
}

#[cfg(target_os = "linux")]
pub(crate) const MOUNT_INFO: &str = "/proc/self/mountinfo";

#[cfg(target_os = "linux")]
pub(crate) struct LinuxMount {
    pub id: u64,
    pub parent_id: u64,
    /// Major and minor number.
    pub device: (u32, u32),
    pub path: std::path::PathBuf,
    pub root: std::path::PathBuf,
    pub filesystem: String,
    pub read_only: bool,
    pub source: std::path::PathBuf,
}

#[cfg(target_os = "linux")]
impl LinuxMount {
    pub fn supports_volume_trash(&self) -> bool {
        let fs = self.filesystem.as_str();
        !super::drives_platform::is_network_filesystem(fs)
            && !matches!(fs, "fuse" | "nsfs")
            && !fs.starts_with("fuse.")
            && (matches!(fs, "tmpfs" | "overlay")
                || !super::drives_platform::is_virtual_filesystem(fs))
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn read_mounts_from(mut file: impl std::io::Read) -> std::io::Result<Vec<LinuxMount>> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

    let mut text = Vec::new();
    file.read_to_end(&mut text)?;
    let path = |bytes| {
        PathBuf::from(OsString::from_vec(crate::utils::unescape_mount_field(
            bytes,
        )))
    };
    let number = |bytes| std::str::from_utf8(bytes).ok()?.parse::<u64>().ok();
    Ok(text
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut parts = line.split(|byte| *byte == b' ');
            let id = number(parts.next()?)?;
            let parent_id = number(parts.next()?)?;
            let mut device = parts.next()?.split(|byte| *byte == b':');
            let device = (
                number(device.next()?)? as u32,
                number(device.next()?)? as u32,
            );
            let root = path(parts.next()?);
            let mount_point = path(parts.next()?);
            let read_only = parts
                .next()?
                .split(|byte| *byte == b',')
                .any(|option| option == b"ro");
            parts.by_ref().find(|part| *part == b"-")?;
            Some(LinuxMount {
                id,
                parent_id,
                device,
                path: mount_point,
                root,
                filesystem: String::from_utf8_lossy(parts.next()?).into_owned(),
                source: path(parts.next()?),
                read_only,
            })
        })
        .collect())
}

#[cfg(target_os = "linux")]
pub(crate) struct MountWait {
    pub mounts_changed: bool,
    pub woken: bool,
}

/// Waits until the mount table `mounts` changes, `wake` is readable or `timeout` ends.
#[cfg(target_os = "linux")]
pub(crate) fn wait_for_mount_change(
    mounts: &std::fs::File,
    wake: Option<std::os::fd::BorrowedFd>,
    timeout: Option<Duration>,
) -> std::io::Result<MountWait> {
    use std::os::fd::AsRawFd;

    let mut fds = [
        libc::pollfd {
            fd: mounts.as_raw_fd(),
            events: libc::POLLPRI,
            revents: 0,
        },
        libc::pollfd {
            fd: wake.map_or(-1, |wake| wake.as_raw_fd()),
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let timeout = timeout.map_or(-1, |timeout| {
        if timeout.is_zero() {
            return 0;
        }
        timeout.as_millis().saturating_add(1).min(i32::MAX as u128) as i32
    });
    while unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) } < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(MountWait {
        mounts_changed: fds[0].revents & (libc::POLLPRI | libc::POLLERR) != 0,
        woken: fds[1].revents != 0,
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn read_linux_mounts() -> Result<Vec<LinuxMount>, String> {
    std::fs::File::open(MOUNT_INFO)
        .and_then(read_mounts_from)
        .map_err(|error| format!("{MOUNT_INFO}: {error}"))
}

/// Whether the device belongs to an SSHFS mount. The mount table is read again only after it
/// changed, as the number of a device is soon used again. Fails when it cannot be read.
#[cfg(target_os = "linux")]
pub(crate) fn is_sshfs_device(device: (u32, u32)) -> std::io::Result<bool> {
    static KNOWN: std::sync::Mutex<Option<(std::fs::File, Vec<(u32, u32)>)>> =
        std::sync::Mutex::new(None);

    // Only file systems without a disk of their own.
    if device.0 != 0 {
        return Ok(false);
    }
    let mut known = KNOWN.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((table, devices)) = known.as_ref() {
        if !wait_for_mount_change(table, None, Some(Duration::ZERO))?.mounts_changed {
            return Ok(devices.contains(&device));
        }
    }
    // Forgotten first, as the change is reported only once.
    *known = None;
    let table = std::fs::File::open(MOUNT_INFO)?;
    let devices = sshfs_devices(&table)?;
    let is_sshfs = devices.contains(&device);
    *known = Some((table, devices));
    Ok(is_sshfs)
}

#[cfg(target_os = "linux")]
fn sshfs_devices(table: impl std::io::Read) -> std::io::Result<Vec<(u32, u32)>> {
    Ok(read_mounts_from(table)?
        .into_iter()
        .filter(|mount| mount.filesystem == "fuse.sshfs")
        .map(|mount| mount.device)
        .collect())
}

#[cfg(target_os = "linux")]
pub(super) fn linux_mount_id(path: &std::path::Path) -> Option<u64> {
    use crate::system_integration::linux_fs::{mount_id, open_path};
    mount_id(&open_path(path, 0).ok()?).ok()
}

#[cfg(target_os = "linux")]
fn find_mount_point_for_device(device_path: &str) -> Option<String> {
    let canonical_device = std::fs::canonicalize(device_path).ok()?;
    read_linux_mounts().ok()?.into_iter().find_map(|mount| {
        let canonical_source = std::fs::canonicalize(mount.source).ok()?;
        (canonical_source == canonical_device).then(|| mount.path.to_string_lossy().into_owned())
    })
}

#[cfg(target_os = "linux")]
fn linux_mount_device(device_path: &str) -> Result<String, String> {
    let missing_mount_point =
        || format!("{} was mounted, but its folder was not found", device_path);

    match run_program(
        "udisksctl",
        &["mount", "-b", device_path],
        DEVICE_MOUNT_TIMEOUT,
    ) {
        Ok(output) if output.is_success() => {
            return parse_udisks_mount_point(&output.stdout)
                .or_else(|| find_mount_point_for_device(device_path))
                .ok_or_else(missing_mount_point);
        }
        Ok(output) => {
            if let Some(mount_point) = find_mount_point_for_device(device_path) {
                return Ok(mount_point);
            }

            return Err(clean_dbus_error(&output.error_text()));
        }
        Err(run_error) if !run_error.is_missing_program() => {
            return Err(run_error.describe("udisksctl"))
        }
        Err(_) => {}
    }

    match run_program("gio", &["mount", "-d", device_path], DEVICE_MOUNT_TIMEOUT) {
        Ok(output) if output.is_success() => {
            find_mount_point_for_device(device_path).ok_or_else(missing_mount_point)
        }
        Ok(output) => Err(clean_dbus_error(&output.error_text())),
        Err(_) => Err(
            "Mounting devices needs udisks2. Install the udisks2 package, then try again"
                .to_string(),
        ),
    }
}

pub fn mount_drive(device_path: String) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        if !device_path.starts_with("/dev/") {
            return Err(format!("{} is not a device", device_path));
        }

        linux_mount_device(&device_path)
    }

    #[cfg(windows)]
    {
        let _ = device_path;
        Err("Windows mounts devices automatically".to_string())
    }
}

pub async fn disconnect_drive(
    device_path: String,
    mount_point: String,
    drive_type: String,
    filesystem: String,
    mount_id: Option<String>,
) -> Result<(), String> {
    let _removal = crate::drive_removal::Removal::start([mount_point.as_str()])?;
    #[cfg(windows)]
    {
        let _ = (filesystem, mount_id);
        if drive_type != "Network" {
            return Err("Disconnect is not supported for this drive on Windows".to_string());
        }

        // A share connected without a drive letter has its UNC path as mount point.
        let drive_letter = parse_windows_drive_letter(&mount_point);
        if drive_letter.is_none() && !mount_point.starts_with(r"\\") {
            return Err(format!(
                "Invalid network drive mount point: {}",
                mount_point.trim()
            ));
        }

        super::network_shares::windows::disconnect(drive_letter, device_path).await
    }

    #[cfg(unix)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            unmount_drive(
                &device_path,
                &mount_point,
                &filesystem,
                drive_type == "Network",
                mount_id.as_deref(),
            )?;
            super::network_shares::linux::remove_managed_mount_dir(&mount_point);
            Ok(())
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn verify_mount(
    source: &str,
    mount_point: &str,
    filesystem: &str,
    is_network: bool,
    mount_id: Option<&str>,
) -> Result<(), String> {
    use super::network_shares::{linux, MOUNT_CHANGED};
    use std::path::Path;

    let path = Path::new(mount_point);
    let mounts = read_linux_mounts()?;
    let mount = unique_mount_at(&mounts, path)?
        .filter(|mount| mount.source == Path::new(source) && mount.filesystem == filesystem)
        .ok_or(MOUNT_CHANGED)?;
    let file = open_mount_at(mount).ok_or(MOUNT_CHANGED)?;
    let expected_id = if is_network {
        crate::system_integration::linux_fs::unique_mount_id(&file).ok_or(MOUNT_CHANGED)?
    } else {
        mount.id
    };
    if mount_id != Some(expected_id.to_string().as_str()) {
        return Err(MOUNT_CHANGED.into());
    }
    if is_network && !linux::can_disconnect_mount(mount, &linux::nfs_locations()) {
        return Err("networkLocations.errors.cannotDisconnect".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn unique_mount_at<'a>(
    mounts: &'a [LinuxMount],
    path: &std::path::Path,
) -> Result<Option<&'a LinuxMount>, String> {
    let mut matches = mounts.iter().filter(|mount| mount.path == path);
    let mount = matches.next();
    if matches.next().is_some() {
        return Err(super::network_shares::MOUNT_CHANGED.into());
    }
    Ok(mount)
}

#[cfg(target_os = "linux")]
pub(super) fn visible_mount_in_table(mounts: &[LinuxMount], candidate: &LinuxMount) -> bool {
    let mut parent_id = candidate.parent_id;
    let mut ancestors = std::collections::HashSet::new();
    while let Some(parent) = mounts.iter().find(|mount| mount.id == parent_id) {
        if !ancestors.insert(parent.id) {
            break;
        }
        parent_id = parent.parent_id;
    }
    !mounts.iter().any(|mount| {
        mount.id != candidate.id
            && candidate.path.starts_with(&mount.path)
            && !ancestors.contains(&mount.id)
    })
}

#[cfg(target_os = "linux")]
pub(super) fn open_mount_at(mount: &LinuxMount) -> Option<std::fs::File> {
    use crate::system_integration::linux_fs::{mount_id, open_path};

    let file = open_path(&mount.path, 0).ok()?;
    if mount_id(&file).ok() != Some(mount.id) {
        return None;
    }
    read_linux_mounts()
        .ok()?
        .iter()
        .any(|live| {
            live.id == mount.id
                && live.path == mount.path
                && live.source == mount.source
                && live.filesystem == mount.filesystem
        })
        .then_some(file)
}

#[cfg(target_os = "linux")]
pub(super) fn cleanup_mount(
    path: &std::path::Path,
    mounted: std::fs::File,
    unmount: impl FnOnce(&dyn Fn() -> Result<(), String>),
) {
    use super::network_shares::MOUNT_CHANGED;
    use crate::system_integration::linux_fs::{mount_id, open_path, unique_mount_id};

    let id = mount_id(&mounted).ok();
    let unique_id = unique_mount_id(&mounted);
    let verify = || {
        let file = open_path(path, 0).map_err(|_| MOUNT_CHANGED)?;
        if id.is_some()
            && mount_id(&file).ok() == id
            && unique_id.is_none_or(|expected| unique_mount_id(&file) == Some(expected))
        {
            Ok(())
        } else {
            Err(MOUNT_CHANGED.into())
        }
    };
    // This fd keeps the old mount ID alive even on kernels without unique IDs.
    if verify().is_ok() {
        drop(mounted);
        unmount(&verify);
    }
}

#[cfg(target_os = "linux")]
pub(super) fn cleanup_nfs(path: &str, mounted: std::fs::File) {
    cleanup_mount(std::path::Path::new(path), mounted, |verify| {
        if verify().is_ok() {
            let _ = run_tool("umount", &[path], UNMOUNT_TIMEOUT);
        }
    });
}

#[cfg(target_os = "linux")]
pub(super) fn unmount_fuse(
    mount_point: &str,
    verify: impl Fn() -> Result<(), String>,
) -> Result<bool, String> {
    for program in ["fusermount3", "fusermount"] {
        verify()?;
        if run_tool(program, &["-u", mount_point], UNMOUNT_TIMEOUT)
            .is_ok_and(|output| output.is_success())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn parse_windows_drive_letter(mount_point: &str) -> Option<String> {
    let trimmed = mount_point.trim().trim_end_matches(['\\', '/']);

    if trimmed.len() != 2 {
        return None;
    }

    let mut characters = trimmed.chars();
    let drive_letter = characters.next()?;
    let colon = characters.next()?;

    if colon != ':' || !drive_letter.is_ascii_alphabetic() {
        return None;
    }

    Some(format!("{}:", drive_letter.to_ascii_uppercase()))
}

#[cfg(target_os = "linux")]
fn unmount_drive(
    device_path: &str,
    mount_point: &str,
    filesystem: &str,
    is_network: bool,
    mount_id: Option<&str>,
) -> Result<(), String> {
    if super::drives_platform::is_linux_gvfs_path(mount_point) {
        if !is_network
            || device_path != mount_point
            || std::path::Path::new(mount_point)
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.split_once(':'))
                .map(|(kind, _)| kind)
                != Some(filesystem)
        {
            return Err(super::network_shares::MOUNT_CHANGED.into());
        }
        return super::network_shares::gvfs::disconnect(mount_point, mount_id);
    }

    let _work = if is_network && matches!(filesystem, "nfs" | "nfs4") {
        Some(super::network_shares::linux::nfs_work(device_path)?)
    } else {
        None
    };
    let verify = || verify_mount(device_path, mount_point, filesystem, is_network, mount_id);
    let mut first_error: Option<String> = None;

    if device_path.starts_with("/dev/") {
        verify()?;
        match run_tool(
            "udisksctl",
            &["unmount", "-b", device_path],
            UNMOUNT_TIMEOUT,
        ) {
            Ok(output) if output.is_success() => return Ok(()),
            Ok(output) => first_error = Some(clean_dbus_error(&busy_or(output.error_text()))),
            Err(run_error) => first_error = Some(run_error),
        }
    }

    if filesystem.starts_with("fuse") && unmount_fuse(mount_point, verify)? {
        return Ok(());
    }
    verify()?;
    match run_tool("umount", &[mount_point], UNMOUNT_TIMEOUT) {
        Ok(output) if output.is_success() => Ok(()),
        Ok(output) => Err(first_error.unwrap_or_else(|| busy_or(output.error_text()))),
        Err(error) => Err(first_error.unwrap_or(error)),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn only_sshfs_mounts_are_taken_for_sshfs() {
        let table = b"\
36 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
70 36 0:61 / /home/a/nas rw,nosuid - fuse.sshfs a@nas:/ rw,user_id=1000
71 36 0:62 / /home/a/Fylvo rw,nosuid shared:3 - fuse.fylvo fylvo rw,user_id=1000
72 36 0:63 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw
73 36 0:64 / /mnt/smb rw - cifs //nas/a rw
";
        assert_eq!(super::sshfs_devices(&table[..]).unwrap(), [(0, 61)]);
        assert!(!super::is_sshfs_device((259, 2)).unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn asking_for_a_device_does_not_wait() {
        let started = std::time::Instant::now();
        for minor in 0..1000 {
            super::is_sshfs_device((0, u32::MAX - minor)).unwrap();
        }
        let taken = started.elapsed();
        assert!(taken < std::time::Duration::from_millis(500), "{taken:?}");
    }

    #[cfg(windows)]
    #[test]
    fn parse_windows_drive_letter_accepts_common_mount_points() {
        use super::parse_windows_drive_letter;

        assert_eq!(parse_windows_drive_letter("Z:\\"), Some("Z:".to_string()));
        assert_eq!(parse_windows_drive_letter("z:/"), Some("Z:".to_string()));
        assert_eq!(parse_windows_drive_letter("Apps"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn udisks_mount_output_gives_the_mount_point() {
        use super::parse_udisks_mount_point;

        assert_eq!(
            parse_udisks_mount_point("Mounted /dev/sdb1 at /media/alex/My Stick\n"),
            Some("/media/alex/My Stick".to_string())
        );
        assert_eq!(
            parse_udisks_mount_point("Mounted /dev/sdb1 at /media/alex/USB.\n"),
            Some("/media/alex/USB".to_string())
        );
        assert_eq!(parse_udisks_mount_point(""), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn busy_devices_get_the_shared_error() {
        use super::{busy_or, clean_dbus_error};
        use crate::drive_removal::DRIVE_BUSY;

        let udisks = "Error unmounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: Error unmounting /dev/sdb1: device is busy\n";
        assert_eq!(clean_dbus_error(&busy_or(udisks.into())), DRIVE_BUSY);
        assert_eq!(
            busy_or("umount: /media/stick: target is busy.".into()),
            DRIVE_BUSY
        );
        assert_eq!(busy_or("Not authorized".into()), "Not authorized");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mount_table_escapes_are_decoded() {
        use super::read_mounts_from;
        use std::path::Path;

        let fixture: &[u8] = b"1 0 8:1 / /media/My\\040Stick rw - fuseblk /dev/sda1 rw\n\
            2 0 0:1 / /media/tab\\011name rw - zfs pool/data:set rw\n\
            3 0 0:2 / /media/multi rw - bcachefs /dev/sda2:/dev/sdb2 rw\n\
            4 0 0:3 / /media/share rw - nfs4 server:/export rw\n";
        let mounts = read_mounts_from(fixture).unwrap();
        assert_eq!(mounts[0].path, Path::new("/media/My Stick"));
        assert_eq!(mounts[1].path, Path::new("/media/tab\tname"));
        assert!(mounts[..3]
            .iter()
            .all(|mount| mount.supports_volume_trash()));
        assert!(!mounts[3].supports_volume_trash());
    }
}
