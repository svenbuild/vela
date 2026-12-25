// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::mpsc::UnboundedSender;

use crate::delete_job::throttle_progress;
use crate::file_operations::{
    path_resolution_from_entries, CancelScope, ConflictItem, CopyStamp, PathResolution,
};
use crate::utils::normalize_path;

use super::compress::create_archive_from_sources_with_sink;
use super::extract::{
    extract_archive_to_directory_with_options, list_extract_conflicts, ExtractOptions, RootFolder,
};
use super::format::{archive_stem, with_format_suffix, ArchiveFormat};
use super::{browse, rewrite};

pub const ARCHIVE_JOB_CANCELLED: &str = "__ARCHIVE_JOB_CANCELLED__";
pub const ARCHIVE_ERROR_DESTINATION_INSIDE_SELECTED_FOLDER: &str =
    "__ARCHIVE_DESTINATION_INSIDE_SELECTED_FOLDER__";
pub const ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS: &str = "__ARCHIVE_OUTPUT_ALREADY_EXISTS__";
pub const ARCHIVE_ERROR_WRONG_PASSWORD: &str = "__ARCHIVE_WRONG_PASSWORD__";
pub const ARCHIVE_ERROR_RAR_TOOL_MISSING: &str = "__ARCHIVE_RAR_TOOL_MISSING__";
pub const ARCHIVE_ERROR_RAR_ENCRYPTED: &str = "__ARCHIVE_RAR_ENCRYPTED__";
pub const ARCHIVE_ERROR_TOO_MANY_ENTRIES: &str = "__ARCHIVE_TOO_MANY_ENTRIES__";
pub const ARCHIVE_ERROR_TOO_LARGE: &str = "__ARCHIVE_TOO_LARGE__";
pub const ARCHIVE_ERROR_PATH_TOO_LONG: &str = "__ARCHIVE_PATH_TOO_LONG__";
pub const ARCHIVE_ERROR_NOT_ENOUGH_SPACE: &str = "__ARCHIVE_NOT_ENOUGH_SPACE__";
/// Entries of an encrypted archive are only unpacked by Extract, which asks for the password.
pub const ARCHIVE_ERROR_ENCRYPTED: &str = "__ARCHIVE_ENCRYPTED__";
pub const ARCHIVE_ERROR_READ_ONLY: &str = "__ARCHIVE_READ_ONLY__";
pub const ARCHIVE_ERROR_MOVE_INEXACT: &str = "__ARCHIVE_MOVE_INEXACT__";
/// Two selected entries of different archive folders share a name.
pub const ARCHIVE_ERROR_SAME_NAME_SELECTED: &str = "__ARCHIVE_SAME_NAME_SELECTED__";

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ArchiveJobRequest {
    ExtractHere {
        archive_path: String,
        destination_dir: String,
        password: Option<String>,
        encoding: Option<String>,
        per_path_resolutions: Option<Vec<PathResolution>>,
    },
    ExtractToNamedFolder {
        archive_path: String,
        password: Option<String>,
        encoding: Option<String>,
        per_path_resolutions: Option<Vec<PathResolution>>,
    },
    /// The format follows the destination file name, zip by default.
    Compress {
        source_paths: Vec<String>,
        destination_path: String,
    },
    /// Entries of one archive folder, copied out like an extraction.
    ExtractEntries {
        entry_paths: Vec<String>,
        destination_dir: String,
        per_path_resolutions: Option<Vec<PathResolution>>,
        /// Cut: remove the entries from the archive afterwards, unless one was skipped.
        #[serde(default)]
        move_out: bool,
    },
    AddToArchive {
        folder: String,
        source_paths: Vec<String>,
    },
    DeleteFromArchive {
        entry_paths: Vec<String>,
    },
    RenameInArchive {
        entry_path: String,
        new_name: String,
    },
    NewItemInArchive {
        folder: String,
        name: String,
        is_directory: bool,
    },
}

impl ArchiveJobRequest {
    /// The archive, sources and destination the job reads or writes.
    pub(super) fn paths(&self) -> Vec<String> {
        match self {
            Self::ExtractHere {
                archive_path,
                destination_dir,
                ..
            } => vec![archive_path.clone(), destination_dir.clone()],
            // The archive may be a link to another drive than the folder it is extracted into.
            Self::ExtractToNamedFolder { archive_path, .. } => {
                let archive = PathBuf::from(normalize_path(archive_path));
                std::iter::once(archive_path.clone())
                    .chain(
                        named_folder_destination(&archive)
                            .ok()
                            .map(|destination| destination.to_string_lossy().into_owned()),
                    )
                    .collect()
            }
            Self::Compress {
                source_paths,
                destination_path,
            }
            | Self::AddToArchive {
                source_paths,
                folder: destination_path,
            } => source_paths
                .iter()
                .chain([destination_path])
                .cloned()
                .collect(),
            Self::ExtractEntries {
                entry_paths,
                destination_dir,
                ..
            } => entry_paths
                .iter()
                .chain([destination_dir])
                .cloned()
                .collect(),
            Self::DeleteFromArchive { entry_paths, .. } => entry_paths.clone(),
            Self::RenameInArchive { entry_path, .. } => vec![entry_path.clone()],
            Self::NewItemInArchive { folder, .. } => vec![folder.clone()],
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveJobProgressPayload {
    pub job_id: String,
    pub percent: u32,
    pub detail: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveJobFinishedPayload {
    pub job_id: String,
    pub success: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_path: Option<String>,
}

pub struct ProgressSink {
    cancel: Arc<AtomicBool>,
    tx: UnboundedSender<(u32, String)>,
    notices: Mutex<Vec<String>>,
    /// The unpacked files as they were written, noted only for a move out of an archive.
    written: Mutex<Option<HashMap<PathBuf, CopyStamp>>>,
}

impl ProgressSink {
    pub fn check_cancelled(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(ARCHIVE_JOB_CANCELLED.to_string())
        } else {
            Ok(())
        }
    }

    fn new(cancel: Arc<AtomicBool>, tx: UnboundedSender<(u32, String)>) -> Self {
        Self {
            cancel,
            tx,
            notices: Mutex::new(Vec::new()),
            written: Mutex::new(None),
        }
    }

    /// Lets the cancel of this job also end a wait for a drive.
    pub fn cancel_scope(&self) -> CancelScope {
        CancelScope::enter(Some(&self.cancel))
    }

    pub fn note_written_files(&self) {
        *self
            .written
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(HashMap::new());
    }

    /// Call for each unpacked file; `stamp` runs only when the files are noted. An archive can hold
    /// a path twice, then the later file counts.
    pub fn file_written(
        &self,
        stamp: impl FnOnce() -> Result<(PathBuf, CopyStamp), String>,
    ) -> Result<(), String> {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(files) = written.as_mut() {
            let (path, stamp) = stamp()?;
            files.insert(path, stamp);
        }
        Ok(())
    }

    pub fn take_written_files(&self) -> HashMap<PathBuf, CopyStamp> {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        written.take().unwrap_or_default()
    }

    /// Something the user must know when the job ends, however it ends.
    pub fn notice(&self, message: String) {
        log::warn!("{message}");
        if let Ok(mut notices) = self.notices.lock() {
            notices.push(message);
        }
    }

    pub fn take_notices(&self) -> Vec<String> {
        self.notices
            .lock()
            .map(|mut notices| std::mem::take(&mut *notices))
            .unwrap_or_default()
    }

    pub fn report(&self, percent: u32, detail: String) {
        let _ = self.tx.send((percent, detail));
    }

    /// A sink that cannot be cancelled and whose progress goes nowhere.
    pub(super) fn detached() -> Self {
        Self::registered(None)
    }

    /// A sink whose progress goes nowhere, cancelled through `cancel_archive_job(job_id)`.
    fn registered(job_id: Option<&str>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        if let (Some(job_id), Ok(mut guard)) = (job_id, ARCHIVE_JOBS.lock()) {
            guard.insert(job_id.to_string(), cancel.clone());
        }
        let (tx, _) = tokio::sync::mpsc::unbounded_channel();
        Self::new(cancel, tx)
    }

    #[cfg(test)]
    pub fn for_test_with_progress() -> (Self, tokio::sync::mpsc::UnboundedReceiver<(u32, String)>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (Self::new(Arc::new(AtomicBool::new(false)), tx), rx)
    }

    #[cfg(test)]
    pub fn for_test() -> (Self, Arc<AtomicBool>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, _) = tokio::sync::mpsc::unbounded_channel();
        (Self::new(cancel.clone(), tx), cancel)
    }
}

static ARCHIVE_JOBS: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

static ARCHIVE_JOB_COUNTER: AtomicU64 = AtomicU64::new(0);

fn new_archive_job_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let sequence = ARCHIVE_JOB_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("archive-{}-{}", millis, sequence)
}

/// The folder named after the archive, next to it. The name must be one plain folder name
/// and must not be a link, so extraction cannot be sent anywhere else.
pub(super) fn named_folder_destination(archive: &Path) -> Result<PathBuf, String> {
    let parent = archive.parent().ok_or("Invalid archive path")?;
    let stem = archive_stem(archive).ok_or("Invalid archive name")?;
    let mut components = Path::new(&stem).components();
    let is_plain_name = matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(name)), None) if name == stem.as_str()
    );
    if !is_plain_name {
        return Err(format!("Cannot name a folder after the archive: {}", stem));
    }
    let parent = dunce::canonicalize(parent)
        .map_err(|error| format!("Failed to resolve archive folder: {}", error))?;
    let destination = parent.join(&stem);
    if std::fs::symlink_metadata(&destination)
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(format!(
            "Cannot extract into {}: it is a link",
            destination.display()
        ));
    }
    Ok(destination)
}

/// Without `destination_dir` the archive goes to the folder named after it. With `job_id`
/// the check can be stopped with `cancel_archive_job`.
#[tauri::command]
pub async fn check_extract_conflicts(
    archive_path: String,
    destination_dir: Option<String>,
    encoding: Option<String>,
    password: Option<String>,
    job_id: Option<String>,
    entry_paths: Option<Vec<String>>,
) -> Result<Vec<ConflictItem>, String> {
    tokio::task::spawn_blocking(move || {
        let sink = ProgressSink::registered(job_id.as_deref());
        let archive = PathBuf::from(normalize_path(&archive_path));
        let result = match (&entry_paths, &destination_dir) {
            (Some(entry_paths), Some(destination)) => browse::list_entry_conflicts(
                entry_paths,
                &PathBuf::from(normalize_path(destination)),
                &sink,
            ),
            _ => list_archive_conflicts(
                &archive,
                destination_dir,
                encoding.as_deref(),
                password.as_deref(),
                &sink,
            ),
        };
        if let (Some(job_id), Ok(mut guard)) = (job_id, ARCHIVE_JOBS.lock()) {
            guard.remove(&job_id);
        }
        result
    })
    .await
    .map_err(|error| format!("Conflict check failed: {}", error))?
}

fn list_archive_conflicts(
    archive: &Path,
    destination_dir: Option<String>,
    encoding: Option<&str>,
    password: Option<&str>,
    sink: &ProgressSink,
) -> Result<Vec<ConflictItem>, String> {
    let (destination, root_folder) = match destination_dir {
        Some(path) => (PathBuf::from(normalize_path(&path)), RootFolder::Keep),
        None => (named_folder_destination(archive)?, RootFolder::Strip),
    };
    list_extract_conflicts(
        archive,
        archive,
        &destination,
        encoding,
        password.map(str::as_bytes),
        root_folder,
        sink,
    )
}

fn run_archive_job_blocking(
    request: ArchiveJobRequest,
    sink: &ProgressSink,
) -> Result<Option<String>, String> {
    match request {
        ArchiveJobRequest::ExtractHere {
            archive_path,
            destination_dir,
            password,
            encoding,
            per_path_resolutions,
        } => {
            let archive = PathBuf::from(normalize_path(&archive_path));
            let destination = PathBuf::from(normalize_path(&destination_dir));
            let password_bytes = password.as_deref().map(str::as_bytes);
            let encoding_label = encoding.as_deref();
            let conflict_resolutions = per_path_resolutions.map(path_resolution_from_entries);
            extract_archive_to_directory_with_options(
                &archive,
                &destination,
                ExtractOptions {
                    password: password_bytes,
                    encoding: encoding_label,
                    root_folder: RootFolder::Keep,
                    conflict_resolutions: conflict_resolutions.as_ref(),
                    sink: Some(sink),
                },
            )?;
            Ok(Some(normalize_path(&destination.to_string_lossy())))
        }
        ArchiveJobRequest::ExtractToNamedFolder {
            archive_path,
            password,
            encoding,
            per_path_resolutions,
        } => {
            let archive = PathBuf::from(normalize_path(&archive_path));
            let password_bytes = password.as_deref().map(str::as_bytes);
            let encoding_label = encoding.as_deref();
            let conflict_resolutions = per_path_resolutions.map(path_resolution_from_entries);
            let destination = named_folder_destination(&archive)?;
            if crate::utils::path_entry_exists(&destination) && !destination.is_dir() {
                return Err(format!(
                    "Cannot create folder: {} already exists as a file",
                    destination.display()
                ));
            }
            extract_archive_to_directory_with_options(
                &archive,
                &destination,
                ExtractOptions {
                    password: password_bytes,
                    encoding: encoding_label,
                    root_folder: RootFolder::Strip,
                    conflict_resolutions: conflict_resolutions.as_ref(),
                    sink: Some(sink),
                },
            )?;
            Ok(Some(normalize_path(&destination.to_string_lossy())))
        }
        ArchiveJobRequest::Compress {
            source_paths,
            destination_path,
        } => {
            let sources: Vec<PathBuf> = source_paths
                .into_iter()
                .map(|path| PathBuf::from(normalize_path(&path)))
                .collect();
            let destination = PathBuf::from(normalize_path(&destination_path));
            let file_name = destination
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let format = ArchiveFormat::from_file_name(&file_name).unwrap_or(ArchiveFormat::Zip);
            let destination = create_archive_from_sources_with_sink(
                &sources,
                &with_format_suffix(&destination, format),
                format,
                Some(sink),
            )?;
            Ok(Some(normalize_path(&destination.to_string_lossy())))
        }
        ArchiveJobRequest::ExtractEntries {
            entry_paths,
            destination_dir,
            per_path_resolutions,
            move_out,
        } => {
            let destination = PathBuf::from(normalize_path(&destination_dir));
            let skipped = per_path_resolutions
                .iter()
                .flatten()
                .any(|entry| entry.resolution == "skip");
            let conflict_resolutions = per_path_resolutions.map(path_resolution_from_entries);
            if move_out {
                rewrite::move_out(
                    &entry_paths,
                    &destination,
                    conflict_resolutions.as_ref(),
                    !skipped,
                    sink,
                )
                .map(Some)
            } else {
                browse::extract_entries(
                    &entry_paths,
                    &destination,
                    conflict_resolutions.as_ref(),
                    sink,
                )?;
                Ok(Some(normalize_path(&destination.to_string_lossy())))
            }
        }
        ArchiveJobRequest::AddToArchive {
            folder,
            source_paths,
        } => rewrite::add(&folder, &source_paths, sink).map(Some),
        ArchiveJobRequest::DeleteFromArchive { entry_paths } => {
            rewrite::delete(&entry_paths, sink).map(Some)
        }
        ArchiveJobRequest::RenameInArchive {
            entry_path,
            new_name,
        } => rewrite::rename(&entry_path, &new_name, sink).map(Some),
        ArchiveJobRequest::NewItemInArchive {
            folder,
            name,
            is_directory,
        } => rewrite::new_item(&folder, &name, is_directory, sink).map(Some),
    }
}

const MAX_MESSAGE_LINES: usize = 5;

/// A successful job with an error is done, but left something behind that the user must know.
fn finished_payload(
    job_id: String,
    result: Result<Option<String>, String>,
    notices: Vec<String>,
) -> ArchiveJobFinishedPayload {
    let was_cancelled = matches!(&result, Err(message) if message == ARCHIVE_JOB_CANCELLED);
    let message = result.as_ref().err().filter(|_| !was_cancelled);
    let mut messages: Vec<String> = message.cloned().into_iter().chain(notices).collect();
    // All of them are in the log.
    if messages.len() > MAX_MESSAGE_LINES {
        let more = messages.split_off(MAX_MESSAGE_LINES).len();
        messages.push(format!("and {more} more"));
    }
    ArchiveJobFinishedPayload {
        job_id,
        success: result.is_ok(),
        cancelled: was_cancelled && messages.is_empty(),
        error: (!messages.is_empty()).then(|| messages.join("\n")),
        result_path: result.ok().flatten(),
    }
}

#[tauri::command]
pub async fn start_archive_job(
    app: AppHandle,
    request: ArchiveJobRequest,
    job_id: Option<String>,
) -> Result<String, String> {
    let job_paths =
        crate::drive_removal::JobPaths::register(request.paths().iter().map(String::as_str))?;
    let job_id = job_id.unwrap_or_else(new_archive_job_id);
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut guard = ARCHIVE_JOBS
            .lock()
            .map_err(|_| "Archive job registry lock failed".to_string())?;
        guard.insert(job_id.clone(), cancel.clone());
    }

    let (progress_tx, mut progress_rx) = tokio::sync::mpsc::unbounded_channel::<(u32, String)>();

    let app_progress = app.clone();
    let job_id_progress = job_id.clone();
    let emit_progress = tokio::spawn(async move {
        throttle_progress(&mut progress_rx, |(percent, detail)| {
            let payload = ArchiveJobProgressPayload {
                job_id: job_id_progress.clone(),
                percent,
                detail,
            };
            let _ = app_progress.emit("archive-job-progress", &payload);
        })
        .await;
    });

    let app_done = app.clone();
    let job_id_done = job_id.clone();
    tokio::spawn(async move {
        let work_result = tokio::task::spawn_blocking(move || {
            let sink = ProgressSink::new(cancel, progress_tx);
            let result = run_archive_job_blocking(request, &sink);
            (result, sink.take_notices())
        })
        .await;

        let _ = emit_progress.await;

        let (result, notices) = work_result.unwrap_or_else(|join_error| {
            let message = format!("Archive task failed: {}", join_error);
            (Err(message), Vec::new())
        });
        let finished = finished_payload(job_id_done.clone(), result, notices);

        let _ = app_done.emit("archive-job-finished", &finished);

        if let Ok(mut guard) = ARCHIVE_JOBS.lock() {
            guard.remove(&job_id_done);
        }
        drop(job_paths);
    });

    Ok(job_id)
}

pub(crate) fn has_running_jobs() -> bool {
    ARCHIVE_JOBS.lock().is_ok_and(|jobs| !jobs.is_empty())
}

#[tauri::command]
pub fn cancel_archive_job(job_id: String) -> bool {
    let Ok(guard) = ARCHIVE_JOBS.lock() else {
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
    use super::*;

    #[test]
    fn a_finished_job_tells_a_few_messages_and_counts_the_rest() {
        let finished = |result, count: usize| {
            let notices = (1..=count).map(|n| format!("kept {n}")).collect();
            finished_payload("job".to_string(), result, notices)
        };
        let cancelled = || Err(ARCHIVE_JOB_CANCELLED.to_string());

        assert!(finished(cancelled(), 0).cancelled);
        let told = finished(cancelled(), 1);
        assert!(!told.cancelled && !told.success);
        assert_eq!(told.error.as_deref(), Some("kept 1"));

        let kept = finished(Ok(None), 1);
        assert!(kept.success);
        assert_eq!(kept.error.as_deref(), Some("kept 1"));
        assert_eq!(finished(Ok(None), 0).error, None);

        let failed = finished(Err("failed".to_string()), 7).error.unwrap();
        assert_eq!(failed, "failed\nkept 1\nkept 2\nkept 3\nkept 4\nand 3 more");
    }
}
