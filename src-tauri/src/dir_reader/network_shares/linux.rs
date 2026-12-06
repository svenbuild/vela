// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{
    bracket_ipv6, gvfs, NetworkLocation, NetworkProtocol, NetworkWork, PendingMount,
    CONNECTION_CANCELLED, CONNECTION_TIMED_OUT, CONNECTION_TIMEOUT,
};
use crate::dir_reader::drives_platform::{gvfs_network_mount_uri, linux_gvfs_root};
use crate::dir_reader::mount::{
    linux_mount_id, read_linux_mounts, unique_mount_at, unmount_fuse, LinuxMount,
};
use crate::process_runner::{run_command_captured_until, ProcessRunError};
use crate::utils::unescape_mount_field;
use gtk::{gio, glib, prelude::*};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

const NFS_SETUP_HINT: &str = "networkLocations.nfsSetup";

pub(super) async fn connect(
    window: tauri::Window,
    location: &NetworkLocation,
    token: CancellationToken,
    pause: watch::Sender<bool>,
) -> Result<PendingMount, String> {
    if location.protocol == NetworkProtocol::Nfs {
        let source = format!("{}:{}", bracket_ipv6(&location.host), location.remote_path);
        return tauri::async_runtime::spawn_blocking(move || connect_nfs(&source, &token))
            .await
            .map_err(|error| error.to_string())?;
    }

    let uri = location.uri();
    let work =
        NetworkWork::start(gvfs_share_key(&uri).ok_or("networkLocations.errors.invalidAddress")?)?;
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
        let (send, receive) = tokio::sync::oneshot::channel();
        let parent = window.clone();
        let worker_token = token.clone();
        window
            .run_on_main_thread(move || {
                let parent = parent.gtk_window().ok();
                glib::MainContext::default().spawn_local(async move {
                    let result =
                        mount_gvfs(&uri, parent.as_ref(), &worker_token, pause, work).await;
                    let _ = send.send(result);
                });
            })
            .map_err(|error| error.to_string())?;
        return receive.await.map_err(|error| error.to_string())?;
    }

    if location.protocol == NetworkProtocol::Sftp {
        let location = location.clone();
        return tauri::async_runtime::spawn_blocking(move || mount_sshfs(&location, &token, work))
            .await
            .map_err(|error| error.to_string())?;
    }

    Err("networkLocations.errors.missingSmb".to_string())
}

pub(super) fn gvfs_share_key(uri: &str) -> Option<String> {
    let url = tauri::Url::parse(uri).ok()?;
    let protocol = url.scheme();
    let host = url.host_str()?.to_ascii_lowercase();
    let port = url
        .port()
        .unwrap_or(if protocol == "smb" { 445 } else { 22 });
    let share = if protocol == "smb" {
        urlencoding::decode(url.path().split('/').nth(1)?)
            .ok()?
            .to_lowercase()
    } else {
        String::new()
    };
    Some(format!("{protocol}://{host}:{port}/{share}"))
}

async fn mount_gvfs(
    uri: &str,
    parent: Option<&gtk::ApplicationWindow>,
    token: &CancellationToken,
    pause: watch::Sender<bool>,
    work: NetworkWork,
) -> Result<PendingMount, String> {
    if token.is_cancelled() {
        return Err(CONNECTION_CANCELLED.into());
    }
    let before = tauri::async_runtime::spawn_blocking(gvfs::list_mounts)
        .await
        .map_err(|error| error.to_string())?;
    if token.is_cancelled() {
        return Err(CONNECTION_CANCELLED.into());
    }
    let file = gio::File::for_uri(uri);
    let operation = gtk::MountOperation::new(parent);
    let prompt_token = token.clone();
    operation.connect_is_showing_notify(move |operation| {
        let showing = operation.is_showing();
        pause.send_replace(showing);
        if prompt_token.is_cancelled() && showing {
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

    let mut pending = if newly_mounted {
        let uri = uri.to_owned();
        let mount = tauri::async_runtime::spawn_blocking(move || {
            let path = gio::File::for_uri(&uri).path();
            let key = gvfs_share_key(&uri);
            let mut added = gvfs::list_mounts()
                .into_iter()
                .filter(|mount| !before.iter().any(|previous| previous.same_backend(mount)))
                .collect::<Vec<_>>();

            if let Some(index) = added.iter().position(|mount| {
                !mount.path.is_empty()
                    && path
                        .as_ref()
                        .is_some_and(|path| path.starts_with(&mount.path))
            }) {
                return Some(added.swap_remove(index));
            }
            let mut matching = added.into_iter().filter(|mount| {
                gvfs_network_mount_uri(&mount.name).and_then(|uri| gvfs_share_key(&uri)) == key
            });
            let mount = matching.next()?;
            matching.next().is_none().then_some(mount)
        })
        .await
        .map_err(|error| error.to_string())?
        .ok_or(super::MOUNT_CHANGED)?;
        PendingMount::new(String::new(), move |commit| {
            if !commit {
                tauri::async_runtime::spawn_blocking(move || {
                    let _work = work;
                    let _ = mount.unmount();
                });
            }
        })
    } else {
        PendingMount::existing(String::new())
    };

    pending.path = tokio::select! {
        biased;
        _ = token.cancelled() => return Err(CONNECTION_CANCELLED.into()),
        result = resolve_gvfs_path(uri, &file) => result?,
    };
    Ok(pending)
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
    let path = path?;
    let root = linux_gvfs_root();
    if !path.starts_with(&root) || path == root {
        return None;
    }
    let id = gvfs::fuse_mount_id(&root)?;
    if linux_mount_id(&path) != Some(id) {
        return None;
    }
    path.into_os_string().into_string().ok()
}

fn cleanup_sshfs(path: &Path, mount_id: Option<u64>) {
    if let Some(id) = mount_id {
        let verify = || {
            (linux_mount_id(path) == Some(id))
                .then_some(())
                .ok_or_else(|| super::MOUNT_CHANGED.into())
        };
        let _ = unmount_fuse(&path.to_string_lossy(), verify);
    }
    let _ = fs::remove_dir(path);
}

fn mount_sshfs(
    location: &NetworkLocation,
    token: &CancellationToken,
    work: NetworkWork,
) -> Result<PendingMount, String> {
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
    let result = run_mount(command, "networkLocations.errors.missingSftp", token);
    let mounts = read_linux_mounts()?;
    let mount_id = unique_mount_at(&mounts, &mount_point)?
        .filter(|mount| mount.filesystem == "fuse.sshfs" && mount.source == Path::new(&uri))
        .filter(|mount| linux_mount_id(&mount_point) == Some(mount.id))
        .map(|mount| mount.id);
    if let Err(error) = result {
        cleanup_sshfs(&mount_point, mount_id);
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

    let Some(mount_id) = mount_id else {
        cleanup_sshfs(&mount_point, None);
        return Err("networkLocations.errors.cannotOpen".into());
    };
    Ok(PendingMount::new(
        mount_point.to_string_lossy().into_owned(),
        move |commit| {
            if !commit {
                tauri::async_runtime::spawn_blocking(move || {
                    let _work = work;
                    cleanup_sshfs(&mount_point, Some(mount_id));
                });
            }
        },
    ))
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
    mounted: bool,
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
                mounted: false,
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

pub(crate) fn nfs_locations_with_status() -> Vec<NfsLocation> {
    let mounts = read_linux_mounts().unwrap_or_default();
    nfs_locations()
        .into_iter()
        .map(|mut entry| {
            entry.mounted = mounts.iter().any(|mount| {
                mount.path == Path::new(&entry.mount_point)
                    && matches_nfs_mount(mount, &entry.source)
                    && crate::dir_reader::mount::visible_mount_in_table(&mounts, mount)
            });
            entry
        })
        .collect()
}

pub(in crate::dir_reader) fn nfs_work(source: &str) -> Result<NetworkWork, String> {
    let (host, export) = source.split_once(":/").ok_or(NFS_SETUP_HINT)?;
    NetworkWork::start(format!(
        "nfs://{}/{}",
        host.to_ascii_lowercase(),
        export.trim_end_matches('/')
    ))
}

fn matches_nfs_mount(mount: &LinuxMount, source: &str) -> bool {
    matches!(mount.filesystem.as_str(), "nfs" | "nfs4")
        && same_nfs_source(&mount.source.to_string_lossy(), source)
}

fn same_nfs_source(left: &str, right: &str) -> bool {
    left.split_once(":/")
        .zip(right.split_once(":/"))
        .is_some_and(|((left_host, left_export), (right_host, right_export))| {
            left_host.eq_ignore_ascii_case(right_host)
                && left_export.trim_end_matches('/') == right_export.trim_end_matches('/')
        })
}

fn connect_nfs(source: &str, token: &CancellationToken) -> Result<PendingMount, String> {
    let work = nfs_work(source)?;
    let mounts = read_linux_mounts()?;
    for mount in mounts
        .iter()
        .filter(|mount| matches_nfs_mount(mount, source))
    {
        if linux_mount_id(&mount.path) == Some(mount.id) {
            return Ok(PendingMount::existing(
                mount.path.to_string_lossy().into_owned(),
            ));
        }
    }

    let entry = nfs_locations()
        .into_iter()
        .find(|entry| entry.can_mount && same_nfs_source(source, &entry.source))
        .ok_or(NFS_SETUP_HINT)?;
    mount_nfs(&entry.source, entry.mount_point, token, work)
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

fn nfs_mount_at(
    mounts: &[LinuxMount],
    source: &str,
    mount_point: &Path,
) -> Result<Option<u64>, String> {
    let busy = "networkLocations.errors.busyMount";
    match unique_mount_at(mounts, mount_point).map_err(|_| busy)? {
        None => Ok(None),
        Some(mount)
            if matches_nfs_mount(mount, source)
                && linux_mount_id(mount_point) == Some(mount.id) =>
        {
            Ok(Some(mount.id))
        }
        Some(_) => Err(busy.into()),
    }
}

pub(crate) fn mount_nfs_location(
    source: &str,
    mount_point: String,
    token: &CancellationToken,
) -> Result<PendingMount, String> {
    mount_nfs(source, mount_point, token, nfs_work(source)?)
}

fn mount_nfs(
    source: &str,
    mount_point: String,
    token: &CancellationToken,
    work: NetworkWork,
) -> Result<PendingMount, String> {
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
    if nfs_mount_at(&read_linux_mounts()?, source, path)?.is_some() {
        return Ok(PendingMount::existing(mount_point));
    }
    if token.is_cancelled() {
        return Err(CONNECTION_CANCELLED.into());
    }
    // Let the worker learn the outcome after the caller cancels.
    let result = super::super::mount::run_program(
        "mount",
        &["--target", &mount_point],
        super::super::mount::DEVICE_MOUNT_TIMEOUT,
    )
    .map_err(|error| {
        if error.is_missing_program() {
            "networkLocations.errors.missingMount".to_owned()
        } else {
            error.describe("mount")
        }
    })?;
    if !result.is_success() {
        return Err(result.error_text());
    }
    let id = nfs_mount_at(&read_linux_mounts()?, source, path)?
        .ok_or("networkLocations.errors.cannotOpen")?;
    let pending = PendingMount::new(mount_point.clone(), move |commit| {
        if !commit {
            tauri::async_runtime::spawn_blocking(move || {
                let _work = work;
                let _ = crate::dir_reader::mount::unmount_nfs(&mount_point, id);
            });
        }
    });
    Ok(pending)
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
        cleanup_sshfs(&mount_point, None);
        assert_eq!(fs::read(remote_file).unwrap(), b"on the server");
        let empty = tempfile::tempdir_in(fixture.path()).unwrap().keep();
        cleanup_sshfs(&empty, None);
        assert!(!empty.exists());
    }

    #[test]
    fn verifies_nfs_source_mount_visibility_and_utab_owner() {
        use crate::dir_reader::mount::read_mounts_from;

        let nfs = "23 1 0:23 / /mnt/backups rw - nfs4 NAS:/Backups/ rw\n";
        let mounts = read_mounts_from(nfs.as_bytes()).unwrap();
        let target = Path::new("/mnt/backups");
        assert!(matches_nfs_mount(&mounts[0], "nas:/Backups"));
        assert!(nfs_mount_at(&mounts, "nas:/Backups", target).is_err());
        assert!(nfs_mount_at(&mounts, "nas:/backups", target).is_err());
        let covered = format!("{nfs}24 23 0:24 / /mnt/backups rw - tmpfs tmpfs rw\n");
        assert!(nfs_mount_at(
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
