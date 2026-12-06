// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{
    bracket_ipv6, NetworkLocation, NetworkProtocol, CONNECTION_CANCELLED, CONNECTION_TIMED_OUT,
    CONNECTION_TIMEOUT,
};
use crate::dir_reader::drives_platform::is_linux_gvfs_path;
use crate::dir_reader::mount::{read_linux_mounts, unique_mount_at, unmount_fuse, LinuxMount};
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
        let worker_token = token.clone();
        window
            .run_on_main_thread(move || {
                let parent = parent.gtk_window().ok();
                glib::MainContext::default().spawn_local(async move {
                    let result = mount_gvfs(&uri, parent.as_ref(), &worker_token).await;
                    let _ = send.send(result);
                });
            })
            .map_err(|error| error.to_string())?;
        let (path, pending) = receive.await.map_err(|error| error.to_string())??;
        if token.is_cancelled() {
            return Err(CONNECTION_CANCELLED.into());
        }
        if let Some(mut pending) = pending {
            pending.0.take();
        }
        return Ok(path);
    }

    if location.protocol == NetworkProtocol::Sftp {
        let location = location.clone();
        let worker_token = token.clone();
        let mut pending =
            tauri::async_runtime::spawn_blocking(move || mount_sshfs(&location, &worker_token))
                .await
                .map_err(|error| error.to_string())??;
        if token.is_cancelled() {
            return Err(CONNECTION_CANCELLED.into());
        }
        return Ok(pending.path.take().unwrap().to_string_lossy().into_owned());
    }

    Err("networkLocations.errors.missingSmb".to_string())
}

struct PendingGvfsMount(Option<String>);

fn cleanup_gvfs(uri: String) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn_blocking(move || {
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
    })
}

impl Drop for PendingGvfsMount {
    fn drop(&mut self) {
        if let Some(uri) = self.0.take() {
            drop(cleanup_gvfs(uri));
        }
    }
}

async fn mount_gvfs(
    uri: &str,
    parent: Option<&gtk::ApplicationWindow>,
    token: &CancellationToken,
) -> Result<(String, Option<PendingGvfsMount>), String> {
    if token.is_cancelled() {
        return Err(CONNECTION_CANCELLED.into());
    }
    let file = gio::File::for_uri(uri);
    let operation = gtk::MountOperation::new(parent);
    let prompt_token = token.clone();
    operation.connect_is_showing_notify(move |operation| {
        if prompt_token.is_cancelled() && operation.is_showing() {
            let operation = operation.clone();
            glib::idle_add_local_once(move || abort_mount_prompt(&operation));
        }
    });
    let (send, mut receive) = tokio::sync::oneshot::channel();
    file.mount_enclosing_volume(
        gio::MountMountFlags::NONE,
        Some(&operation),
        None::<&gio::Cancellable>,
        move |result| {
            let _ = send.send(result);
        },
    );
    let mount = tokio::select! {
        result = &mut receive => result,
        _ = token.cancelled() => {
            abort_mount_prompt(&operation);
            // Let GIO report whether the server created a mount despite cancellation.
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
    match result {
        Ok(path) => Ok((
            path,
            newly_mounted.then(|| PendingGvfsMount(Some(uri.to_owned()))),
        )),
        Err(error) => {
            if newly_mounted {
                let _ = cleanup_gvfs(uri.to_owned()).await;
            }
            Err(error)
        }
    }
}

fn abort_mount_prompt(operation: &gtk::MountOperation) {
    if operation.is_showing() {
        operation.reply(gio::MountOperationResult::Aborted);
        operation.emit_by_name::<()>("aborted", &[]);
    }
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

struct PendingSshfsMount {
    path: Option<PathBuf>,
    source: String,
}

impl Drop for PendingSshfsMount {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let source = std::mem::take(&mut self.source);
            tauri::async_runtime::spawn_blocking(move || cleanup_sshfs(&path, &source));
        }
    }
}

fn cleanup_sshfs(path: &Path, source: &str) {
    let verify = || {
        let mounts = read_linux_mounts()?;
        unique_mount_at(&mounts, path)?
            .filter(|mount| mount.filesystem == "fuse.sshfs" && mount.source == Path::new(source))
            .map(|_| ())
            .ok_or_else(|| super::MOUNT_CHANGED.into())
    };
    let _ = unmount_fuse(&path.to_string_lossy(), verify);
    let _ = fs::remove_dir(path);
}

fn mount_sshfs(
    location: &NetworkLocation,
    token: &CancellationToken,
) -> Result<PendingSshfsMount, String> {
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
        .map_err(|error| error.to_string())?
        .keep();
    let uri = location.uri();
    let mut command = Command::new("sshfs");
    command
        .arg(source)
        .arg(&mount_point)
        .args(["-p", &port])
        .env("LC_ALL", "C")
        .args(["-o", &format!("fsname={uri}")])
        .args(ssh_options)
        .args(["-o", "ServerAliveInterval=15,ServerAliveCountMax=3"]);
    let result = run_mount(command, "networkLocations.errors.missingSftp", token).and_then(|()| {
        if token.is_cancelled() {
            Err(CONNECTION_CANCELLED.into())
        } else {
            Ok(())
        }
    });
    if let Err(error) = result {
        cleanup_sshfs(&mount_point, &uri);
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

    Ok(PendingSshfsMount {
        path: Some(mount_point),
        source: uri,
    })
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
    #[serde(skip)]
    any_user_can_unmount: bool,
}

fn parse_fstab(contents: &str) -> Vec<NfsLocation> {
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
            let permission = options
                .rsplit(',')
                .find(|option| matches!(*option, "user" | "users" | "nouser"));

            Some(NfsLocation {
                source: decode_mount_field(source),
                mount_point: decode_mount_field(mount_point),
                can_mount: matches!(permission, Some("user" | "users")),
                any_user_can_unmount: permission == Some("users"),
            })
        })
        .collect()
}

fn decode_mount_field(field: &str) -> String {
    String::from_utf8_lossy(&unescape_mount_field(field.as_bytes())).into_owned()
}

pub(crate) fn nfs_locations() -> Vec<NfsLocation> {
    fs::read_to_string("/etc/fstab").map_or_else(|_| Vec::new(), |contents| parse_fstab(&contents))
}

fn same_nfs_source(left: &str, right: &str) -> bool {
    left.split_once(":/")
        .zip(right.split_once(":/"))
        .is_some_and(|((left_host, left_export), (right_host, right_export))| {
            left_host.eq_ignore_ascii_case(right_host)
                && left_export.trim_end_matches('/') == right_export.trim_end_matches('/')
        })
}

fn connect_nfs(source: &str, token: &CancellationToken) -> Result<String, String> {
    let mounts = read_linux_mounts()?;
    if let Some(mount) = mounts.iter().find(|mount| {
        matches!(mount.filesystem.as_str(), "nfs" | "nfs4")
            && same_nfs_source(source, &mount.source.to_string_lossy())
    }) {
        if nfs_is_mounted(&mounts, source, &mount.path)? {
            return Ok(mount.path.to_string_lossy().into_owned());
        }
    }

    let entry = nfs_locations()
        .into_iter()
        .find(|entry| entry.can_mount && same_nfs_source(source, &entry.source))
        .ok_or(NFS_SETUP_HINT)?;
    mount_nfs_location(&entry.source, entry.mount_point, token)
}

pub(crate) fn can_disconnect_mount(mount: &LinuxMount, nfs: &[NfsLocation]) -> bool {
    match mount.filesystem.as_str() {
        "fuse.sshfs" => mount.path.to_str().is_some_and(is_managed_mount),
        "nfs" | "nfs4" => {
            let mut entries = nfs
                .iter()
                .filter(|entry| mount.path == Path::new(&entry.mount_point));
            entries.next().is_some_and(|entry| {
                entries.next().is_none()
                    && entry.can_mount
                    && same_nfs_source(&entry.source, &mount.source.to_string_lossy())
                    && (entry.any_user_can_unmount || nfs_mounted_by_current_user(mount))
            })
        }
        _ => false,
    }
}

fn nfs_mounted_by_current_user(mount: &LinuxMount) -> bool {
    use nix::unistd::{getuid, User};

    let Ok(Some(user)) = User::from_uid(getuid()) else {
        return false;
    };
    fs::read_to_string("/run/mount/utab")
        .is_ok_and(|contents| nfs_utab_owner_matches(&contents, mount, &user.name))
}

fn nfs_utab_owner_matches(contents: &str, mount: &LinuxMount, username: &str) -> bool {
    contents
        .lines()
        .rev()
        .find_map(|line| {
            let field = |key: &str| {
                line.split_whitespace()
                    .find_map(|part| part.strip_prefix(key))
                    .map(decode_mount_field)
            };
            let source = field("SRC=")?;
            let target = field("TARGET=")?;
            let root = field("ROOT=")?;
            if mount.path != Path::new(&target)
                || mount.root != Path::new(&root)
                || !same_nfs_source(&source, &mount.source.to_string_lossy())
                || field("ID=").is_some_and(|id| id.parse() != Ok(mount.id))
            {
                return None;
            }
            Some(field("OPTS=").is_some_and(|options| {
                options
                    .split(',')
                    .any(|option| option.strip_prefix("user=") == Some(username))
            }))
        })
        .unwrap_or(false)
}

fn nfs_is_mounted(mounts: &[LinuxMount], source: &str, mount_point: &Path) -> Result<bool, String> {
    let busy = "networkLocations.errors.busyMount";
    match unique_mount_at(mounts, mount_point).map_err(|_| busy)? {
        None => Ok(false),
        Some(mount)
            if matches!(mount.filesystem.as_str(), "nfs" | "nfs4")
                && same_nfs_source(&mount.source.to_string_lossy(), source) =>
        {
            Ok(true)
        }
        Some(_) => Err(busy.into()),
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
        .is_some_and(|entry| entry.can_mount && same_nfs_source(&entry.source, source))
        || entries.next().is_some()
    {
        return Err(NFS_SETUP_HINT.to_string());
    }

    let path = Path::new(&mount_point);
    if !nfs_is_mounted(&read_linux_mounts()?, source, path)? {
        let mut command = Command::new("mount");
        command.args(["--target", &mount_point]);
        run_mount(command, "networkLocations.errors.missingMount", token)?;
        if !nfs_is_mounted(&read_linux_mounts()?, source, path)? {
            return Err("networkLocations.errors.cannotOpen".into());
        }
    }
    Ok(mount_point)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_sshfs_cleanup_preserves_files_in_mount_directory() {
        let fixture = tempfile::tempdir().unwrap();
        let mount_point = tempfile::tempdir_in(fixture.path()).unwrap().keep();
        let remote_file = mount_point.join("remote-file");
        fs::write(&remote_file, b"on the server").unwrap();
        cleanup_sshfs(&mount_point, "sftp://nas/");
        assert_eq!(fs::read(remote_file).unwrap(), b"on the server");
        let empty = tempfile::tempdir_in(fixture.path()).unwrap().keep();
        cleanup_sshfs(&empty, "sftp://nas/");
        assert!(!empty.exists());
    }

    #[test]
    fn verifies_nfs_source_mount_visibility_and_utab_owner() {
        use crate::dir_reader::mount::read_mounts_from;

        let nfs = "23 1 0:23 / /mnt/backups rw - nfs4 NAS:/Backups/ rw\n";
        let mounts = read_mounts_from(nfs.as_bytes()).unwrap();
        let target = Path::new("/mnt/backups");
        assert!(nfs_is_mounted(&mounts, "nas:/Backups", target).unwrap());
        assert!(nfs_is_mounted(&mounts, "nas:/backups", target).is_err());
        let covered = format!("{nfs}24 23 0:24 / /mnt/backups rw - tmpfs tmpfs rw\n");
        assert!(nfs_is_mounted(
            &read_mounts_from(covered.as_bytes()).unwrap(),
            "nas:/Backups",
            target
        )
        .is_err());

        let utab = "ID=23 SRC=nas:/Backups TARGET=/mnt/backups ROOT=/ OPTS=user=alex";
        assert!(nfs_utab_owner_matches(utab, &mounts[0], "alex"));
        assert!(!nfs_utab_owner_matches(utab, &mounts[0], "root"));
        assert!(!nfs_utab_owner_matches(
            &utab.replace("ID=23", "ID=24"),
            &mounts[0],
            "alex"
        ));
        let fstab = parse_fstab("nas:/Backups /mnt/backups nfs users 0 0\n");
        assert!(can_disconnect_mount(&mounts[0], &fstab));
    }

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
