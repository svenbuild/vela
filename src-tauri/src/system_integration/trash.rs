// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Serialize;
#[cfg(any(target_os = "linux", windows))]
use std::{collections::BTreeMap, fs, io, path::Path, sync::Mutex};
use tauri::{AppHandle, Emitter};
#[cfg(any(target_os = "linux", windows))]
use tauri::{Manager, Window};

const CHANGED: &str = "trash-changed";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    id: String,
    name: String,
    original_path: Option<String>,
    deletion_date: Option<i64>,
    size: Option<u64>,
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
    if names.is_empty() {
        return Ok(Vec::new());
    }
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

#[cfg(target_os = "linux")]
use platform::Watch;

#[cfg(windows)]
struct Watch;

#[cfg(windows)]
impl Watch {
    fn start(app: AppHandle) -> io::Result<Self> {
        crate::windows_notifications::start_trash(app)?;
        Ok(Self)
    }
}

#[cfg(windows)]
impl Drop for Watch {
    fn drop(&mut self) {
        crate::windows_notifications::stop_trash();
    }
}

#[cfg(any(target_os = "linux", windows))]
struct Subscriptions<W> {
    windows: BTreeMap<u64, String>,
    documents: BTreeMap<String, u64>,
    next_generation: u64,
    next_id: u64,
    watch: Option<W>,
}

#[cfg(any(target_os = "linux", windows))]
impl<W> Subscriptions<W> {
    const fn new() -> Self {
        Self {
            windows: BTreeMap::new(),
            documents: BTreeMap::new(),
            next_generation: 0,
            next_id: 0,
            watch: None,
        }
    }

    fn subscribe(
        &mut self,
        window: &str,
        generation: u64,
        start: impl FnOnce() -> io::Result<W>,
    ) -> io::Result<u64> {
        if self.documents.get(window) != Some(&generation) {
            return Err(io::Error::other("Trash window was reloaded or closed"));
        }
        if self.watch.is_none() {
            self.watch = Some(start()?);
        }
        self.next_id += 1;
        self.windows.insert(self.next_id, window.to_owned());
        Ok(self.next_id)
    }

    fn unsubscribe(&mut self, id: u64) {
        self.windows.remove(&id);
        self.stop_if_unused();
    }

    fn start_document(&mut self, window: &str) {
        self.next_generation += 1;
        self.documents
            .insert(window.to_owned(), self.next_generation);
        self.forget_window(window);
    }

    fn forget_window(&mut self, window: &str) {
        self.windows.retain(|_, label| label != window);
        self.stop_if_unused();
    }

    fn stop_if_unused(&mut self) {
        if self.windows.is_empty() {
            self.watch = None;
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
static WATCH: Mutex<Subscriptions<Watch>> = Mutex::new(Subscriptions::new());

#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
pub fn trash_document_generation(window: Window) -> Result<u64, String> {
    WATCH
        .lock()
        .unwrap()
        .documents
        .get(window.label())
        .copied()
        .ok_or_else(|| "Trash window is unavailable".into())
}

#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
pub async fn start_trash_watcher(
    app: AppHandle,
    window: Window,
    generation: u64,
) -> Result<u64, String> {
    run(move || {
        let mut state = WATCH.lock().unwrap();
        if app.get_webview_window(window.label()).is_none() {
            return Err("Trash window closed".into());
        }
        state
            .subscribe(window.label(), generation, || Watch::start(app))
            .map_err(|error| error.to_string())
    })
    .await
}

#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
pub async fn stop_trash_watcher(subscription_id: u64) -> Result<(), String> {
    run(move || {
        WATCH.lock().unwrap().unsubscribe(subscription_id);
        Ok(())
    })
    .await
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn start_trash_document(window: &str) {
    WATCH.lock().unwrap().start_document(window);
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn forget_closed_trash_window(app: &AppHandle, window: &str) {
    let mut state = WATCH.lock().unwrap();
    if app.get_webview_window(window).is_none() {
        state.documents.remove(window);
        state.forget_window(window);
    }
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn notify_mutation(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    if WATCH
        .lock()
        .unwrap()
        .watch
        .as_ref()
        .is_some_and(Watch::notify)
    {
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

/// Purges without a window, for `linux_bench`.
#[cfg(all(test, target_os = "linux"))]
pub(crate) fn purge_trash_ids(ids: Vec<String>) -> Result<Vec<TrashMutationResult>, String> {
    platform::mutate(ids, false)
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

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;

    #[test]
    fn stops_after_the_last_subscription_and_restarts_on_reopen() {
        let mut state = Subscriptions::new();
        state.start_document("main");
        state.start_document("aux");
        let main = state.documents["main"];
        let aux = state.documents["aux"];
        let first = state.subscribe("main", main, || Ok(1)).unwrap();
        let second = state
            .subscribe("aux", aux, || panic!("watch already started"))
            .unwrap();
        state.unsubscribe(first);
        assert_eq!(state.watch, Some(1));
        state.forget_window("aux");
        assert_eq!(state.watch, None);

        let reopened = state.subscribe("aux", aux, || Ok(2)).unwrap();
        state.unsubscribe(second);
        assert_eq!(state.watch, Some(2));
        state.unsubscribe(reopened);
        assert_eq!(state.watch, None);
    }

    #[test]
    fn reload_rejects_a_start_from_the_previous_document() {
        let mut state = Subscriptions::new();
        state.start_document("main");
        let old = state.documents["main"];
        state.subscribe("main", old, || Ok(1)).unwrap();

        state.start_document("main");
        assert!(state.watch.is_none());
        assert!(state
            .subscribe("main", old, || panic!("stale document"))
            .is_err());
        let current = state.documents["main"];
        state.subscribe("main", current, || Ok(2)).unwrap();
        assert_eq!(state.watch, Some(2));
        assert_eq!(state.windows.len(), 1);
    }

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
