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

/// The trash entries that may belong to `paths`: id and original path. Only entries with one of
/// the file names are read in full, so a big trash does not slow every delete.
#[cfg(any(target_os = "linux", windows))]
fn named_trash_entries(paths: &[String]) -> Result<Vec<(String, std::path::PathBuf)>, String> {
    let names: Vec<_> = paths
        .iter()
        .filter_map(|path| Path::new(path).file_name())
        .collect();
    platform::entries_named(&names)
}

/// The original path the trash records for `path`: the trash resolves links in the parent
/// folder, but not in the item itself.
#[cfg(any(target_os = "linux", windows))]
fn recorded_original_path(path: &Path) -> std::path::PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => dunce::canonicalize(parent)
            .map_or_else(|_| path.to_path_buf(), |parent| parent.join(name)),
        _ => path.to_path_buf(),
    }
}

/// The ids in the trash for these paths, read right before they are deleted. `None` when the
/// trash could not be read, so no id after the delete can be told apart as new.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn trash_ids_before(paths: &[String]) -> Option<std::collections::HashSet<String>> {
    let entries = named_trash_entries(paths).ok()?;
    Some(entries.into_iter().map(|(id, _)| id).collect())
}

/// The trash entry each deleted path made: the one id that was not there before. When that is
/// not clear, `None`, so an undo never restores an older item of the same name.
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn new_trash_ids(
    paths: &[String],
    before: Option<&std::collections::HashSet<String>>,
) -> Vec<Option<String>> {
    match (before, named_trash_entries(paths)) {
        (Some(before), Ok(entries)) => {
            let originals: Vec<_> = paths
                .iter()
                .map(|path| recorded_original_path(Path::new(path)))
                .collect();
            pick_new_ids(entries, before, &originals)
        }
        _ => vec![None; paths.len()],
    }
}

#[cfg(any(target_os = "linux", windows))]
fn pick_new_ids(
    entries: Vec<(String, std::path::PathBuf)>,
    before: &std::collections::HashSet<String>,
    originals: &[std::path::PathBuf],
) -> Vec<Option<String>> {
    use crate::delete_job::original_path_key;

    let mut new_ids: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for (id, original) in entries {
        if !before.contains(&id) {
            new_ids
                .entry(original_path_key(&original))
                .or_default()
                .push(id);
        }
    }
    originals
        .iter()
        .map(
            |original| match new_ids.remove(&original_path_key(original)) {
                Some(mut ids) if ids.len() == 1 => ids.pop(),
                _ => None,
            },
        )
        .collect()
}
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

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;

    fn entry(id: &str, original: &str) -> (String, std::path::PathBuf) {
        (id.into(), original.into())
    }

    #[test]
    fn picks_only_an_entry_that_the_delete_made() {
        let before = ["old".to_string()].into_iter().collect();
        let ids = pick_new_ids(
            vec![
                entry("old", "/d/a.txt"),
                entry("new", "/d/a.txt"),
                entry("other", "/d/b.txt"),
                entry("twin one", "/d/c.txt"),
                entry("twin two", "/d/c.txt"),
            ],
            &before,
            &[
                "/d/a.txt".into(),
                "/d/c.txt".into(),
                "/d/missing.txt".into(),
            ],
        );

        assert_eq!(ids, vec![Some("new".to_string()), None, None]);
    }

    #[cfg(unix)]
    #[test]
    fn matches_the_path_the_trash_records_below_a_linked_folder() {
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("real");
        fs::create_dir(&real).unwrap();
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let recorded = recorded_original_path(&link.join("a.txt"));

        assert_eq!(recorded, real.canonicalize().unwrap().join("a.txt"));
        assert_eq!(
            recorded_original_path(&link),
            temp.path().canonicalize().unwrap().join("link")
        );
    }
}
