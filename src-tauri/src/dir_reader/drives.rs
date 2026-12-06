// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::utils::normalize_path;
use std::collections::HashSet;

#[cfg(target_os = "linux")]
use super::drives_platform::{
    append_linux_gvfs_network_mounts, mount_point_last_component, should_skip_linux_mount,
};
#[cfg(windows)]
use super::drives_platform::{append_windows_network_drives, append_windows_wsl_drives};
use super::types::DriveInfo;
use sysinfo::Disks;

pub fn get_system_drives() -> Result<Vec<DriveInfo>, String> {
    let disks = Disks::new_with_refreshed_list();
    let mut drives: Vec<DriveInfo> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    #[cfg(target_os = "linux")]
    let mounts = super::mount::read_linux_mounts().unwrap_or_default();
    #[cfg(target_os = "linux")]
    let nfs = super::network_shares::linux::nfs_locations();

    for disk in disks.iter() {
        let mount_point = disk.mount_point().to_string_lossy().to_string();
        let path = normalize_path(&mount_point);

        let total_space = disk.total_space();
        let available_space = disk.available_space();

        let file_system = disk.file_system().to_string_lossy();
        #[cfg(target_os = "linux")]
        let is_network_fs = super::drives_platform::is_network_filesystem(&file_system);

        #[cfg(target_os = "linux")]
        if (total_space == 0 && !is_network_fs)
            || should_skip_linux_mount(&file_system, &disk.name().to_string_lossy(), &mount_point)
        {
            continue;
        }

        #[cfg(windows)]
        if total_space == 0 {
            continue;
        }

        if !seen_paths.insert(path.clone()) {
            continue;
        }

        let used_space = total_space.saturating_sub(available_space);
        let percent_used = if total_space > 0 {
            ((used_space as f64 / total_space as f64) * 100.0).round()
        } else {
            0.0
        };

        #[cfg(not(target_os = "linux"))]
        let is_network_fs = matches!(
            file_system.to_ascii_lowercase().as_str(),
            "nfs"
                | "nfs4"
                | "cifs"
                | "smbfs"
                | "fuse.sshfs"
                | "fuse.rclone"
                | "fuse.gvfsd-fuse"
                | "afpfs"
        );

        let drive_type = if is_network_fs {
            "Network".to_string()
        } else {
            match disk.kind() {
                sysinfo::DiskKind::HDD => "HDD".to_string(),
                sysinfo::DiskKind::SSD => "SSD".to_string(),
                sysinfo::DiskKind::Unknown(_) => "Unknown".to_string(),
            }
        };

        let display_name = {
            #[cfg(windows)]
            {
                let volume_label = disk.name().to_string_lossy().to_string();
                if volume_label.is_empty() {
                    format!("Local Disk ({})", mount_point.trim_end_matches('\\'))
                } else {
                    format!("{} ({})", volume_label, mount_point.trim_end_matches('\\'))
                }
            }
            #[cfg(target_os = "linux")]
            {
                if mount_point == "/" {
                    "/".to_string()
                } else {
                    mount_point_last_component(&mount_point)
                }
            }
        };

        let device_path = disk.name().to_string_lossy().into_owned();
        let can_disconnect = None;
        #[cfg(target_os = "linux")]
        let (device_path, can_disconnect) = if is_network_fs {
            if let Some(mount) = super::mount::unique_mount_at(&mounts, disk.mount_point())
                .ok()
                .flatten()
                .filter(|mount| mount.filesystem == file_system)
            {
                let source = mount.source.to_string_lossy().into_owned();
                let allowed = super::network_shares::linux::can_disconnect_mount(mount, &nfs);
                (source, Some(allowed))
            } else {
                (device_path, Some(false))
            }
        } else {
            (device_path, can_disconnect)
        };

        #[cfg(target_os = "linux")]
        let (display_name, network_uri) = if file_system == "fuse.sshfs" {
            tauri::Url::parse(&device_path)
                .ok()
                .filter(|uri| uri.scheme() == "sftp")
                .and_then(|uri| {
                    let username = urlencoding::decode(uri.username()).ok()?;
                    let name = super::drives_platform::sftp_display_name(
                        uri.host_str()?,
                        Some(&username),
                        uri.port(),
                    );
                    Some((name, Some(device_path.clone())))
                })
                .unwrap_or((display_name, None))
        } else if matches!(file_system.as_ref(), "nfs" | "nfs4") {
            device_path
                .split_once(":/")
                .map(|(host, export)| {
                    let host = host.to_ascii_lowercase();
                    let path = export.trim_end_matches('/');
                    let export = path
                        .rsplit('/')
                        .next()
                        .filter(|name| !name.is_empty())
                        .unwrap_or("/");
                    let uri = format!(
                        "nfs://{}/{}",
                        host,
                        super::network_shares::encode_path(path)
                    );
                    (format!("{export} ({host})"), Some(uri))
                })
                .unwrap_or((display_name, None))
        } else {
            (display_name, None)
        };
        #[cfg(windows)]
        let network_uri = None;

        drives.push(DriveInfo {
            name: display_name,
            path,
            mount_point,
            file_system: file_system.into_owned(),
            drive_type,
            total_space,
            available_space,
            used_space,
            percent_used,
            is_removable: disk.is_removable(),
            is_read_only: disk.is_read_only(),
            is_mounted: true,
            device_path,
            can_disconnect,
            network_uri,
        });
    }

    #[cfg(target_os = "linux")]
    append_linux_gvfs_network_mounts(&mut drives, &mut seen_paths);

    #[cfg(windows)]
    append_windows_network_drives(&mut drives, &mut seen_paths);

    #[cfg(windows)]
    append_windows_wsl_drives(&mut drives, &mut seen_paths);

    drives.sort_by(|first, second| first.path.cmp(&second.path));

    Ok(drives)
}
