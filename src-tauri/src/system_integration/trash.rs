// SPDX-License-Identifier: GPL-3.0-or-later

use serde::Serialize;
use tauri::{AppHandle, Emitter};

const CHANGED: &str = "trash-changed";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    id: String,
    name: String,
    original_path: String,
    deletion_date: Option<i64>,
    size: Option<u64>,
    item_count: Option<usize>,
    is_dir: bool,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TrashMutationResult {
    Done { id: String },
    Conflict { id: String, path: String },
    Error { id: String, message: String },
}

#[cfg(any(target_os = "linux", windows))]
mod platform {
    use super::*;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use std::{
        collections::HashMap,
        io::ErrorKind,
        sync::{Mutex, PoisonError},
    };
    use trash::{os_limited, TrashItem};

    use crate::utils::format_trash_error;

    pub(super) static MUTATION: Mutex<()> = Mutex::new(());

    pub(super) fn list() -> Result<Vec<TrashItem>, String> {
        os_limited::list().map_err(format_trash_error)
    }

    pub(super) fn id(item: &TrashItem) -> String {
        let original = item.original_path();
        #[cfg(target_os = "linux")]
        let stamp = {
            use std::os::unix::fs::MetadataExt;
            std::fs::symlink_metadata(&item.id)
                .map(|metadata| format!("{}:{}", metadata.ino(), metadata.mtime_nsec()))
                .unwrap_or_default()
        };
        #[cfg(windows)]
        let stamp = "";
        format!(
            "{}.{}.{}.{stamp}",
            URL_SAFE_NO_PAD.encode(item.id.as_encoded_bytes()),
            URL_SAFE_NO_PAD.encode(original.as_os_str().as_encoded_bytes()),
            item.time_deleted,
        )
    }

    pub(super) fn list_entries() -> Result<Vec<TrashEntry>, String> {
        let mut entries = Vec::new();
        for item in list()? {
            let metadata = match os_limited::metadata(&item) {
                Ok(metadata) => metadata,
                Err(error) => {
                    log::warn!("Could not read trash item metadata: {error}");
                    continue;
                }
            };
            let item_count = metadata.size.entries();
            entries.push(TrashEntry {
                id: id(&item),
                name: item.name.to_string_lossy().into_owned(),
                original_path: item.original_path().to_string_lossy().into_owned(),
                deletion_date: (item.time_deleted != -1).then_some(item.time_deleted),
                size: metadata.size.size(),
                item_count,
                is_dir: item_count.is_some(),
            });
        }
        entries.sort_unstable_by(|a, b| {
            b.deletion_date
                .cmp(&a.deletion_date)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(entries)
    }

    fn restore(item: TrashItem) -> Result<Option<String>, String> {
        let original = item.original_path();
        match std::fs::symlink_metadata(&original) {
            Ok(_) => return Ok(Some(original.to_string_lossy().into_owned())),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", original.display())),
        }
        match os_limited::restore_all([item]) {
            Ok(()) => Ok(None),
            Err(trash::Error::RestoreCollision { path, .. }) => {
                Ok(Some(path.to_string_lossy().into_owned()))
            }
            Err(error) => Err(format_trash_error(error)),
        }
    }

    pub(super) fn mutate(
        ids: Vec<String>,
        restoring: bool,
    ) -> Result<Vec<TrashMutationResult>, String> {
        let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
        let mut by_id: HashMap<_, _> = list()?.into_iter().map(|item| (id(&item), item)).collect();
        Ok(ids
            .into_iter()
            .map(|id| {
                let result = match by_id.remove(&id) {
                    Some(item) if restoring => restore(item),
                    Some(item) => os_limited::purge_all([item])
                        .map(|()| None)
                        .map_err(format_trash_error),
                    None => Err("This item is no longer in the trash".into()),
                };
                match result {
                    Ok(Some(path)) => TrashMutationResult::Conflict { id, path },
                    Ok(None) => TrashMutationResult::Done { id },
                    Err(message) => TrashMutationResult::Error { id, message },
                }
            })
            .collect())
    }

    pub(super) fn empty() -> Result<(), String> {
        let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
        os_limited::purge_all(list()?).map_err(format_trash_error)
    }

    #[cfg(target_os = "linux")]
    pub(super) fn watch(app: AppHandle) {
        use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
        use std::{
            collections::HashSet,
            sync::mpsc,
            time::{Duration, Instant},
        };

        // Rediscover directories created after startup and trash directories on newly mounted volumes.
        const REFRESH: Duration = Duration::from_secs(2);
        let (sender, receiver) = mpsc::channel();
        let mut watcher = match RecommendedWatcher::new(sender, notify::Config::default()) {
            Ok(watcher) => watcher,
            Err(error) => {
                log::warn!("Could not watch the trash: {error}");
                return;
            }
        };
        let mut watched = HashSet::new();
        let mut next_refresh = Instant::now();
        loop {
            let mut changed = false;
            if Instant::now() >= next_refresh {
                let folders = os_limited::trash_folders().unwrap_or_default();
                let paths: HashSet<_> = folders
                    .into_iter()
                    .flat_map(|root| [root.join("files"), root.join("info")])
                    .filter(|path| path.is_dir())
                    .collect();
                changed = paths != watched;
                for path in watched.difference(&paths) {
                    let _ = watcher.unwatch(path);
                }
                watched.retain(|path| paths.contains(path));
                for path in paths {
                    if !watched.contains(&path)
                        && watcher.watch(&path, RecursiveMode::NonRecursive).is_ok()
                    {
                        watched.insert(path);
                    }
                }
                next_refresh = Instant::now() + REFRESH;
            }
            if changed {
                let _ = app.emit(CHANGED, ());
            }
            match receiver.recv_timeout(next_refresh.saturating_duration_since(Instant::now())) {
                Ok(Ok(Event {
                    kind: EventKind::Access(_),
                    ..
                }))
                | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(_) => {
                    let _ = app.emit(CHANGED, ());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn watch(app: AppHandle) {
        use std::{collections::HashSet, time::Duration};

        let mut previous = None;
        loop {
            if let Ok(items) = list() {
                let current: HashSet<_> = items.iter().map(id).collect();
                if previous
                    .as_ref()
                    .is_some_and(|previous| *previous != current)
                {
                    let _ = app.emit(CHANGED, ());
                }
                previous = Some(current);
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

pub(super) fn watch(app: AppHandle) {
    #[cfg(any(target_os = "linux", windows))]
    std::thread::spawn(move || platform::watch(app));
    #[cfg(not(any(target_os = "linux", windows)))]
    let _ = app;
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
    return run(|| platform::list().map(|items| items.len())).await;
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
        let _ = app.emit(CHANGED, ());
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
        let _ = app.emit(CHANGED, ());
        result
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = app;
        Err("Emptying the trash is unsupported on this platform".into())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf, process::Command};

    #[test]
    fn trash_info_and_conflict_are_handled_end_to_end() {
        const TEST_DATA: &str = "VELA_TRASH_TEST_DATA";
        let Some(data_dir) = std::env::var_os(TEST_DATA) else {
            let temp = tempfile::tempdir().unwrap();
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "system_integration::trash::tests::trash_info_and_conflict_are_handled_end_to_end"])
                .env(TEST_DATA, temp.path())
                .env("XDG_DATA_HOME", temp.path())
                .env("TZ", "UTC")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            return;
        };

        let data_dir = PathBuf::from(data_dir);
        let trash_dir = data_dir.join("Trash");
        fs::create_dir_all(trash_dir.join("info")).unwrap();
        fs::create_dir_all(trash_dir.join("files")).unwrap();
        let info_path = trash_dir.join("info/a.trashinfo");
        fs::write(
            &info_path,
            "[Trash Info]\nPath=a%20b=1\nDeletionDate=2024-01-01T00:00:00\nPath=ignored\n",
        )
        .unwrap();
        fs::write(trash_dir.join("files/a"), b"old").unwrap();
        fs::write(trash_dir.join("info/invalid.trashinfo"), "Path=invalid\n").unwrap();

        let entry = platform::list_entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.name == "a b=1")
            .unwrap();
        assert_eq!(
            entry.original_path,
            data_dir.join("a b=1").to_str().unwrap()
        );
        assert_eq!(entry.deletion_date, Some(1_704_067_200));
        assert_eq!(entry.size, Some(3));
        assert!(!entry.is_dir);
        assert!(!platform::list_entries()
            .unwrap()
            .iter()
            .any(|entry| entry.name == "invalid"));

        fs::write(&entry.original_path, b"new").unwrap();
        assert!(matches!(
            platform::mutate(vec![entry.id.clone()], true).unwrap().as_slice(),
            [TrashMutationResult::Conflict { path, .. }] if path == &entry.original_path
        ));
        assert_eq!(fs::read(&entry.original_path).unwrap(), b"new");
        fs::remove_file(&entry.original_path).unwrap();
        assert!(matches!(
            platform::mutate(vec![entry.id], true).unwrap().as_slice(),
            [TrashMutationResult::Done { .. }]
        ));
        assert_eq!(fs::read(&entry.original_path).unwrap(), b"old");
        assert!(!info_path.exists());
    }
}
