// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::utils::normalize_path;
use std::collections::HashSet;
use sysinfo::Disks;

#[cfg(target_os = "linux")]
use super::drives_platform::{
    append_linux_gvfs_network_mounts, is_network_filesystem, mount_point_last_component,
    should_skip_linux_mount, FYLVO_FILESYSTEM,
};
#[cfg(windows)]
use super::drives_platform::{
    append_windows_letter_drives, append_windows_unc_connections, append_windows_wsl_drives,
    letter_drive_name,
};
use super::types::{DriveInfo, DriveLists};

pub fn get_system_drives() -> Result<Vec<DriveInfo>, String> {
    Ok(get_drive_lists()?.mounted)
}

pub fn get_drive_lists() -> Result<DriveLists, String> {
    let mut drives = Vec::new();
    let mut seen_paths = HashSet::new();
    #[cfg(target_os = "linux")]
    let volumes = crate::system_integration::drives::linux::volumes();
    #[cfg(not(target_os = "linux"))]
    let unmounted = Vec::new();

    #[cfg(target_os = "linux")]
    append_linux_drives(&mut drives, &mut seen_paths, &volumes)?;

    #[cfg(windows)]
    {
        append_windows_letter_drives(&mut drives, &mut seen_paths);
        append_windows_unc_connections(&mut drives, &mut seen_paths);
        for disk in Disks::new_with_refreshed_list().iter() {
            let mount_point = disk.mount_point().to_string_lossy().into_owned();
            let path = normalize_path(&mount_point);
            if disk.total_space() == 0 || !seen_paths.insert(path.clone()) {
                continue;
            }

            let name = letter_drive_name(
                mount_point.trim_end_matches('\\'),
                &disk.name().to_string_lossy(),
                "Local Disk",
            );
            let can_eject = crate::system_integration::drives::is_ejectable(&mount_point);
            let volume = crate::system_integration::drives::volume_id(&mount_point);
            let mut drive = drive_from_disk(disk, name, path, mount_point, volume);
            drive.can_eject = can_eject;
            drive.is_removable |= can_eject;
            drives.push(drive);
        }
        append_windows_wsl_drives(&mut drives, &mut seen_paths);
    }

    drives.sort_by(|first, second| first.path.cmp(&second.path));
    // A drive mounted while the lists were read shows up once, as mounted.
    #[cfg(target_os = "linux")]
    let unmounted = {
        let mounted: HashSet<_> = drives
            .iter()
            .filter_map(|drive| std::fs::canonicalize(&drive.device_path).ok())
            .collect();
        volumes
            .iter()
            .filter(|volume| !mounted.contains(volume.device()))
            .filter_map(crate::system_integration::drives::linux::Volume::unmounted_drive)
            .collect()
    };
    Ok(DriveLists {
        mounted: drives,
        unmounted,
    })
}

fn drive_from_disk(
    disk: &sysinfo::Disk,
    name: String,
    path: String,
    mount_point: String,
    mount_id: Option<String>,
) -> DriveInfo {
    let total_space = disk.total_space();
    let available_space = disk.available_space();
    let used_space = total_space.saturating_sub(available_space);
    let drive_type = match disk.kind() {
        sysinfo::DiskKind::HDD => "HDD",
        sysinfo::DiskKind::SSD => "SSD",
        sysinfo::DiskKind::Unknown(_) => "Unknown",
    };
    DriveInfo {
        name,
        path,
        mount_point,
        file_system: disk.file_system().to_string_lossy().into_owned(),
        drive_type: drive_type.into(),
        total_space,
        available_space,
        used_space,
        percent_used: space_percent(used_space, total_space),
        is_removable: disk.is_removable(),
        is_read_only: disk.is_read_only(),
        is_mounted: true,
        device_path: disk.name().to_string_lossy().into_owned(),
        can_disconnect: None,
        network_uri: None,
        mount_id,
        can_eject: false,
    }
}

fn space_percent(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64 * 100.0).round()
    }
}

#[cfg(target_os = "linux")]
fn append_linux_drives(
    drives: &mut Vec<DriveInfo>,
    seen_paths: &mut HashSet<String>,
    volumes: &[crate::system_integration::drives::linux::Volume],
) -> Result<(), String> {
    use super::mount::{read_linux_mounts, visible_mount_in_table};
    use super::network_shares::linux;
    use sysinfo::DiskRefreshKind;

    let mounts = read_linux_mounts()?;
    let nfs = linux::nfs_locations();
    let mut disks = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing());
    let mut shown_volumes = HashSet::new();

    for mount in mounts
        .iter()
        .filter(|mount| visible_mount_in_table(&mounts, mount))
    {
        let mount_point = mount.path.to_string_lossy().into_owned();
        let device_path = mount.source.to_string_lossy().into_owned();
        let file_system = &mount.filesystem;
        if file_system == FYLVO_FILESYSTEM {
            let path = normalize_path(&mount_point);
            if seen_paths.insert(path.clone()) {
                drives.push(fylvo_drive(mount, &mounts, path));
            }
            continue;
        }
        let volume = mount
            .source
            .starts_with("/dev/")
            .then(|| std::fs::canonicalize(&mount.source).ok())
            .flatten()
            .and_then(|device| volumes.iter().find(|volume| volume.device() == device));
        // A disk of this computer shows wherever it is mounted (for example /data from fstab),
        // once: btrfs subvolumes and bind mounts of it are no further drives.
        match volume {
            Some(volume) if !shown_volumes.insert(volume.device()) => continue,
            Some(_) => {}
            None if should_skip_linux_mount(file_system, &device_path, &mount_point) => continue,
            None => {}
        }

        let path = normalize_path(&mount_point);
        // An internal disk mounted from fstab has a folder name such as "data", show its label.
        let name = match volume.filter(|volume| volume.is_internal()) {
            Some(volume) => volume.name().to_string(),
            None => mount_point_last_component(&mount_point),
        };
        let mount_id = Some(mount.id.to_string());
        let drive = if is_network_filesystem(file_system) {
            let (name, network_uri) = network_display(file_system, &device_path, name);
            let (unique_id, (total_space, available_space)) = network_capacity(mount, &mounts);
            let used_space = total_space.saturating_sub(available_space);
            DriveInfo {
                name,
                path: path.clone(),
                mount_point,
                file_system: file_system.clone(),
                drive_type: "Network".into(),
                total_space,
                available_space,
                used_space,
                percent_used: space_percent(used_space, total_space),
                is_removable: false,
                is_read_only: mount.read_only,
                is_mounted: true,
                device_path,
                can_disconnect: Some(
                    unique_id.is_some() && linux::can_disconnect_mount(mount, &nfs),
                ),
                network_uri,
                mount_id: unique_id.map(|id| id.to_string()).or(mount_id),
                can_eject: false,
            }
        } else {
            let Some(disk) = disks.iter_mut().find(|disk| {
                disk.mount_point() == mount.path
                    && disk.file_system() == file_system.as_str()
                    && disk.name() == mount.source.as_os_str()
            }) else {
                continue;
            };
            disk.refresh_specifics(DiskRefreshKind::nothing().with_kind().with_storage());
            if disk.total_space() == 0 {
                continue;
            }
            let mut drive = drive_from_disk(disk, name, path.clone(), mount_point, mount_id);
            drive.is_read_only = mount.read_only;
            if let Some(volume) = volume.filter(|volume| !volume.is_internal()) {
                drive.is_removable = true;
                drive.can_eject = volume.can_eject();
            }
            drive
        };
        if seen_paths.insert(path) {
            drives.push(drive);
        }
    }

    append_linux_gvfs_network_mounts(drives, seen_paths);
    Ok(())
}

/// A Fylvo Desktop drive, listed apart from the disks as "Cloud" (like OneDrive on Windows).
#[cfg(target_os = "linux")]
fn fylvo_drive(
    mount: &super::mount::LinuxMount,
    mounts: &[super::mount::LinuxMount],
    path: String,
) -> DriveInfo {
    // The server's quota, read with a time limit like a network share.
    let (_, (total_space, available_space)) = network_capacity(mount, mounts);
    let used_space = total_space.saturating_sub(available_space);
    let mount_point = mount.path.to_string_lossy().into_owned();
    DriveInfo {
        name: mount_point_last_component(&mount_point),
        path,
        mount_point,
        file_system: mount.filesystem.clone(),
        drive_type: "Cloud".into(),
        total_space,
        available_space,
        used_space,
        percent_used: space_percent(used_space, total_space),
        is_removable: false,
        is_read_only: mount.read_only,
        is_mounted: true,
        device_path: mount.source.to_string_lossy().into_owned(),
        can_disconnect: Some(false),
        network_uri: None,
        mount_id: Some(mount.id.to_string()),
        can_eject: false,
    }
}

#[cfg(target_os = "linux")]
fn network_display(filesystem: &str, source: &str, fallback: String) -> (String, Option<String>) {
    let display = if filesystem == "fuse.sshfs" {
        tauri::Url::parse(source)
            .ok()
            .filter(|uri| uri.scheme() == "sftp")
            .and_then(|uri| {
                let username = urlencoding::decode(uri.username()).ok()?;
                let name = super::drives_platform::sftp_display_name(
                    uri.host_str()?,
                    Some(&username),
                    uri.port(),
                );
                Some((name, Some(source.to_owned())))
            })
    } else if matches!(filesystem, "nfs" | "nfs4") {
        source.split_once(":/").map(|(host, export)| {
            let host = host.to_ascii_lowercase();
            let path = export.trim_end_matches('/');
            let export = path
                .rsplit('/')
                .next()
                .filter(|name| !name.is_empty())
                .unwrap_or("/");
            let uri = format!("nfs://{host}/{}", super::network_shares::encode_path(path));
            (format!("{export} ({host})"), Some(uri))
        })
    } else {
        None
    };
    display.unwrap_or((fallback, None))
}

#[cfg(target_os = "linux")]
fn network_capacity(
    mount: &super::mount::LinuxMount,
    mounts: &[super::mount::LinuxMount],
) -> (Option<u64>, Capacity) {
    use std::{
        collections::HashMap,
        path::PathBuf,
        sync::{mpsc, LazyLock, Mutex},
        time::{Duration, Instant},
    };

    const TIMEOUT: Duration = Duration::from_millis(2500);
    const REFRESH_INTERVAL: Duration = Duration::from_secs(5);
    struct Probe {
        id: u64,
        started: Instant,
        unique_id: Option<u64>,
        result: Option<Capacity>,
        pending: Option<mpsc::Receiver<CapacityUpdate>>,
    }
    static PROBES: LazyLock<Mutex<HashMap<PathBuf, Probe>>> = LazyLock::new(Mutex::default);

    let mut probes = PROBES.lock().unwrap();
    // Keep what a probe learned while its mount exists; drive events can be minutes apart.
    probes.retain(|path, probe| {
        while let Some(pending) = &probe.pending {
            match pending.try_recv() {
                Ok(CapacityUpdate::MountId(id)) => probe.unique_id = id,
                Ok(CapacityUpdate::Measured(result)) => {
                    probe.result = result;
                    probe.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => probe.pending = None,
                // A hard NFS mount can keep the syscall alive after its capacity expires.
                Err(mpsc::TryRecvError::Empty) => return true,
            }
        }
        mounts.iter().any(|mount| mount.path == *path)
    });
    let probe = probes.entry(mount.path.clone()).or_insert_with(|| Probe {
        id: mount.id,
        started: Instant::now() - REFRESH_INTERVAL,
        unique_id: None,
        result: None,
        pending: None,
    });
    if probe.pending.is_none()
        && (probe.id != mount.id || probe.started.elapsed() >= REFRESH_INTERVAL)
    {
        let (send, receive) = mpsc::channel();
        let path = mount.path.clone();
        let id = mount.id;
        let started = Instant::now();
        // A new mount ID or capacity is announced; the drive watcher debounces both.
        let same_mount = probe.id == id;
        let id_known = same_mount && probe.unique_id.is_some();
        let cached = probe.result.filter(|_| same_mount);
        if std::thread::Builder::new()
            .spawn(move || {
                let result = read_network_capacity(&path, id, &send, id_known);
                let measured = (started.elapsed() <= TIMEOUT).then_some(result).flatten();
                let _ = send.send(CapacityUpdate::Measured(measured));
                if measured.is_some() && measured != cached {
                    crate::drive_watcher::notify();
                }
            })
            .is_ok()
        {
            probe.pending = Some(receive);
        }
        if probe.id != id {
            probe.unique_id = None;
            probe.result = None;
        }
        probe.id = id;
        probe.started = started;
    }
    if probe.id != mount.id {
        return (None, Capacity::default());
    }
    let capacity = if probe.pending.is_some() && probe.started.elapsed() > TIMEOUT {
        Capacity::default()
    } else {
        probe.result.unwrap_or_default()
    };
    (probe.unique_id, capacity)
}

#[cfg(target_os = "linux")]
type Capacity = (u64, u64);

#[cfg(target_os = "linux")]
enum CapacityUpdate {
    MountId(Option<u64>),
    Measured(Option<Capacity>),
}

#[cfg(target_os = "linux")]
fn read_network_capacity(
    path: &std::path::Path,
    expected_id: u64,
    updates: &std::sync::mpsc::Sender<CapacityUpdate>,
    id_known: bool,
) -> Option<Capacity> {
    use std::{mem::MaybeUninit, os::fd::AsRawFd};

    use crate::system_integration::linux_fs::{mount_id, open_path, unique_mount_id};

    let file = open_path(path, 0).ok()?;
    if mount_id(&file).ok() != Some(expected_id) {
        return None;
    }
    let unique_id = unique_mount_id(&file);
    let _ = updates.send(CapacityUpdate::MountId(unique_id));
    if !id_known && unique_id.is_some() {
        // Disconnect needs this ID; the refresh that started the probe could not show it.
        crate::drive_watcher::notify();
    }
    let mut stats = MaybeUninit::uninit();
    if unsafe { libc::fstatvfs(file.as_raw_fd(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    let stats = unsafe { stats.assume_init() };
    Some((
        stats.f_blocks.saturating_mul(stats.f_frsize),
        stats.f_bavail.saturating_mul(stats.f_frsize),
    ))
}
