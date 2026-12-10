// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::file_drop::path_volume;
use crate::file_operations::{
    copy_items_impl, move_items_impl, FileOperationResult, JobProgress, MovedPathPair,
    PathResolution, ProgressScope,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// One progress event per job and interval at most, never one per file.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyMoveJobRequest {
    pub kind: String,
    pub source_paths: Vec<String>,
    pub destination_path: String,
    pub conflict_resolution: Option<String>,
    pub per_path_resolutions: Option<Vec<PathResolution>>,
    pub job_id: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyMoveJobProgressPayload {
    pub job_id: String,
    pub preparing: bool,
    pub paused: bool,
    pub items_done: u64,
    pub items_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_name: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyMoveJobFinishedPayload {
    pub job_id: String,
    pub cancelled: bool,
    pub success: bool,
    pub error: Option<String>,
    pub copied_count: Option<u32>,
    pub failed_count: Option<u32>,
    pub skipped_count: Option<u32>,
    pub moved_paths: Vec<MovedPathPair>,
    /// Files copied, or items renamed by a move inside one volume; skipped items are not counted.
    pub items_done: u64,
    /// Bytes copied; a move inside one volume is a rename and adds nothing.
    pub bytes_done: u64,
    /// Active copy time: without the scan before and without pauses.
    pub duration_ms: u64,
    pub biggest_file_bytes: u64,
    pub biggest_file_name: String,
}

struct RunningJob {
    cancel: Arc<AtomicBool>,
    progress: Arc<JobProgress>,
}

static COPY_MOVE_JOBS: LazyLock<Mutex<HashMap<String, RunningJob>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn progress_snapshot(job_id: &str, progress: &JobProgress) -> CopyMoveJobProgressPayload {
    let items_total = progress.items_total.load(Ordering::Relaxed);
    CopyMoveJobProgressPayload {
        job_id: job_id.to_string(),
        preparing: progress.scanning.load(Ordering::Relaxed),
        paused: progress.paused.load(Ordering::Relaxed),
        // A same-volume move counts as one item, but merging it into a folder moves its
        // children one by one.
        items_done: progress.items_done.load(Ordering::Relaxed).min(items_total),
        items_total,
        bytes_done: progress.bytes_done.load(Ordering::Relaxed),
        bytes_total: progress.bytes_total.load(Ordering::Relaxed),
        current_name: progress
            .current_name
            .lock()
            .map(|name| name.clone())
            .unwrap_or_default(),
    }
}

/// Counts the files and bytes a job will transfer. A move inside one volume is
/// a rename, so it counts as one item without walking the folder.
fn scan_sources(
    kind: &str,
    source_paths: &[String],
    destination_path: &str,
    cancel: &AtomicBool,
    progress: &JobProgress,
) {
    let destination_volume = path_volume(Path::new(destination_path), true);

    for source_path in source_paths {
        let source = Path::new(source_path);
        let is_rename = kind == "move"
            && destination_volume.is_some()
            && path_volume(source, false) == destination_volume;

        if is_rename {
            progress.items_total.fetch_add(1, Ordering::Relaxed);
        } else {
            scan_tree(source, cancel, progress);
        }
    }
}

fn scan_tree(root: &Path, cancel: &AtomicBool, progress: &JobProgress) {
    let mut pending: Vec<PathBuf> = vec![root.to_path_buf()];

    while let Some(path) = pending.pop() {
        while progress.paused.load(Ordering::Relaxed) && !cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if cancel.load(Ordering::Relaxed) {
            return;
        }

        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };

        if metadata.is_dir() {
            if let Ok(entries) = fs::read_dir(&path) {
                pending.extend(entries.flatten().map(|entry| entry.path()));
            }
            continue;
        }

        progress.items_total.fetch_add(1, Ordering::Relaxed);
        if metadata.is_file() {
            progress
                .bytes_total
                .fetch_add(metadata.len(), Ordering::Relaxed);
        }
    }
}

fn finished_payload(
    job_id: String,
    (result, cancelled): (FileOperationResult, bool),
    progress: &JobProgress,
    duration: Duration,
) -> CopyMoveJobFinishedPayload {
    let (biggest_file_bytes, biggest_file_name) = progress
        .biggest_file
        .lock()
        .map(|biggest| biggest.clone())
        .unwrap_or_default();
    CopyMoveJobFinishedPayload {
        job_id,
        cancelled,
        success: result.success,
        error: result.error,
        copied_count: result.copied_count,
        failed_count: result.failed_count,
        skipped_count: result.skipped_count,
        moved_paths: result.moved_paths,
        items_done: progress.items_done.load(Ordering::Relaxed),
        bytes_done: progress.bytes_done.load(Ordering::Relaxed),
        duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
        biggest_file_bytes,
        biggest_file_name,
    }
}

/// Time since `started` without the time the job was paused.
fn active_duration(started: Instant, progress: &JobProgress) -> Duration {
    let paused = Duration::from_millis(progress.paused_ms.load(Ordering::Relaxed));
    started.elapsed().saturating_sub(paused)
}

fn failed_result(error: String) -> FileOperationResult {
    FileOperationResult {
        success: false,
        error: Some(error),
        copied_count: None,
        failed_count: None,
        skipped_count: None,
        moved_paths: Vec::new(),
    }
}

#[tauri::command]
pub async fn start_copy_move_job(
    app: AppHandle,
    request: CopyMoveJobRequest,
) -> Result<(), String> {
    if request.source_paths.is_empty() {
        return Err("No source paths".to_string());
    }

    let job_paths = crate::drive_removal::JobPaths::register(
        request
            .source_paths
            .iter()
            .chain([&request.destination_path])
            .map(String::as_str),
    )?;
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = Arc::new(JobProgress::default());
    {
        let mut guard = COPY_MOVE_JOBS
            .lock()
            .map_err(|_| "Copy/move job registry lock failed".to_string())?;
        guard.insert(
            request.job_id.clone(),
            RunningJob {
                cancel: cancel.clone(),
                progress: progress.clone(),
            },
        );
    }

    let app_progress = app.clone();
    let job_id_progress = request.job_id.clone();
    let ticker_progress = progress.clone();
    let ticker = tokio::spawn(async move {
        let mut last_payload: Option<CopyMoveJobProgressPayload> = None;
        loop {
            tokio::time::sleep(PROGRESS_INTERVAL).await;
            let payload = progress_snapshot(&job_id_progress, &ticker_progress);
            if last_payload.as_ref() != Some(&payload) {
                let _ = app_progress.emit("copy-move-job-progress", &payload);
                last_payload = Some(payload);
            }
        }
    });

    let job_id_done = request.job_id.clone();
    let CopyMoveJobRequest {
        kind,
        source_paths,
        destination_path,
        conflict_resolution,
        per_path_resolutions,
        ..
    } = request;

    let finished_progress = progress.clone();
    tokio::spawn(async move {
        let work_result = tokio::task::spawn_blocking(move || {
            let _progress_scope = ProgressScope::enter(progress.clone());
            progress.scanning.store(true, Ordering::Relaxed);
            scan_sources(&kind, &source_paths, &destination_path, &cancel, &progress);
            progress.scanning.store(false, Ordering::Relaxed);
            let copy_started = Instant::now();

            let work_result = match kind.as_str() {
                "copy" => copy_items_impl(
                    source_paths,
                    destination_path,
                    conflict_resolution,
                    per_path_resolutions,
                    Some(&cancel),
                ),
                "move" => move_items_impl(
                    source_paths,
                    destination_path,
                    conflict_resolution,
                    per_path_resolutions,
                    Some(&cancel),
                ),
                _ => (failed_result("Invalid operation kind".to_string()), false),
            };
            (work_result, active_duration(copy_started, &progress))
        })
        .await;

        ticker.abort();

        let (work_result, duration) = work_result.unwrap_or_else(|join_error| {
            (
                (
                    failed_result(format!("Copy/move task failed: {}", join_error)),
                    false,
                ),
                Duration::ZERO,
            )
        });
        let finished = finished_payload(
            job_id_done.clone(),
            work_result,
            &finished_progress,
            duration,
        );

        let _ = app.emit("copy-move-job-finished", &finished);

        if let Ok(mut guard) = COPY_MOVE_JOBS.lock() {
            guard.remove(&job_id_done);
        }
        drop(job_paths);
    });

    Ok(())
}

pub(crate) fn has_running_jobs() -> bool {
    COPY_MOVE_JOBS.lock().is_ok_and(|jobs| !jobs.is_empty())
}

#[tauri::command]
pub fn cancel_copy_move_job(job_id: String) -> bool {
    let Ok(guard) = COPY_MOVE_JOBS.lock() else {
        return false;
    };
    if let Some(job) = guard.get(&job_id) {
        job.cancel.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[tauri::command]
pub fn pause_copy_move_job(job_id: String, paused: bool) -> bool {
    let Ok(guard) = COPY_MOVE_JOBS.lock() else {
        return false;
    };
    if let Some(job) = guard.get(&job_id) {
        job.progress.paused.store(paused, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn totals(progress: &JobProgress) -> (u64, u64) {
        (
            progress.items_total.load(Ordering::Relaxed),
            progress.bytes_total.load(Ordering::Relaxed),
        )
    }

    #[test]
    fn copy_scan_counts_every_file_and_its_bytes() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        fs::create_dir_all(source.join("nested/deeper")).unwrap();
        fs::write(source.join("a.txt"), b"12345").unwrap();
        fs::write(source.join("nested/b.txt"), b"123").unwrap();
        fs::write(source.join("nested/deeper/c.txt"), b"").unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let progress = JobProgress::default();
        scan_sources(
            "copy",
            &[source.to_string_lossy().to_string()],
            &destination.to_string_lossy(),
            &AtomicBool::new(false),
            &progress,
        );

        assert_eq!(totals(&progress), (3, 8));
    }

    #[test]
    fn move_scan_on_the_same_volume_counts_one_item_per_source() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::write(source.join("nested/b.txt"), b"123").unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let progress = JobProgress::default();
        scan_sources(
            "move",
            &[source.to_string_lossy().to_string()],
            &destination.to_string_lossy(),
            &AtomicBool::new(false),
            &progress,
        );

        assert_eq!(totals(&progress), (1, 0));
    }

    #[test]
    fn copy_reports_bytes_and_items_through_the_progress_scope() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::write(source.join("a.txt"), vec![7u8; 4096]).unwrap();
        fs::write(source.join("nested/b.txt"), vec![1u8; 100]).unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let progress = Arc::new(JobProgress::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let _scope = ProgressScope::enter(progress.clone());
        let (result, cancelled) = copy_items_impl(
            vec![source.to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
            None,
            None,
            Some(&cancel),
        );

        assert!(result.success && !cancelled);
        assert_eq!(progress.items_done.load(Ordering::Relaxed), 2);
        assert_eq!(progress.bytes_done.load(Ordering::Relaxed), 4196);
        assert_eq!(result.moved_paths.len(), 1);
        assert_eq!(
            result.moved_paths[0].to,
            crate::utils::normalize_path(&destination.join("source").to_string_lossy())
        );
    }

    #[test]
    fn finished_payload_reports_only_copied_files() {
        let temp = tempdir().unwrap();
        let big = temp.path().join("big.bin");
        let small = temp.path().join("small.bin");
        fs::write(&big, vec![1u8; 4096]).unwrap();
        fs::write(&small, vec![2u8; 100]).unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();
        fs::write(destination.join("big.bin"), b"old").unwrap();

        let progress = Arc::new(JobProgress::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let _scope = ProgressScope::enter(progress.clone());
        let work_result = copy_items_impl(
            vec![
                big.to_string_lossy().to_string(),
                small.to_string_lossy().to_string(),
            ],
            destination.to_string_lossy().to_string(),
            Some("skip".to_string()),
            None,
            Some(&cancel),
        );
        let payload = finished_payload(
            "job".to_string(),
            work_result,
            &progress,
            Duration::from_millis(1500),
        );

        assert!(payload.success);
        assert_eq!(payload.skipped_count, Some(1));
        assert_eq!(payload.items_done, 1);
        assert_eq!(payload.bytes_done, 100);
        assert_eq!(payload.duration_ms, 1500);
        assert_eq!(payload.biggest_file_bytes, 100);
        assert_eq!(payload.biggest_file_name, "small.bin");
    }

    #[test]
    fn finished_payload_of_a_same_volume_move_has_no_bytes() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source.bin");
        fs::write(&source, vec![1u8; 4096]).unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let progress = Arc::new(JobProgress::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let _scope = ProgressScope::enter(progress.clone());
        let work_result = move_items_impl(
            vec![source.to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
            None,
            None,
            Some(&cancel),
        );
        let payload = finished_payload("job".to_string(), work_result, &progress, Duration::ZERO);

        assert!(payload.success);
        assert!(destination.join("source.bin").exists());
        assert_eq!(payload.items_done, 1);
        assert_eq!(payload.bytes_done, 0);
        assert_eq!(payload.biggest_file_bytes, 0);
        assert_eq!(payload.biggest_file_name, "");
    }

    #[test]
    fn finished_payload_counts_every_copied_file_of_a_folder() {
        let temp = tempdir().unwrap();
        let folder = temp.path().join("folder");
        fs::create_dir_all(folder.join("inner")).unwrap();
        fs::write(folder.join("a.txt"), b"a").unwrap();
        fs::write(folder.join("b.txt"), b"b").unwrap();
        fs::write(folder.join("inner").join("c.txt"), b"c").unwrap();
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();

        let progress = Arc::new(JobProgress::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let _scope = ProgressScope::enter(progress.clone());
        let source = vec![folder.to_string_lossy().to_string()];
        let target = destination.to_string_lossy().to_string();
        let first = copy_items_impl(source.clone(), target.clone(), None, None, Some(&cancel));
        assert_eq!(
            finished_payload("job".to_string(), first, &progress, Duration::ZERO).items_done,
            3
        );

        let skipped_progress = Arc::new(JobProgress::default());
        let _skipped_scope = ProgressScope::enter(skipped_progress.clone());
        let skipped = copy_items_impl(
            source,
            target,
            Some("skip".to_string()),
            None,
            Some(&cancel),
        );
        let payload = finished_payload(
            "job".to_string(),
            skipped,
            &skipped_progress,
            Duration::ZERO,
        );
        assert_eq!(payload.skipped_count, Some(1));
        assert_eq!(payload.items_done, 0);
    }

    #[test]
    fn active_duration_leaves_out_pauses() {
        let progress = JobProgress::default();
        progress.paused_ms.store(60_000, Ordering::Relaxed);
        let started = Instant::now() - Duration::from_secs(65);
        let active = active_duration(started, &progress);
        assert!(active >= Duration::from_secs(5) && active < Duration::from_secs(6));
        assert_eq!(active_duration(Instant::now(), &progress), Duration::ZERO);
    }
}
