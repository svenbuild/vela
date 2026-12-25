// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use super::drives;
use super::mount;
use super::mountable;
use super::network_shares;
use super::path_helpers;
use super::read::{self, DirItemCountOptions, ReadDirOptions};
use super::types::{
    DirContents, DirEntry, DirEntryItemCount, DirEntryLinkMetadata, DriveInfo, DriveLists, MountableDevice,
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

/// The entries that changed since Windows wrote their size and times into the folder, for a
/// listing with `from_directory`.
#[tauri::command]
pub async fn get_outdated_dir_entries(
    path: String,
    options: Option<ReadDirOptions>,
    read_at_ms: Option<u64>,
) -> Result<Vec<DirEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        read::get_outdated_dir_entries(path, options, read_at_ms)
    })
    .await
    .map_err(|join_error| format!("Failed to read directory: {join_error}"))?
}

/// Fails when `read_dir` would fail, without reading the entries.
#[tauri::command]
pub async fn check_readable_dir(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || read::check_readable_dir(&path))
        .await
        .map_err(|join_error| format!("Failed to read directory: {join_error}"))?
}

const GALLERY_SCAN_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct GalleryScans {
    tokens: Mutex<HashMap<String, CancellationToken>>,
    workers: Mutex<HashMap<PathBuf, Weak<AsyncMutex<()>>>>,
}

impl GalleryScans {
    fn worker_for(&self, path: &str) -> Arc<AsyncMutex<()>> {
        #[cfg(windows)]
        let normalized = crate::utils::normalize_path(path).to_lowercase();
        #[cfg(windows)]
        let path = normalized.as_str();
        let key: PathBuf = Path::new(path).components().collect();
        let mut workers = self.workers.lock().unwrap();
        workers.retain(|_, worker| worker.strong_count() != 0);

        if let Some(worker) = workers.get(&key).and_then(Weak::upgrade) {
            return worker;
        }

        let worker = Arc::new(AsyncMutex::new(()));
        workers.insert(key, Arc::downgrade(&worker));
        worker
    }
}

#[tauri::command]
pub fn prepare_gallery_scan(scans: tauri::State<'_, GalleryScans>, request_id: String) {
    scans.tokens.lock().unwrap().entry(request_id).or_default();
}

#[tauri::command]
pub fn cancel_gallery_scan(scans: tauri::State<'_, GalleryScans>, request_id: String) {
    if let Some(token) = scans.tokens.lock().unwrap().remove(&request_id) {
        token.cancel();
    }
}

#[tauri::command]
pub async fn read_gallery_folder(
    scans: tauri::State<'_, GalleryScans>,
    request_id: String,
    path: String,
    extensions: Vec<String>,
) -> Result<read::GalleryListing, String> {
    let token = scans
        .tokens
        .lock()
        .unwrap()
        .get(&request_id)
        .cloned()
        .ok_or("Gallery scan cancelled")?;
    let worker = scans.worker_for(&path);
    let result = run_gallery_scan(worker, token, path, extensions).await;
    cancel_gallery_scan(scans, request_id);
    result
}

async fn run_gallery_scan(
    worker: Arc<AsyncMutex<()>>,
    token: CancellationToken,
    path: String,
    extensions: Vec<String>,
) -> Result<read::GalleryListing, String> {
    let entries = Arc::new(Mutex::new(Vec::new()));
    let worker_entries = Arc::clone(&entries);
    let worker_token = token.clone();
    let run = async move {
        let guard = worker.lock_owned().await;
        if worker_token.is_cancelled() {
            return Err("Gallery scan cancelled".into());
        }

        tauri::async_runtime::spawn_blocking(move || {
            // The blocking worker owns the lock even if its caller is cancelled during I/O.
            let _guard = guard;
            let deadline = Instant::now() + GALLERY_SCAN_TIMEOUT;
            read::read_gallery_folder(path, extensions, &worker_token, deadline, &worker_entries)
        })
        .await
        .map_err(|error| error.to_string())?
    };

    tokio::select! {
        biased;
        _ = token.cancelled() => Err("Gallery scan cancelled".into()),
        result = tokio::time::timeout(GALLERY_SCAN_TIMEOUT + Duration::from_secs(5), run) => {
            match result {
                Ok(listing) => listing,
                Err(_) => {
                    token.cancel();
                    read::GalleryListing::take_partial(&entries).ok_or("Gallery source timed out".into())
                }
            }
        }
    }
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

/// `get_dir_entry_with_timeout` for many paths; `None` where it fails. The time limit counts for
/// each path, and one that hangs does not hold up the others.
#[tauri::command]
pub async fn get_dir_entries_with_timeout(
    paths: Vec<String>,
    timeout_ms: Option<u64>,
) -> Vec<Option<DirEntry>> {
    let reads: Vec<_> = paths
        .into_iter()
        .map(|path| tauri::async_runtime::spawn(get_dir_entry_with_timeout(path, timeout_ms)))
        .collect();
    let mut entries = Vec::with_capacity(reads.len());
    for read in reads {
        entries.push(read.await.ok().and_then(Result::ok));
    }
    entries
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
pub async fn resolve_windows_local_file_shortcut(path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || read::resolve_windows_local_file_shortcut(path))
        .await
        .map_err(|join_error| format!("Failed to resolve shortcut: {join_error}"))
}

#[tauri::command]
pub async fn resolve_windows_directory_shortcut(path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || read::resolve_windows_directory_shortcut(path))
        .await
        .map_err(|join_error| format!("Failed to resolve shortcut: {join_error}"))?
}

#[tauri::command]
pub async fn get_system_drives() -> Result<Vec<DriveInfo>, String> {
    tauri::async_runtime::spawn_blocking(drives::get_system_drives)
        .await
        .map_err(|join_error| format!("Failed to enumerate system drives: {join_error}"))?
}

#[tauri::command]
pub async fn get_drive_lists() -> Result<DriveLists, String> {
    tauri::async_runtime::spawn_blocking(drives::get_drive_lists)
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
pub async fn path_exists(path: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || path_helpers::path_exists(path))
        .await
        .unwrap_or(false)
}

/// GVfs answers slower the more requests wait at the same time.
const SHARE_THREADS: usize = 8;

/// `path_exists` for many paths, all checked at the same time, but only a few at a time for SMB
/// folders that the desktop mounts.
#[tauri::command]
pub async fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    let (on_share, others): (Vec<_>, Vec<_>) = paths
        .into_iter()
        .enumerate()
        .partition(|(_, path)| crate::smb_share::is_smb_share(Path::new(path)));
    let mut exist = vec![false; on_share.len() + others.len()];
    let share_checks = (!on_share.is_empty())
        .then(|| tauri::async_runtime::spawn_blocking(move || check_on_share(on_share)));
    let checks: Vec<_> = others
        .into_iter()
        .map(|(place, path)| {
            let check =
                tauri::async_runtime::spawn_blocking(move || path_helpers::path_exists(path));
            (place, check)
        })
        .collect();
    for (place, check) in checks {
        exist[place] = check.await.unwrap_or(false);
    }
    if let Some(checks) = share_checks {
        for (place, exists) in checks.await.unwrap_or_default() {
            exist[place] = exists;
        }
    }
    exist
}

fn check_on_share(paths: Vec<(usize, String)>) -> Vec<(usize, bool)> {
    use rayon::prelude::*;

    let check = |(place, path)| (place, path_helpers::path_exists(path));
    match crate::utils::disk_threads(SHARE_THREADS.min(paths.len())) {
        Ok(threads) => threads.install(|| paths.into_par_iter().map(check).collect()),
        Err(_) => paths.into_iter().map(check).collect(),
    }
}

#[tauri::command]
pub async fn path_exists_with_timeout(
    path: String,
    timeout_ms: Option<u64>,
    directory_only: Option<bool>,
) -> Option<bool> {
    path_helpers::path_exists_with_timeout(
        path,
        timeout_ms.unwrap_or(2500),
        directory_only.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub async fn probe_favorite_path(path: String) -> path_helpers::FavoritePathProbe {
    path_helpers::probe_favorite_path(path).await
}

#[tauri::command]
pub async fn paths_are_directories(paths: Vec<String>) -> Vec<bool> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| {
                std::path::Path::new(&path)
                    .symlink_metadata()
                    .map(|meta| meta.is_dir())
                    .unwrap_or(false)
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

pub fn path_volume_is_case_sensitive(path: String) -> Result<bool, String> {
    super::path_volume::resolve_path_volume_case_sensitive(&path)
}

#[cfg(test)]
mod gallery_worker_tests {
    use super::*;

    #[tokio::test]
    async fn a_source_waits_for_its_previous_worker_without_blocking_other_sources() {
        let scans = GalleryScans::default();
        let guard = scans.worker_for("pictures").lock_owned().await;
        assert!(scans.worker_for("pictures/").try_lock_owned().is_err());
        assert!(scans.worker_for("other").try_lock_owned().is_ok());

        drop(guard);
        assert!(scans.worker_for("pictures").try_lock_owned().is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_source_times_out_without_releasing_the_previous_workers_lock() {
        let worker = Arc::new(AsyncMutex::new(()));
        let _guard = worker.lock().await;
        let token = CancellationToken::new();
        let result = run_gallery_scan(
            Arc::clone(&worker),
            token.clone(),
            "pictures".into(),
            Vec::new(),
        )
        .await;

        assert_eq!(result.err().as_deref(), Some("Gallery source timed out"));
        assert!(token.is_cancelled());
        assert!(worker.try_lock().is_err());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod paths_exist_tests {
    use super::*;

    #[tokio::test]
    async fn a_mixed_list_keeps_its_order() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join(crate::smb_share::TEST_SHARE);
        std::fs::create_dir(&share).unwrap();
        let mut paths = Vec::new();
        let mut expected = Vec::new();
        for index in 0..60 {
            let folder = if index % 3 == 0 { temp.path() } else { &share };
            let path = folder.join(format!("{index}.txt"));
            let exists = index % 5 < 2;
            if exists {
                std::fs::write(&path, b"").unwrap();
            }
            paths.push(path.to_string_lossy().into_owned());
            expected.push(exists);
        }

        assert_eq!(paths_exist(paths.clone()).await, expected);
        let (on_share, _): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .zip(expected)
            .partition(|(path, _)| crate::smb_share::is_smb_share(Path::new(path)));
        assert_eq!(on_share.len(), 40);
        let (paths, expected): (Vec<_>, Vec<_>) = on_share.into_iter().unzip();
        assert_eq!(paths_exist(paths).await, expected);
        assert!(paths_exist(Vec::new()).await.is_empty());
    }
}
