// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(any(target_os = "linux", windows))]
use crate::system_integration::restore_paths;
use crate::system_integration::TrashMutationResult;
use crate::utils::{
    delete_path_to_trash, minimize_delete_paths, normalize_path, path_entry_exists,
    remove_dir_or_file,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteJobProgressPayload {
    pub job_id: String,
    pub percent: u32,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processed_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_count: Option<u64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteJobFinishedPayload {
    pub job_id: String,
    pub success: bool,
    pub cancelled: bool,
    pub use_trash: bool,
    pub error: Option<String>,
    pub deleted_paths: Vec<String>,
    /// The trash entry of each deleted path, when it could be found, so undo restores exactly it.
    pub trash_ids: Vec<Option<String>>,
}

struct DeleteJobOutcome {
    deleted_paths: Vec<String>,
    cancelled: bool,
    failed_count: u32,
    last_error: Option<String>,
}

static DELETE_JOBS: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn run_delete_blocking(
    paths: Vec<String>,
    use_trash: bool,
    cancel: Arc<AtomicBool>,
    progress_tx: UnboundedSender<(u32, String, Option<u64>, Option<u64>)>,
) -> DeleteJobOutcome {
    let total = paths.len().max(1) as u32;
    let total_paths = paths.len() as u64;
    let mut deleted_paths = Vec::new();
    let mut failed_count: u32 = 0;
    let mut last_error: Option<String> = None;

    for (index, path_str) in paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            let _ = progress_tx.send((100, String::new(), None, None));
            return DeleteJobOutcome {
                deleted_paths,
                cancelled: true,
                failed_count,
                last_error: None,
            };
        }

        let normalized = normalize_path(path_str);
        let path = Path::new(&normalized);
        let detail = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| normalized.clone());

        let pct_before = ((index as u32) * 100 / total).min(99);
        let _ = progress_tx.send((
            pct_before,
            detail.clone(),
            Some(index as u64),
            Some(total_paths),
        ));

        if !path_entry_exists(path) {
            failed_count += 1;
            last_error = Some(format!("Path does not exist: {}", normalized));
            let pct_after = (((index + 1) as u32) * 100 / total).min(100);
            let _ = progress_tx.send((
                pct_after,
                detail,
                Some((index + 1) as u64),
                Some(total_paths),
            ));
            continue;
        }

        let result = if use_trash {
            delete_path_to_trash(path, &normalized)
        } else {
            remove_dir_or_file(path)
        };

        match result {
            Ok(()) => {
                deleted_paths.push(normalized);
            }
            Err(error) => {
                failed_count += 1;
                last_error = Some(error);
            }
        }

        let pct_after = (((index + 1) as u32) * 100 / total).min(100);
        let _ = progress_tx.send((
            pct_after,
            detail,
            Some((index + 1) as u64),
            Some(total_paths),
        ));
    }

    DeleteJobOutcome {
        deleted_paths,
        cancelled: false,
        failed_count,
        last_error,
    }
}

/// Passes on at most one progress update per `PROGRESS_INTERVAL`: the newest one. The last
/// update is always passed on, also when it arrives just before the channel closes. One message per
/// file would block the window for a long time in a job with thousands of small files.
pub(crate) async fn throttle_progress<T>(
    progress_rx: &mut UnboundedReceiver<T>,
    mut emit: impl FnMut(T),
) {
    let mut pending: Option<T> = None;
    let mut next_emit = Instant::now();
    loop {
        let received = match pending {
            Some(_) => match tokio::time::timeout_at(next_emit, progress_rx.recv()).await {
                Ok(received) => received,
                Err(_) => {
                    emit(pending.take().expect("pending progress"));
                    next_emit = Instant::now() + PROGRESS_INTERVAL;
                    continue;
                }
            },
            None => progress_rx.recv().await,
        };
        let Some(progress) = received else {
            if let Some(progress) = pending.take() {
                emit(progress);
            }
            return;
        };
        if Instant::now() >= next_emit {
            pending = None;
            emit(progress);
            next_emit = Instant::now() + PROGRESS_INTERVAL;
        } else {
            pending = Some(progress);
        }
    }
}

#[tauri::command]
pub async fn recycle_bin_unavailable_paths(paths: Vec<String>) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || crate::utils::recycle_bin_unavailable_paths(paths))
        .await
        .map_err(|error| format!("Recycle Bin check failed: {error}"))
}

/// The trash ids of these paths before the delete, `None` when the trash could not be read;
/// see `trash_ids_of`.
fn trash_ids_before(use_trash: bool, paths: &[String]) -> Option<HashSet<String>> {
    #[cfg(any(target_os = "linux", windows))]
    if use_trash {
        return crate::system_integration::trash_ids_before(paths);
    }
    let _ = paths;
    None
}

fn trash_ids_of(
    use_trash: bool,
    deleted_paths: &[String],
    before: Option<&HashSet<String>>,
) -> Vec<Option<String>> {
    #[cfg(any(target_os = "linux", windows))]
    if use_trash {
        return crate::system_integration::new_trash_ids(deleted_paths, before);
    }
    let _ = before;
    vec![None; if use_trash { deleted_paths.len() } else { 0 }]
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn original_path_key(path: &Path) -> String {
    let normalized = normalize_path(&path.to_string_lossy());

    if cfg!(windows) {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn select_trashed_items<T>(
    trashed_items: Vec<T>,
    paths: &[String],
    describe: impl Fn(&T) -> Option<(std::path::PathBuf, i64)>,
) -> Result<Vec<T>, String> {
    let wanted_keys: std::collections::HashSet<String> = paths
        .iter()
        .map(|path| original_path_key(Path::new(path)))
        .collect();
    let mut newest_items: HashMap<String, (T, i64)> = HashMap::new();

    for item in trashed_items {
        let Some((original, order)) = describe(&item) else {
            continue;
        };
        let key = original_path_key(&original);

        if !wanted_keys.contains(&key) {
            continue;
        }

        let is_newest = newest_items
            .get(&key)
            .is_none_or(|(_, current)| order > *current);

        if is_newest {
            newest_items.insert(key, (item, order));
        }
    }

    paths
        .iter()
        .map(|path| {
            newest_items
                .remove(&original_path_key(Path::new(path)))
                .map(|(item, _)| item)
                .ok_or_else(|| format!("Not found in the trash: {}", path))
        })
        .collect()
}

#[tauri::command]
pub async fn restore_trashed_items(
    app: AppHandle,
    paths: Vec<String>,
) -> Result<Vec<TrashMutationResult>, String> {
    #[cfg(any(target_os = "linux", windows))]
    {
        let result = tokio::task::spawn_blocking(move || restore_paths(paths))
            .await
            .map_err(|error| format!("Restore task failed: {error}"))?;
        if result.is_ok() {
            crate::system_integration::notify_mutation(&app);
        }
        result
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (app, paths);
        Err("Restoring from the trash is unsupported on this platform".into())
    }
}

#[tauri::command]
pub async fn start_delete_job(
    app: AppHandle,
    paths: Vec<String>,
    use_trash: bool,
    job_id: String,
) -> Result<(), String> {
    // Registered before the first await, so a cancel while the paths are prepared is kept.
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut guard = DELETE_JOBS
            .lock()
            .map_err(|_| "Delete job registry lock failed".to_string())?;
        guard.insert(job_id.clone(), cancel.clone());
    }
    let unregister = || {
        if let Ok(mut guard) = DELETE_JOBS.lock() {
            guard.remove(&job_id);
        }
    };

    let paths = match tokio::task::spawn_blocking(move || minimize_delete_paths(paths)).await {
        Ok(paths) if !paths.is_empty() => paths,
        Ok(_) => {
            unregister();
            return Err("No paths to delete".to_string());
        }
        Err(error) => {
            unregister();
            return Err(format!("Delete task failed: {error}"));
        }
    };

    let job_paths = match crate::drive_removal::JobPaths::register(paths.iter().map(String::as_str))
    {
        Ok(job_paths) => job_paths,
        Err(error) => {
            unregister();
            return Err(error);
        }
    };

    let (progress_tx, mut progress_rx) =
        tokio::sync::mpsc::unbounded_channel::<(u32, String, Option<u64>, Option<u64>)>();

    let app_progress = app.clone();
    let job_id_progress = job_id.clone();
    let emit_progress = tokio::spawn(async move {
        throttle_progress(
            &mut progress_rx,
            |(percent, detail, processed_count, total_count)| {
                let payload = DeleteJobProgressPayload {
                    job_id: job_id_progress.clone(),
                    percent,
                    detail,
                    processed_count,
                    total_count,
                };
                let _ = app_progress.emit("delete-job-progress", &payload);
            },
        )
        .await;
    });

    let app_done = app.clone();
    let job_id_done = job_id.clone();
    let use_trash_done = use_trash;
    tokio::spawn(async move {
        let work_result = tokio::task::spawn_blocking(move || {
            let before = trash_ids_before(use_trash, &paths);
            let outcome = run_delete_blocking(paths, use_trash, cancel, progress_tx);
            let trash_ids = trash_ids_of(use_trash, &outcome.deleted_paths, before.as_ref());
            (outcome, trash_ids)
        })
        .await;

        let _ = emit_progress.await;

        let finished = match work_result {
            Ok((outcome, trash_ids)) => {
                let error = match (outcome.cancelled, outcome.failed_count, outcome.last_error) {
                    (true, _, _) | (false, 0, _) => None,
                    (false, count, Some(last)) if count > 1 => {
                        Some(format!("{} paths failed. Last error: {}", count, last))
                    }
                    (false, _, Some(last)) => Some(last),
                    (false, count, None) => Some(format!("{} paths failed", count)),
                };
                DeleteJobFinishedPayload {
                    job_id: job_id_done.clone(),
                    success: !outcome.cancelled && outcome.failed_count == 0,
                    cancelled: outcome.cancelled,
                    use_trash: use_trash_done,
                    error,
                    deleted_paths: outcome.deleted_paths,
                    trash_ids,
                }
            }
            Err(join_error) => DeleteJobFinishedPayload {
                job_id: job_id_done.clone(),
                success: false,
                cancelled: false,
                use_trash: use_trash_done,
                error: Some(format!("Delete task failed: {}", join_error)),
                deleted_paths: Vec::new(),
                trash_ids: Vec::new(),
            },
        };

        let _ = app_done.emit("delete-job-finished", &finished);

        if let Ok(mut guard) = DELETE_JOBS.lock() {
            guard.remove(&job_id_done);
        }
        drop(job_paths);
    });

    Ok(())
}

pub(crate) fn has_running_jobs() -> bool {
    DELETE_JOBS.lock().is_ok_and(|jobs| !jobs.is_empty())
}

#[tauri::command]
pub fn cancel_delete_job(job_id: String) -> bool {
    let Ok(guard) = DELETE_JOBS.lock() else {
        return false;
    };
    if let Some(flag) = guard.get(&job_id) {
        flag.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::run_delete_blocking;
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use tokio::sync::mpsc::unbounded_channel;

    #[test]
    fn restore_selects_the_newest_trashed_item_for_each_path() {
        use std::path::PathBuf;

        let temp = tempfile::tempdir().unwrap();
        let original_parent = temp.path().to_path_buf();
        let trashed_item = |id: &str, name: &str, time_deleted: i64| {
            let info_path: PathBuf = temp.path().join(id);
            fs::write(&info_path, b"info").unwrap();
            fs::File::options()
                .write(true)
                .open(&info_path)
                .unwrap()
                .set_modified(
                    std::time::UNIX_EPOCH + std::time::Duration::from_secs(time_deleted as u64),
                )
                .unwrap();
            trash::TrashItem {
                id: info_path.into_os_string(),
                name: name.into(),
                original_parent: original_parent.clone(),
                time_deleted,
            }
        };
        let items = vec![
            trashed_item("old", "a.txt", 100),
            trashed_item("new", "a.txt", 200),
            trashed_item("other", "b.txt", 300),
        ];
        let wanted = original_parent
            .join("a.txt")
            .to_string_lossy()
            .replace('\\', "/");

        let selected = super::select_trashed_items(items, &[wanted], |item| {
            Some((item.original_path(), item.time_deleted))
        })
        .unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].time_deleted, 200);

        let missing = original_parent.join("c.txt").to_string_lossy().to_string();
        assert!(
            super::select_trashed_items::<trash::TrashItem>(Vec::new(), &[missing], |_| None)
                .is_err()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn progress_is_throttled_and_the_last_update_is_always_sent() {
        use std::sync::Mutex;

        let emitted = Arc::new(Mutex::new(Vec::new()));
        let (progress_tx, mut progress_rx) = unbounded_channel();
        let sink = emitted.clone();
        let throttle = tokio::spawn(async move {
            super::throttle_progress(&mut progress_rx, |value: u32| {
                sink.lock().unwrap().push(value)
            })
            .await;
        });

        for value in 1..=3 {
            progress_tx.send(value).unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert_eq!(*emitted.lock().unwrap(), vec![1, 3]);

        progress_tx.send(4).unwrap();
        progress_tx.send(5).unwrap();
        drop(progress_tx);
        throttle.await.unwrap();
        assert_eq!(*emitted.lock().unwrap(), vec![1, 3, 5]);
    }

    #[test]
    fn permanent_delete_removes_a_local_file() {
        let temp = tempfile::tempdir().unwrap();
        let file_path = temp.path().join("notes.txt");
        fs::write(&file_path, b"data").unwrap();
        let (progress_tx, _progress_rx) = unbounded_channel();

        let outcome = run_delete_blocking(
            vec![file_path.to_string_lossy().to_string()],
            false,
            Arc::new(AtomicBool::new(false)),
            progress_tx,
        );

        assert!(!outcome.cancelled);
        assert_eq!(outcome.failed_count, 0);
        assert!(outcome.last_error.is_none());
        assert!(!file_path.exists());
    }

    #[test]
    fn trash_of_a_missing_unc_path_leaves_nothing_deleted() {
        let (progress_tx, _progress_rx) = unbounded_channel();
        let unc_path = r"\\server\share\file.txt".to_string();

        let outcome = run_delete_blocking(
            vec![unc_path],
            true,
            Arc::new(AtomicBool::new(false)),
            progress_tx,
        );

        assert!(!outcome.cancelled);
        assert!(outcome.deleted_paths.is_empty());
        assert_eq!(outcome.failed_count, 1);
        assert!(outcome
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("does not exist"));
    }
}
