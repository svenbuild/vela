// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Serialize;
#[cfg(any(target_os = "linux", windows))]
use std::{fs, io, path::Path};
use tauri::{AppHandle, Emitter};

const CHANGED: &str = "trash-changed";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    id: String,
    name: String,
    original_path: Option<String>,
    deletion_date: Option<i64>,
    size: Option<u64>,
    item_count: Option<usize>,
    is_dir: bool,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TrashMutationResult {
    Done {
        id: String,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<String>,
    },
    Conflict {
        id: String,
        path: String,
    },
    Error {
        id: String,
        message: String,
    },
}

#[cfg_attr(target_os = "linux", path = "trash_linux/mod.rs")]
#[cfg_attr(windows, path = "trash_windows.rs")]
#[cfg(any(target_os = "linux", windows))]
mod platform;

#[cfg(target_os = "linux")]
pub(crate) use platform::delete as delete_to_trash;
#[cfg(any(target_os = "linux", windows))]
pub(crate) use platform::restore_paths;
#[cfg(windows)]
pub(crate) use platform::{
    DriveEvents, RecycleBinRegistration, TrashWatcher, DRIVE_EVENTS, TRASH_POLL_INTERVAL,
};

#[cfg(any(target_os = "linux", windows))]
impl TrashMutationResult {
    fn done(id: String, warnings: Vec<String>) -> Self {
        Self::Done { id, warnings }
    }
}

#[cfg(any(target_os = "linux", windows))]
fn check_restore_destination(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn restore_batch<T>(
    paths: Vec<String>,
    items: Vec<T>,
    mut restore: impl FnMut(String, T) -> TrashMutationResult,
) -> Result<Vec<TrashMutationResult>, String> {
    for path in &paths {
        check_restore_destination(Path::new(path)).map_err(|error| format!("{path}: {error}"))?;
    }
    Ok(paths
        .into_iter()
        .zip(items)
        .map(|(path, item)| restore(path, item))
        .collect())
}

#[tauri::command]
pub fn start_trash_watcher(app: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    return crate::windows_notifications::start_trash(app).map_err(|error| error.to_string());

    #[cfg(target_os = "linux")]
    {
        static WATCHER_STARTED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
        let mut started = WATCHER_STARTED.lock().unwrap();
        if !*started {
            std::thread::Builder::new()
                .name("trash-watcher".into())
                .spawn(move || platform::watch(app))
                .map_err(|error| error.to_string())?;
            *started = true;
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = app;
        Err("Watching the trash is unsupported on this platform".into())
    }
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn notify_mutation(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    if platform::queue_mutation(app) {
        return;
    }
    #[cfg(windows)]
    if crate::windows_notifications::queue_trash_refresh() {
        return;
    }
    let _ = app.emit(CHANGED, ());
}

async fn run<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn list_trash() -> Result<Vec<TrashEntry>, String> {
    #[cfg(any(target_os = "linux", windows))]
    return run(platform::list_entries).await;
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Listing the trash is unsupported on this platform".into())
}

#[tauri::command]
pub async fn trash_item_count() -> Result<usize, String> {
    #[cfg(any(target_os = "linux", windows))]
    return run(platform::count).await;
    #[cfg(not(any(target_os = "linux", windows)))]
    Err("Counting trash items is unsupported on this platform".into())
}

async fn mutate(
    app: AppHandle,
    ids: Vec<String>,
    restoring: bool,
) -> Result<Vec<TrashMutationResult>, String> {
    #[cfg(any(target_os = "linux", windows))]
    {
        let result = run(move || platform::mutate(ids, restoring)).await;
        notify_mutation(&app);
        result
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app, ids, restoring);
        Err("Changing the trash is unsupported on this platform".into())
    }
}

#[tauri::command]
pub async fn restore_trash_items(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<Vec<TrashMutationResult>, String> {
    mutate(app, ids, true).await
}

#[tauri::command]
pub async fn purge_trash_items(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<Vec<TrashMutationResult>, String> {
    mutate(app, ids, false).await
}

#[tauri::command]
pub async fn empty_trash(app: AppHandle) -> Result<(), String> {
    #[cfg(any(target_os = "linux", windows))]
    {
        let result = run(platform::empty).await;
        notify_mutation(&app);
        result
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = app;
        Err("Emptying the trash is unsupported on this platform".into())
    }
}
