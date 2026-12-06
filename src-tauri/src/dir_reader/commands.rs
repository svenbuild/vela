// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::drives;
use super::mount;
use super::mountable;
use super::network_shares;
use super::path_helpers;
use super::read::{self, DirItemCountOptions, ReadDirOptions};
use super::types::{
    DirContents, DirEntry, DirEntryItemCount, DirEntryLinkMetadata, DriveInfo, MountableDevice,
};

#[tauri::command]
pub async fn read_dir(
    path: String,
    options: Option<ReadDirOptions>,
) -> Result<DirContents, String> {
    tauri::async_runtime::spawn_blocking(move || read::read_dir(path, options))
        .await
        .map_err(|join_error| format!("Failed to read directory: {join_error}"))?
}

#[tauri::command]
pub async fn read_gallery_folder(
    path: String,
    extensions: Vec<String>,
) -> Result<Vec<DirEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || read::read_gallery_folder(path, extensions))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn read_dir_with_timeout(
    path: String,
    timeout_ms: Option<u64>,
    options: Option<ReadDirOptions>,
) -> Result<DirContents, String> {
    read::read_dir_with_timeout(path, timeout_ms.unwrap_or(5000), options).await
}

#[tauri::command]
pub async fn get_dir_entry_with_timeout(
    path: String,
    timeout_ms: Option<u64>,
) -> Result<super::types::DirEntry, String> {
    read::get_dir_entry_with_timeout(path, timeout_ms.unwrap_or(2500)).await
}

#[tauri::command]
pub async fn get_link_metadata_batch(
    paths: Vec<String>,
    options: Option<ReadDirOptions>,
) -> Result<Vec<DirEntryLinkMetadata>, String> {
    tauri::async_runtime::spawn_blocking(move || read::get_link_metadata_batch(paths, options))
        .await
        .map_err(|join_error| format!("Failed to read link metadata: {join_error}"))
}

#[tauri::command]
pub async fn get_dir_item_counts_batch(
    paths: Vec<String>,
    options: Option<DirItemCountOptions>,
) -> Result<Vec<DirEntryItemCount>, String> {
    tauri::async_runtime::spawn_blocking(move || read::get_dir_item_counts_batch(paths, options))
        .await
        .map_err(|join_error| format!("Failed to read directory item counts: {join_error}"))
}

#[tauri::command]
pub fn resolve_windows_directory_shortcut(path: String) -> Result<Option<String>, String> {
    read::resolve_windows_directory_shortcut(path)
}

#[tauri::command]
pub async fn get_system_drives() -> Result<Vec<DriveInfo>, String> {
    tauri::async_runtime::spawn_blocking(drives::get_system_drives)
        .await
        .map_err(|join_error| format!("Failed to enumerate system drives: {join_error}"))?
}

#[tauri::command]
pub async fn get_mountable_devices() -> Result<Vec<MountableDevice>, String> {
    tauri::async_runtime::spawn_blocking(mountable::get_mountable_devices)
        .await
        .map_err(|join_error| format!("Failed to list mountable devices: {join_error}"))?
}

#[tauri::command]
pub async fn mount_drive(device_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || mount::mount_drive(device_path))
        .await
        .map_err(|join_error| format!("Failed to mount the device: {join_error}"))?
}

#[tauri::command]
pub async fn disconnect_drive(
    device_path: String,
    mount_point: String,
    drive_type: String,
    filesystem: String,
    mount_id: Option<String>,
) -> Result<(), String> {
    mount::disconnect_drive(device_path, mount_point, drive_type, filesystem, mount_id).await
}

#[tauri::command]
pub async fn mount_network_share(
    window: tauri::Window,
    request_id: String,
    location: network_shares::NetworkLocation,
) -> Result<network_shares::NetworkConnection, String> {
    network_shares::connect(window, request_id, location).await
}

#[tauri::command]
pub fn register_network_connection(
    window: tauri::Window,
    request_id: String,
) -> Result<(), String> {
    use tauri::Manager;
    window
        .state::<network_shares::ConnectionRequests>()
        .register(&window, request_id)
}

#[tauri::command]
pub fn finish_network_connection(window: tauri::Window, request_id: String) -> Result<(), String> {
    use tauri::Manager;
    window
        .state::<network_shares::ConnectionRequests>()
        .finish(&window, request_id)
}

#[tauri::command]
pub fn cancel_network_connection(window: tauri::Window, request_id: String) {
    use tauri::Manager;
    window
        .state::<network_shares::ConnectionRequests>()
        .cancel(&window, request_id);
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn get_nfs_locations() -> Result<Vec<network_shares::linux::NfsLocation>, String> {
    tauri::async_runtime::spawn_blocking(network_shares::linux::nfs_locations_with_status)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
#[tauri::command]
pub async fn mount_nfs_location(
    window: tauri::Window,
    request_id: String,
    source: String,
    mount_point: String,
) -> Result<String, String> {
    network_shares::with_connection_deadline(&window, request_id, async move |token, _| {
        tauri::async_runtime::spawn_blocking(move || {
            network_shares::linux::mount_nfs_location(&source, mount_point, &token)
        })
        .await
        .map_err(|error| error.to_string())?
    })
    .await
}

#[tauri::command]
pub fn get_parent_dir(path: String) -> Option<String> {
    path_helpers::get_parent_dir(path)
}

#[tauri::command]
pub fn path_exists(path: String) -> bool {
    path_helpers::path_exists(path)
}

#[tauri::command]
pub async fn path_exists_with_timeout(path: String, timeout_ms: Option<u64>) -> Option<bool> {
    path_helpers::path_exists_with_timeout(path, timeout_ms.unwrap_or(2500)).await
}

#[tauri::command]
pub fn paths_are_directories(paths: Vec<String>) -> Vec<bool> {
    paths
        .into_iter()
        .map(|path| {
            std::path::Path::new(&path)
                .symlink_metadata()
                .map(|meta| meta.is_dir())
                .unwrap_or(false)
        })
        .collect()
}

pub fn path_volume_is_case_sensitive(path: String) -> Result<bool, String> {
    super::path_volume::resolve_path_volume_case_sensitive(&path)
}
