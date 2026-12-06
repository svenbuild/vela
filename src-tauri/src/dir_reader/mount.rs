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
const DEVICE_MOUNT_TIMEOUT: Duration = Duration::from_secs(120);
#[cfg(unix)]
const UNMOUNT_TIMEOUT: Duration = Duration::from_secs(60);

#[cfg(unix)]
fn run_program(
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
    pub path: std::path::PathBuf,
    pub root: std::path::PathBuf,
    pub filesystem: String,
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
    let number = |bytes| std::str::from_utf8(bytes).ok()?.parse().ok();
    Ok(text
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut parts = line.split(|byte| *byte == b' ');
            let id = number(parts.next()?)?;
            let parent_id = number(parts.next()?)?;
            let root = path(parts.nth(1)?);
            let mount_point = path(parts.next()?);
            parts.by_ref().find(|part| *part == b"-")?;
            Some(LinuxMount {
                id,
                parent_id,
                path: mount_point,
                root,
                filesystem: String::from_utf8_lossy(parts.next()?).into_owned(),
                source: path(parts.next()?),
            })
        })
        .collect())
}

#[cfg(target_os = "linux")]
pub(crate) fn read_linux_mounts() -> Result<Vec<LinuxMount>, String> {
    std::fs::File::open(MOUNT_INFO)
        .and_then(read_mounts_from)
        .map_err(|error| format!("{MOUNT_INFO}: {error}"))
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
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = filesystem;
        if drive_type != "Network" {
            return Err("Disconnect is not supported for this drive on Windows".to_string());
        }

        let drive_letter = parse_windows_drive_letter(&mount_point)
            .ok_or_else(|| format!("Invalid network drive mount point: {}", mount_point.trim()))?;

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
            )?;
            super::network_shares::linux::remove_managed_mount_dir(&mount_point);
            Ok(())
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(target_os = "linux")]
fn verify_mount(
    source: &str,
    mount_point: &str,
    filesystem: &str,
    is_network: bool,
) -> Result<(), String> {
    use super::drives_platform::{gvfs_network_mount_display_name, linux_gvfs_root};
    use super::network_shares::{linux, MOUNT_CHANGED};
    use std::path::Path;

    let path = Path::new(mount_point);
    if path.parent() == Some(linux_gvfs_root().as_path()) {
        return if is_network
            && source == mount_point
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.split_once(':')
                        .is_some_and(|(kind, _)| kind == filesystem)
                        && gvfs_network_mount_display_name(name).is_some()
                })
            && std::fs::read_dir(linux_gvfs_root()).is_ok_and(|mut entries| {
                entries.any(|entry| entry.is_ok_and(|entry| entry.path() == path))
            }) {
            Ok(())
        } else {
            Err(MOUNT_CHANGED.into())
        };
    }

    let mounts = read_linux_mounts()?;
    let mount = unique_mount_at(&mounts, path)?
        .filter(|mount| mount.source == Path::new(source) && mount.filesystem == filesystem)
        .ok_or(MOUNT_CHANGED)?;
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
) -> Result<(), String> {
    let verify = || verify_mount(device_path, mount_point, filesystem, is_network);
    if super::drives_platform::is_linux_gvfs_path(mount_point) {
        verify()?;
        let output = run_tool("gio", &["mount", "-u", mount_point], UNMOUNT_TIMEOUT)?;

        return if output.is_success() {
            Ok(())
        } else {
            Err(output.error_text())
        };
    }

    let mut first_error: Option<String> = None;

    if device_path.starts_with("/dev/") {
        verify()?;
        match run_tool(
            "udisksctl",
            &["unmount", "-b", device_path],
            UNMOUNT_TIMEOUT,
        ) {
            Ok(output) if output.is_success() => return Ok(()),
            Ok(output) => first_error = Some(clean_dbus_error(&output.error_text())),
            Err(run_error) => first_error = Some(run_error),
        }
    }

    if filesystem.starts_with("fuse") && unmount_fuse(mount_point, verify)? {
        return Ok(());
    }
    verify()?;
    match run_tool("umount", &[mount_point], UNMOUNT_TIMEOUT) {
        Ok(output) if output.is_success() => Ok(()),
        Ok(output) => Err(first_error.unwrap_or_else(|| output.error_text())),
        Err(error) => Err(first_error.unwrap_or(error)),
    }
}

#[cfg(test)]
mod tests {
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
    fn dbus_error_prefix_is_removed() {
        use super::clean_dbus_error;

        assert_eq!(
            clean_dbus_error(
                "Error mounting /dev/sda: GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorizedCanObtain: Not authorized to perform operation\n"
            ),
            "Not authorized to perform operation"
        );
        assert_eq!(clean_dbus_error("plain failure"), "plain failure");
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
