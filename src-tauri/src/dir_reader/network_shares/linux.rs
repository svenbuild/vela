// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{
    bracket_ipv6, NetworkLocation, NetworkProtocol, CONNECTION_CANCELLED, CONNECTION_TIMED_OUT,
    CONNECTION_TIMEOUT,
};
use crate::dir_reader::drives_platform::is_linux_gvfs_path;
use crate::dir_reader::mount::read_linux_mounts;
use crate::process_runner::{run_command_captured_until, ProcessRunError};
use crate::utils::unescape_mount_field;
use gtk::{gio, glib, prelude::*};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

const NFS_SETUP_HINT: &str = "networkLocations.nfsSetup";

pub(super) async fn connect(
    window: tauri::Window,
    location: &NetworkLocation,
    token: CancellationToken,
) -> Result<String, String> {
    if location.protocol == NetworkProtocol::Nfs {
        let source = format!("{}:{}", bracket_ipv6(&location.host), location.remote_path);
        return tauri::async_runtime::spawn_blocking(move || connect_nfs(&source, &token))
            .await
            .map_err(|error| error.to_string())?;
    }

    let scheme = location.protocol.scheme();
    let available = tauri::async_runtime::spawn_blocking(move || {
        gio::Vfs::default()
            .supported_uri_schemes()
            .iter()
            .any(|item| item == scheme)
    })
    .await
    .map_err(|error| error.to_string())?;

    if available {
        let uri = location.uri();
        let (send, receive) = tokio::sync::oneshot::channel();
        let parent = window.clone();
        window
            .run_on_main_thread(move || {
                let parent = parent.gtk_window().ok();
                glib::MainContext::default().spawn_local(async move {
                    let result = mount_gvfs(&uri, parent.as_ref(), &token).await;
                    let _ = send.send(result);
                });
            })
            .map_err(|error| error.to_string())?;
        return receive.await.map_err(|error| error.to_string())?;
    }

    if location.protocol == NetworkProtocol::Sftp {
        let location = location.clone();
        return tauri::async_runtime::spawn_blocking(move || mount_sshfs(&location, &token))
            .await
            .map_err(|error| error.to_string())?;
    }

    Err("networkLocations.errors.missingSmb".to_string())
}

async fn mount_gvfs(
    uri: &str,
    parent: Option<&gtk::ApplicationWindow>,
    token: &CancellationToken,
) -> Result<String, String> {
    if token.is_cancelled() {
        return Err(CONNECTION_CANCELLED.into());
    }
    let file = gio::File::for_uri(uri);
    let operation = gtk::MountOperation::new(parent);
    let cancellable = gio::Cancellable::new();
    let (send, mut receive) = tokio::sync::oneshot::channel();
    file.mount_enclosing_volume(
        gio::MountMountFlags::NONE,
        Some(&operation),
        Some(&cancellable),
        move |result| {
            let _ = send.send(result);
        },
    );
    let mount = tokio::select! {
        result = &mut receive => result,
        _ = token.cancelled() => {
            if operation.is_showing() {
                operation.reply(gio::MountOperationResult::Aborted);
                operation.emit_by_name::<()>("aborted", &[]);
            }
            cancellable.cancel();
            receive.await
        }
    }
    .map_err(|error| error.to_string())?;
    let newly_mounted = match mount {
        Ok(()) => true,
        Err(error) if error.matches(gio::IOErrorEnum::AlreadyMounted) => false,
        Err(error) if error.matches(gio::IOErrorEnum::Cancelled) => {
            return Err(CONNECTION_CANCELLED.into());
        }
        Err(error) => return Err(error.message().to_string()),
    };

    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Err(CONNECTION_CANCELLED.into()),
        result = resolve_gvfs_path(uri, &file) => result,
    };
    if newly_mounted
        && result
            .as_ref()
            .is_err_and(|error| error == "networkLocations.errors.missingFuse")
    {
        let uri = uri.to_owned();
        let cleanup = tauri::async_runtime::spawn_blocking(move || {
            let context = glib::MainContext::new();
            context.block_on(async {
                if let Ok(mount) =
                    gio::File::for_uri(&uri).find_enclosing_mount(None::<&gio::Cancellable>)
                {
                    let _ = tokio::select! {
                        _ = glib::timeout_future(CONNECTION_TIMEOUT) => Ok(()),
                        result = mount.unmount_with_operation_future(
                            gio::MountUnmountFlags::NONE,
                            None::<&gio::MountOperation>,
                        ) => result,
                    };
                }
            });
        });
        let _ = cleanup.await;
    }
    result
}

async fn resolve_gvfs_path(uri: &str, file: &gio::File) -> Result<String, String> {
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
        let uri = uri.to_owned();
        let path = tauri::async_runtime::spawn_blocking(move || {
            gvfs_local_path(gio::File::for_uri(&uri).path())
        })
        .await
        .map_err(|error| error.to_string())?;
        if let Some(path) = path {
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

fn mount_sshfs(location: &NetworkLocation, token: &CancellationToken) -> Result<String, String> {
    let host = bracket_ipv6(&location.host);
    let user = location
        .username
        .as_deref()
        .map(|user| format!("{user}@"))
        .unwrap_or_default();
    let source = format!("{user}{host}:{}", location.remote_path);
    let port = location.port.unwrap_or(22).to_string();
    let ssh_options = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=15"];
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
        .args(["-p", &port])
        .env("LC_ALL", "C")
        .args(["-o", &format!("fsname={}", location.uri())])
        .args(ssh_options)
        .args(["-o", "ServerAliveInterval=15,ServerAliveCountMax=3"]);
    if let Err(error) = run_mount(command, "networkLocations.errors.missingSftp", token) {
        let mut message = ssh_login_error(&error);
        if message.is_none() && error.contains("Connection reset by peer") {
            // Background SSHFS discards SSH stderr. Diagnose only an otherwise ambiguous failure.
            let mut diagnostic = Command::new("ssh");
            diagnostic.env("LC_ALL", "C").args(ssh_options).args([
                "-T",
                "-s",
                "-oLogLevel=ERROR",
                "-p",
                &port,
                "--",
                &format!("{user}{}", location.host),
                "sftp",
            ]);
            message = run_mount(diagnostic, "networkLocations.errors.missingSftp", token)
                .err()
                .as_deref()
                .and_then(ssh_login_error);
        }

        return Err(message.map_or(error, str::to_owned));
    }

    Ok(mount_point.keep().to_string_lossy().into_owned())
}

fn ssh_login_error(error: &str) -> Option<&'static str> {
    if error.contains("Host key verification failed") {
        Some("networkLocations.errors.sshHostKey")
    } else if error.contains("Permission denied (") || error.contains("Authentication failed") {
        Some("networkLocations.errors.sshKeyLogin")
    } else {
        None
    }
}

fn managed_mount_base() -> Result<PathBuf, String> {
    dirs::cache_dir()
        .map(|directory| directory.join("vela").join("mounts"))
        .ok_or_else(|| "networkLocations.errors.missingMountDirectory".to_string())
}

pub(crate) fn is_managed_mount(mount_point: &str) -> bool {
    let Ok(base) = managed_mount_base() else {
        return false;
    };
    let path = Path::new(mount_point);
    path.parent() == Some(base.as_path())
        && path
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"sftp-"))
}

pub(crate) fn remove_managed_mount_dir(mount_point: &str) {
    if is_managed_mount(mount_point) {
        let _ = fs::remove_dir(mount_point);
    }
}

fn run_mount(command: Command, missing: &str, token: &CancellationToken) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output =
        run_command_captured_until(command, None, CONNECTION_TIMEOUT, || token.is_cancelled())
            .map_err(|error| match error {
                ProcessRunError::Cancelled => CONNECTION_CANCELLED.to_string(),
                ProcessRunError::TimedOut(_) => CONNECTION_TIMED_OUT.to_string(),
                _ if error.is_missing_program() => missing.to_string(),
                _ => error.describe(&program),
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
    let decode =
        |field: &str| String::from_utf8_lossy(&unescape_mount_field(field.as_bytes())).into_owned();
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
                .rsplit(',')
                .find_map(|option| match option {
                    "user" | "users" => Some(true),
                    "nouser" => Some(false),
                    _ => None,
                })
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

fn connect_nfs(source: &str, token: &CancellationToken) -> Result<String, String> {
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
        matches!(mount.filesystem.as_str(), "nfs" | "nfs4")
            && matches_source(&mount.source.to_string_lossy())
    }) {
        return Ok(mount.path.to_string_lossy().into_owned());
    }

    let entry = nfs_locations()
        .into_iter()
        .find(|entry| entry.can_mount && matches_source(&entry.source))
        .ok_or(NFS_SETUP_HINT)?;
    mount_nfs_location(&entry.source, entry.mount_point, token)
}

pub(crate) fn can_disconnect_mount(
    filesystem: &str,
    source: &str,
    mount_point: &str,
    nfs: &[NfsLocation],
) -> bool {
    match filesystem {
        "fuse.sshfs" => is_managed_mount(mount_point),
        "nfs" | "nfs4" => nfs.iter().any(|entry| {
            entry.can_mount && entry.source == source && entry.mount_point == mount_point
        }),
        _ => false,
    }
}

fn nfs_is_mounted(source: &str, mount_point: &str) -> Result<bool, String> {
    let mounts = read_linux_mounts()?;
    let mut matching = mounts
        .iter()
        .filter(|mount| mount.path == Path::new(mount_point));
    match matching.next() {
        None => Ok(false),
        Some(mount)
            if matching.next().is_none()
                && matches!(mount.filesystem.as_str(), "nfs" | "nfs4")
                && mount.source == Path::new(source) =>
        {
            Ok(true)
        }
        Some(_) => Err("networkLocations.errors.busyMount".into()),
    }
}

pub(crate) fn mount_nfs_location(
    source: &str,
    mount_point: String,
    token: &CancellationToken,
) -> Result<String, String> {
    let entries = nfs_locations();
    let mut entries = entries
        .iter()
        .filter(|entry| entry.mount_point == mount_point);
    if !entries
        .next()
        .is_some_and(|entry| entry.can_mount && entry.source == source)
        || entries.next().is_some()
    {
        return Err(NFS_SETUP_HINT.to_string());
    }

    if !nfs_is_mounted(source, &mount_point)? {
        let mut command = Command::new("mount");
        command.args(["--target", &mount_point]);
        run_mount(command, "networkLocations.errors.missingMount", token)?;
        if !nfs_is_mounted(source, &mount_point)? {
            return Err("networkLocations.errors.cannotOpen".into());
        }
    }
    Ok(mount_point)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_gvfs_path_for_remote_folders() {
        let root = crate::dir_reader::drives_platform::linux_gvfs_root();
        let path = root.join("smb-share:server=nas,share=photos/Folder with spaces");
        assert_eq!(
            gvfs_local_path(Some(path.clone())),
            Some(path.to_string_lossy().into_owned())
        );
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
