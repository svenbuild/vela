// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{bracket_ipv6, NetworkLocation, NetworkProtocol};
use crate::dir_reader::drives_platform::is_linux_gvfs_path;
use crate::dir_reader::mount::read_linux_mounts;
use crate::utils::unescape_mount_field;
use crate::process_runner::run_command_captured;
use gtk::{gio, glib, prelude::*};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MOUNT_TIMEOUT: Duration = Duration::from_secs(60);
const NFS_SETUP_HINT: &str = "networkLocations.nfsSetup";

pub(super) async fn connect(
    window: tauri::Window,
    location: &NetworkLocation,
) -> Result<String, String> {
    if location.protocol == NetworkProtocol::Nfs {
        let source = format!("{}:{}", bracket_ipv6(&location.host), location.remote_path);
        return tauri::async_runtime::spawn_blocking(move || connect_nfs(&source))
            .await
            .map_err(|error| error.to_string())?;
    }

    let uri = location.uri();
    let scheme = location.protocol.scheme();
    let (send, receive) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let parent = parent.gtk_window().ok();
            glib::MainContext::default().spawn_local(async move {
                let available = gio::Vfs::default()
                    .supported_uri_schemes()
                    .iter()
                    .any(|item| item == scheme);
                let result = if available {
                    Some(mount_gvfs(&uri, parent.as_ref()).await)
                } else {
                    None
                };
                let _ = send.send(result);
            });
        })
        .map_err(|error| error.to_string())?;

    if let Some(result) = receive.await.map_err(|error| error.to_string())? {
        return result;
    }

    if location.protocol == NetworkProtocol::Sftp {
        let host = bracket_ipv6(&location.host);
        let user = location
            .username
            .as_deref()
            .map(|user| format!("{user}@"))
            .unwrap_or_default();
        let source = format!("{user}{host}:{}", location.remote_path);
        let port = location.port.unwrap_or(22);
        return tauri::async_runtime::spawn_blocking(move || mount_sshfs(&source, port))
            .await
            .map_err(|error| error.to_string())?;
    }

    Err("networkLocations.errors.missingSmb".to_string())
}

async fn mount_gvfs(uri: &str, parent: Option<&gtk::ApplicationWindow>) -> Result<String, String> {
    let file = gio::File::for_uri(uri);
    let operation = gtk::MountOperation::new(parent);
    let mount = file
        .mount_enclosing_volume_future(gio::MountMountFlags::NONE, Some(&operation))
        .await;
    match mount {
        Ok(()) => {}
        Err(error) if error.matches(gio::IOErrorEnum::AlreadyMounted) => {}
        Err(error) => return Err(error.message().to_string()),
    }

    let info = file
        .query_info_future(
            "standard::type",
            gio::FileQueryInfoFlags::NONE,
            glib::Priority::DEFAULT,
        )
        .await
        .map_err(|error| error.message().to_string())?;
    if info.file_type() != gio::FileType::Directory {
        return Err("networkLocations.errors.invalidPath".to_string());
    }

    // GVfs publishes its FUSE path asynchronously after a mount succeeds.
    for _ in 0..20 {
        if let Some(path) = gvfs_local_path(file.path()) {
            return Ok(path);
        }
        glib::timeout_future(Duration::from_millis(250)).await;
    }

    Err("networkLocations.errors.missingFuse".to_string())
}

fn gvfs_local_path(path: Option<PathBuf>) -> Option<String> {
    let path = path?.into_os_string().into_string().ok()?;
    is_linux_gvfs_path(&path).then_some(path)
}

fn mount_sshfs(source: &str, port: u16) -> Result<String, String> {
    let base = managed_mount_base()?;
    fs::create_dir_all(&base).map_err(|error| error.to_string())?;
    let mount_point = tempfile::Builder::new()
        .prefix("sftp-")
        .tempdir_in(base)
        .map_err(|error| error.to_string())?;
    let mut command = Command::new("sshfs");
    command
        .arg(source)
        .arg(mount_point.path())
        .args(["-p", &port.to_string()])
        .args(["-o", "StrictHostKeyChecking=accept-new"])
        .args([
            "-o",
            "BatchMode=yes,ConnectTimeout=15,ServerAliveInterval=15,ServerAliveCountMax=3",
        ]);
    run_mount(command, "networkLocations.errors.missingSftp")?;

    Ok(mount_point.keep().to_string_lossy().into_owned())
}

fn managed_mount_base() -> Result<PathBuf, String> {
    dirs::cache_dir()
        .map(|directory| directory.join("vela").join("mounts"))
        .ok_or_else(|| "networkLocations.errors.missingMountDirectory".to_string())
}

pub(crate) fn remove_managed_mount_dir(mount_point: &str) {
    let Ok(base) = managed_mount_base() else {
        return;
    };
    let path = Path::new(mount_point);

    if path.parent() == Some(base.as_path()) {
        let _ = fs::remove_dir(path);
    }
}

fn run_mount(command: Command, missing: &str) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = run_command_captured(command, None, MOUNT_TIMEOUT).map_err(|error| {
        if error.is_missing_program() {
            missing.to_string()
        } else {
            error.describe(&program)
        }
    })?;

    if output.is_success() {
        Ok(())
    } else {
        Err(output.error_text())
    }
}

#[derive(Serialize)]
pub struct NfsLocation {
    source: String,
    mount_point: String,
    can_mount: bool,
}

fn parse_fstab(contents: &str) -> Vec<NfsLocation> {
    let decode = |field: &str| String::from_utf8_lossy(&unescape_mount_field(field.as_bytes())).into_owned();
    contents
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let source = fields.next()?;
            if source.starts_with('#') {
                return None;
            }
            let mount_point = fields.next()?;
            let filesystem = fields.next()?;
            let options = fields.next()?;

            if !matches!(filesystem, "nfs" | "nfs4") || !mount_point.starts_with('/') {
                return None;
            }

            // util-linux lets later options override earlier ones.
            let can_mount = options
                .split(',')
                .filter_map(|option| match option {
                    "user" | "users" => Some(true),
                    "nouser" => Some(false),
                    _ => None,
                })
                .last()
                .unwrap_or(false);

            Some(NfsLocation {
                source: decode(source),
                mount_point: decode(mount_point),
                can_mount,
            })
        })
        .collect()
}

pub(crate) fn nfs_locations() -> Vec<NfsLocation> {
    fs::read_to_string("/etc/fstab").map_or_else(|_| Vec::new(), |contents| parse_fstab(&contents))
}

fn connect_nfs(source: &str) -> Result<String, String> {
    let matches_source = |candidate: &str| {
        let Some((host, export)) = candidate.split_once(":/") else {
            return false;
        };
        let Some((requested_host, requested_export)) = source.split_once(":/") else {
            return false;
        };
        host.eq_ignore_ascii_case(requested_host)
            && export.trim_end_matches('/') == requested_export.trim_end_matches('/')
    };

    if let Some(mount) = read_linux_mounts()?.into_iter().find(|mount| {
        matches!(mount.filesystem.as_str(), "nfs" | "nfs4") && matches_source(&mount.source.to_string_lossy())
    }) {
        return Ok(mount.path.to_string_lossy().into_owned());
    }

    let entry = nfs_locations()
        .into_iter()
        .find(|entry| entry.can_mount && matches_source(&entry.source))
        .ok_or(NFS_SETUP_HINT)?;
    mount_nfs_location(entry.mount_point)
}

pub(crate) fn mount_nfs_location(mount_point: String) -> Result<String, String> {
    if !nfs_locations()
        .iter()
        .any(|entry| entry.mount_point == mount_point && entry.can_mount)
    {
        return Err(NFS_SETUP_HINT.to_string());
    }

    if let Some(mount) = read_linux_mounts()?
        .into_iter()
        .find(|mount| mount.path == Path::new(&mount_point))
    {
        return if matches!(mount.filesystem.as_str(), "nfs" | "nfs4") {
            Ok(mount_point)
        } else {
            Err("networkLocations.errors.busyMount".to_string())
        };
    }

    let mut command = Command::new("mount");
    command.args(["--target", &mount_point]);
    run_mount(command, "networkLocations.errors.missingMount")?;
    Ok(mount_point)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_gvfs_path_for_remote_folders() {
        let root = crate::dir_reader::drives_platform::linux_gvfs_root();
        let path = root.join("smb-share:server=nas,share=photos/Folder with spaces");
        assert_eq!(gvfs_local_path(Some(path.clone())), Some(path.to_string_lossy().into_owned()));
        assert_eq!(gvfs_local_path(Some(PathBuf::from("/mnt/photos"))), None);
        assert_eq!(gvfs_local_path(None), None);
    }

    #[test]
    fn lists_nfs_entries_and_respects_user_options() {
        let entries = parse_fstab(concat!(
            "# nas:/disabled /mnt/disabled nfs user 0 0\n",
            "nas:/pub /mnt/pub nfs4 defaults 0 0\n",
            "nas:/Team\\040Files /mnt/team\\040files nfs noauto,users 0 0\n",
            "nas:/private /mnt/private nfs user,nouser 0 0\n",
            "//nas/smb /mnt/smb cifs user 0 0\n",
        ));

        assert_eq!(entries.len(), 3);
        assert!(!entries[0].can_mount);
        assert_eq!(entries[1].source, "nas:/Team Files");
        assert_eq!(entries[1].mount_point, "/mnt/team files");
        assert!(entries[1].can_mount);
        assert!(!entries[2].can_mount);
    }
}
