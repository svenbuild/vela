// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use crate::dir_reader::path_is_on_removable_drive;
use crate::utils::{
    current_metadata, delete_path_to_trash, disk_threads, listed_metadata, minimize_delete_paths,
    normalize_path, path_entry_exists, remove_dir_or_file, remove_non_folder,
    source_and_destination_same_directory, unique_path_with_index,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_REQUEST_ABORTED, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        CopyFileExW, CreateFileW, FileRenameInfoEx, GetFileAttributesW, GetFileInformationByHandle,
        MoveFileExW, SetFileAttributesW, SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        DELETE, FILE_ATTRIBUTE_HIDDEN, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        INVALID_FILE_ATTRIBUTES, MOVEFILE_REPLACE_EXISTING, OPEN_EXISTING,
    },
    System::WindowsProgramming::{COPY_FILE_FAIL_IF_EXISTS, PROGRESS_CANCEL, PROGRESS_CONTINUE},
};

mod verification;
use verification::{verified_entries, verify_entry, CopiedKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovedPathPair {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FileOperationResult {
    pub success: bool,
    pub error: Option<String>,
    pub copied_count: Option<u32>,
    pub skipped_count: Option<u32>,
    #[serde(default)]
    pub moved_paths: Vec<MovedPathPair>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ConflictItem {
    pub source_path: String,
    pub source_name: String,
    pub source_is_dir: bool,
    pub source_size: Option<u64>,
    pub source_modified_ms: Option<u64>,
    pub destination_path: String,
    pub destination_is_dir: bool,
    pub destination_size: Option<u64>,
    pub destination_modified_ms: Option<u64>,
    pub relative_path: String,
    pub replace_removes_source: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PathResolution {
    pub destination_path: String,
    pub resolution: String,
}

pub(crate) fn copy_symlink(source: &Path, dest: &Path) -> std::io::Result<()> {
    let target = fs::read_link(source)?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, dest)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;

        let meta = fs::symlink_metadata(source)?;
        if !meta.file_type().is_symlink_dir() {
            return std::os::windows::fs::symlink_file(&target, dest);
        }

        match std::os::windows::fs::symlink_dir(&target, dest) {
            Err(error) if symlink_create_failed_use_file_copy_instead(&error) => {
                let absolute_target = match source.parent() {
                    Some(parent) if target.is_relative() => parent.join(&target),
                    _ => target.clone(),
                };
                crate::link_operations::create_junction(&absolute_target, dest, true)
                    .map_err(|_| error)
            }
            result => result,
        }
    }
}

fn symlink_create_failed_use_file_copy_instead(error: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(error.raw_os_error(), Some(1314) | Some(5))
    }
    #[cfg(unix)]
    {
        matches!(
            error.kind(),
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Unsupported,
        )
    }
}

const CANCELLED_MESSAGE: &str = "Operation cancelled";

thread_local! {
    static ACTIVE_CANCEL_FLAG: std::cell::RefCell<Option<Arc<AtomicBool>>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) struct CancelScope;

impl CancelScope {
    pub(crate) fn enter(cancel: Option<&Arc<AtomicBool>>) -> Self {
        ACTIVE_CANCEL_FLAG.with(|flag| *flag.borrow_mut() = cancel.cloned());
        CancelScope
    }
}

impl Drop for CancelScope {
    fn drop(&mut self) {
        ACTIVE_CANCEL_FLAG.with(|flag| *flag.borrow_mut() = None);
    }
}

/// Live counters of a running copy or move job. The job's ticker reads them,
/// so the copy loop never sends events itself.
#[derive(Default)]
pub(crate) struct JobProgress {
    pub(crate) verification: Option<verification::CopyVerification>,
    /// Set for a copy out of a folder comparison.
    pub(crate) compared: Option<crate::folder_compare_copy::ComparedGroup>,
    pub(crate) paused: AtomicBool,
    pub(crate) scanning: AtomicBool,
    pub(crate) items_total: AtomicU64,
    pub(crate) bytes_total: AtomicU64,
    pub(crate) items_done: AtomicU64,
    pub(crate) bytes_done: AtomicU64,
    pub(crate) current_name: Mutex<String>,
    /// Size and name of the biggest file copied so far; skipped files are not copied.
    pub(crate) biggest_file: Mutex<(u64, String)>,
    /// Time the job waited while paused, so the stats measure only active copying.
    pub(crate) paused_ms: AtomicU64,
    /// How many threads wait for the end of a pause, and since when the first one does.
    pub(crate) waiting: Mutex<(u32, Option<Instant>)>,
}

thread_local! {
    static ACTIVE_PROGRESS: std::cell::RefCell<Option<Arc<JobProgress>>> =
        const { std::cell::RefCell::new(None) };
}

pub(crate) struct ProgressScope;

impl ProgressScope {
    pub(crate) fn enter(progress: Arc<JobProgress>) -> Self {
        ACTIVE_PROGRESS.with(|active| *active.borrow_mut() = Some(progress));
        ProgressScope
    }
}

impl Drop for ProgressScope {
    fn drop(&mut self) {
        ACTIVE_PROGRESS.with(|active| *active.borrow_mut() = None);
    }
}

fn with_progress(action: impl FnOnce(&JobProgress)) {
    ACTIVE_PROGRESS.with(|active| {
        if let Some(progress) = active.borrow().as_ref() {
            action(progress);
        }
    });
}

/// A copy out of a folder comparison only goes on while `source` and its target in
/// `destination` are still what was compared. `None` for any other copy.
fn check_compared(source: &Path, destination: &Path) -> Option<Result<(), String>> {
    ACTIVE_PROGRESS.with_borrow(|job| {
        let compared = job.as_ref()?.compared.as_ref()?;
        Some(
            compared
                .check(source, destination)
                .map_err(|error| error.to_string()),
        )
    })
}

fn wait_while_paused(progress: &JobProgress) {
    if !progress.paused.load(Ordering::Relaxed) {
        return;
    }
    if let Ok(mut waiting) = progress.waiting.lock() {
        waiting.0 += 1;
        waiting.1.get_or_insert_with(Instant::now);
    }
    while progress.paused.load(Ordering::Relaxed) && !is_cancel_requested() {
        std::thread::sleep(Duration::from_millis(100));
    }
    // Threads that wait together count as one pause.
    if let Ok(mut waiting) = progress.waiting.lock() {
        waiting.0 -= 1;
        if waiting.0 == 0 {
            let waited = waiting
                .1
                .take()
                .map_or(0, |since| since.elapsed().as_millis());
            progress
                .paused_ms
                .fetch_add(u64::try_from(waited).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
    }
}

fn start_progress_item(path: &Path) {
    with_progress(|progress| {
        wait_while_paused(progress);
        if let (Some(name), Ok(mut current)) = (path.file_name(), progress.current_name.lock()) {
            *current = name.to_string_lossy().into_owned();
        }
    });
}

fn finish_progress_item() {
    with_progress(|progress| {
        progress.items_done.fetch_add(1, Ordering::Relaxed);
    });
}

fn record_copied_file(path: &Path, bytes: u64) {
    with_progress(|progress| {
        if let Ok(mut biggest) = progress.biggest_file.lock() {
            if bytes > biggest.0 {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                *biggest = (bytes, name.into_owned());
            }
        }
    });
}

fn add_progress_bytes(bytes: u64) {
    with_progress(|progress| {
        progress.bytes_done.fetch_add(bytes, Ordering::Relaxed);
    });
}

fn remove_progress_bytes(bytes: u64) {
    with_progress(|progress| {
        progress.bytes_done.fetch_sub(bytes, Ordering::Relaxed);
    });
}

fn active_cancel_flag() -> Option<Arc<AtomicBool>> {
    ACTIVE_CANCEL_FLAG.with(|flag| flag.borrow().clone())
}

fn is_cancel_requested() -> bool {
    active_cancel_flag().is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// Waits while the job is paused, then fails when it was cancelled.
fn check_cancel() -> Result<(), String> {
    with_progress(wait_while_paused);
    if is_cancel_requested() {
        Err(CANCELLED_MESSAGE.to_string())
    } else {
        Ok(())
    }
}

fn cancelled_io_error() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Interrupted, CANCELLED_MESSAGE)
}

fn is_cancelled_io_error(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::Interrupted && error.to_string() == CANCELLED_MESSAGE
}

fn copy_error_message(dest: &Path, error: &std::io::Error) -> String {
    if is_cancelled_io_error(error) {
        CANCELLED_MESSAGE.to_string()
    } else {
        format!("{}: {}", dest.display(), error)
    }
}

/// A file that was copied.
#[derive(Debug, Clone, Copy)]
struct Written {
    bytes: u64,
    /// Device and number as the system gave them to the open file; None on Windows.
    number: Option<(u64, u64)>,
}

#[cfg(windows)]
fn copy_file_cancellable(
    source: &Path,
    dest: &Path,
    cancel: &Arc<AtomicBool>,
) -> std::io::Result<Written> {
    struct CopyCallbackState {
        cancel: Arc<AtomicBool>,
        reported_bytes: u64,
    }

    unsafe extern "system" fn progress_routine(
        _total_file_size: i64,
        total_bytes_transferred: i64,
        _stream_size: i64,
        _stream_bytes_transferred: i64,
        _stream_number: u32,
        _callback_reason: u32,
        _source_file: HANDLE,
        _destination_file: HANDLE,
        data: *const std::ffi::c_void,
    ) -> u32 {
        let state = unsafe { &mut *(data as *mut CopyCallbackState) };
        let transferred = total_bytes_transferred.max(0) as u64;
        add_progress_bytes(transferred.saturating_sub(state.reported_bytes));
        state.reported_bytes = state.reported_bytes.max(transferred);
        with_progress(wait_while_paused);
        if state.cancel.load(Ordering::Relaxed) {
            PROGRESS_CANCEL
        } else {
            PROGRESS_CONTINUE
        }
    }

    let source_wide = wide_path(source);
    let dest_wide = wide_path(dest);
    let mut state = CopyCallbackState {
        cancel: cancel.clone(),
        reported_bytes: 0,
    };
    let state_pointer: *mut CopyCallbackState = &mut state;
    let copied = unsafe {
        CopyFileExW(
            source_wide.as_ptr(),
            dest_wide.as_ptr(),
            Some(progress_routine),
            state_pointer.cast::<std::ffi::c_void>(),
            std::ptr::null_mut(),
            COPY_FILE_FAIL_IF_EXISTS,
        )
    };

    if copied != 0 {
        return fs::metadata(dest).map(|metadata| Written {
            bytes: metadata.len(),
            number: None,
        });
    }

    let error = std::io::Error::last_os_error();
    remove_progress_bytes(state.reported_bytes);
    // Windows removes the partial copy itself.
    if error.raw_os_error() == Some(ERROR_REQUEST_ABORTED as i32) {
        return Err(cancelled_io_error());
    }
    Err(error)
}

/// Whether the kernel refuses to copy between the file systems of these files by itself, which
/// it can do for example between two folders of a Btrfs disk. Asks for 0 bytes, so nothing moves.
#[cfg(target_os = "linux")]
fn needs_plain_copy(source: &fs::File, dest: &fs::File) -> bool {
    use std::os::fd::AsRawFd;

    // SAFETY: both files are open; without offsets nothing is written to memory.
    let result = unsafe {
        libc::copy_file_range(
            source.as_raw_fd(),
            std::ptr::null_mut(),
            dest.as_raw_fd(),
            std::ptr::null_mut(),
            0,
            0,
        )
    };
    result < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EXDEV)
}

/// Copies what one read returns; 0 at the end of the file.
#[cfg(target_os = "linux")]
fn copy_block(
    source: &mut fs::File,
    dest: &mut fs::File,
    block: &mut [u8],
) -> std::io::Result<u64> {
    use std::io::{ErrorKind, Read, Write};

    loop {
        match source.read(block) {
            Ok(length) => {
                dest.write_all(&block[..length])?;
                return Ok(length as u64);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// Device and number of an open file, without asking a server.
#[cfg(target_os = "linux")]
fn file_identity(file: &fs::File) -> Option<(u64, u64)> {
    use std::os::fd::AsRawFd;

    // SAFETY: zeros are valid for this struct of numbers, and the file is open.
    let mut details: libc::statx = unsafe { std::mem::zeroed() };
    let asked = unsafe {
        libc::statx(
            file.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_STATX_DONT_SYNC,
            libc::STATX_INO,
            &mut details,
        )
    };
    (asked == 0).then_some((
        libc::makedev(details.stx_dev_major, details.stx_dev_minor),
        details.stx_ino,
    ))
}

/// Removes an unfinished copy, unless another file has taken its name since.
#[cfg(target_os = "linux")]
fn remove_partial_copy(copy: Option<(u64, u64)>, path: &Path) {
    use std::os::unix::fs::OpenOptionsExt;

    let found = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(path)
        .ok()
        .and_then(|file| file_identity(&file));
    if copy.is_some() && copy == found {
        let _ = fs::remove_file(path);
    }
}

/// Closes a written file and tells what `drop` hides: a network folder can refuse the content only now.
#[cfg(target_os = "linux")]
pub(crate) fn close_written(file: fs::File) -> std::io::Result<()> {
    use std::os::fd::IntoRawFd;

    #[cfg(test)]
    if let Some(error) = CLOSE_ERROR.take() {
        return Err(std::io::Error::from_raw_os_error(error));
    }
    // SAFETY: the descriptor was just taken out of the file, so nothing else closes it.
    if unsafe { libc::close(file.into_raw_fd()) } == 0 {
        return Ok(());
    }
    Err(std::io::Error::last_os_error())
}

#[cfg(target_os = "linux")]
fn copy_file_cancellable(
    source: &Path,
    dest: &Path,
    cancel: &Arc<AtomicBool>,
) -> std::io::Result<Written> {
    use std::io::Read;

    // Small enough that pause, cancel and the byte counter react within a moment on slow disks.
    const CHUNK_BYTES: u64 = 16 * 1024 * 1024;
    // A network folder of the desktop (FUSE) sends one request per read and write.
    const BLOCK_BYTES: u64 = 1024 * 1024;

    let mut source_file = fs::File::open(source)?;
    crate::utils::refresh_file(&source_file)?;
    let metadata = source_file.metadata()?;
    // Never truncates an existing item; a replace copies to a fresh temporary name first.
    let mut dest_file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)?;
    let mut copied_bytes = 0u64;
    // `std::io::copy` moves 64 KB at a time when the kernel cannot copy from one to the other.
    // Inside GVfs it does not say so: GVfs has no copy of its own, and the kernel then moves 64 KB
    // at a time itself.
    let plain_copy = needs_plain_copy(&source_file, &dest_file)
        || crate::dir_reader::is_linux_gvfs_path(&dest.to_string_lossy());
    let mut block =
        plain_copy.then(|| vec![0; metadata.len().clamp(64 * 1024, BLOCK_BYTES) as usize]);

    let result = loop {
        with_progress(wait_while_paused);
        if cancel.load(Ordering::Relaxed) {
            break Err(cancelled_io_error());
        }

        let copied = match &mut block {
            Some(block) => copy_block(&mut source_file, &mut dest_file, block),
            None => std::io::copy(&mut (&mut source_file).take(CHUNK_BYTES), &mut dest_file),
        };
        match copied {
            Ok(0) => break Ok(()),
            Ok(chunk_bytes) => {
                copied_bytes += chunk_bytes;
                add_progress_bytes(chunk_bytes);
            }
            Err(error) => break Err(error),
        }
    };

    if let Err(error) = result {
        remove_progress_bytes(copied_bytes);
        remove_partial_copy(file_identity(&dest_file), dest);
        return Err(error);
    }

    // USB sticks with FAT or exFAT refuse permissions; the copy is complete without them.
    let _ = dest_file.set_permissions(metadata.permissions());
    if let Ok(modified) = metadata.modified() {
        let _ = dest_file.set_modified(modified);
    }
    let number = file_identity(&dest_file);
    if let Err(error) = close_written(dest_file) {
        remove_progress_bytes(copied_bytes);
        remove_partial_copy(number, dest);
        return Err(error);
    }
    Ok(Written {
        bytes: copied_bytes,
        number,
    })
}

fn copy_file_resilient(source: &Path, dest: &Path) -> Result<Written, String> {
    let cancel = active_cancel_flag().unwrap_or_default();
    if verified_entries().is_some() && !fs::metadata(source).is_ok_and(|meta| meta.is_file()) {
        return Err(format!(
            "Cannot verify {} -> {} as a regular file",
            source.display(),
            dest.display()
        ));
    }
    let written = retry_transient(|| {
        start_progress_item(source);
        copy_file_cancellable(source, dest, &cancel)
    })
    .map_err(|error| copy_error_message(dest, &error))?;
    verify_entry(source, dest, CopiedKind::File)?;
    finish_progress_item();
    record_copied_file(source, written.bytes);
    Ok(written)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryKind {
    Missing,
    Dir,
    Leaf,
}

fn entry_kind(path: &Path) -> EntryKind {
    match fs::symlink_metadata(path) {
        Err(_) => EntryKind::Missing,
        Ok(metadata) if metadata.is_dir() => EntryKind::Dir,
        Ok(_) => EntryKind::Leaf,
    }
}

fn copy_leaf(source: &Path, dest: &Path) -> Result<(), String> {
    copy_leaf_counted(source, dest).map(|_| ())
}

/// Returns what was written for a regular file, `None` for anything else.
fn copy_leaf_counted(source: &Path, dest: &Path) -> Result<Option<Written>, String> {
    let metadata =
        fs::symlink_metadata(source).map_err(|error| format!("{}: {}", source.display(), error))?;

    if !metadata.file_type().is_symlink() {
        return copy_file_resilient(source, dest).map(Some);
    }

    match copy_symlink(source, dest) {
        Ok(()) => {
            verify_entry(source, dest, CopiedKind::Link)?;
            finish_progress_item();
            Ok(None)
        }
        Err(error) if symlink_create_failed_use_file_copy_instead(&error) => {
            if source.is_dir() {
                copy_dir_recursive(source, dest)?;
            } else {
                copy_file_resilient(source, dest)?;
            }
            Ok(None)
        }
        Err(error) => Err(format!("{}: {}", dest.display(), error)),
    }
}

fn copy_top_level_leaf(source: &Path, dest: &Path) -> Result<(), String> {
    if !source.exists() {
        return copy_leaf(source, dest);
    }

    copy_file_resilient(source, dest).map(|_| ())
}

fn copy_dir_recursive(source: &Path, destination: &Path) -> Result<(), String> {
    // Also a tree of empty folders reacts to pause and cancel.
    check_cancel()?;
    // Never copies into a folder that is already there: an undo trashes what the copy made.
    fs::create_dir(destination).map_err(|error| format!("{}: {}", destination.display(), error))?;
    verify_entry(source, destination, CopiedKind::Directory)?;

    let entries: Vec<_> = fs::read_dir(source)
        .map_err(|error| format!("{}: {}", source.display(), error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("{}: {}", source.display(), error))?;

    for entry in entries {
        let source_path = entry.path();
        let file_name = source_path.file_name().ok_or("Invalid file name")?;
        let dest_path = destination.join(file_name);

        if entry_kind(&source_path) == EntryKind::Dir {
            copy_dir_recursive(&source_path, &dest_path)?;
        } else {
            copy_leaf(&source_path, &dest_path)?;
        }
    }

    Ok(())
}

const COPY_THREADS: usize = 8;
/// Files up to this size are copied several at a time. For larger ones the disk is the limit.
const SMALL_FILE_BYTES: u64 = 1024 * 1024;
const SMALL_FILE_GROUP: usize = 256;

/// Copies a folder tree and keeps going after a failed entry; the failures are counted.
struct TreeCopy<'a> {
    /// Without threads all files are copied one by one, in the order of the folder.
    threads: Option<&'a rayon::ThreadPool>,
    /// Small files that wait to be copied together: place in the tree, source and destination.
    small_files: Vec<(usize, PathBuf, PathBuf)>,
    entries: usize,
    failed: u32,
    /// The failed entry that comes last in the tree, whichever thread ended last.
    last_error: Option<(usize, String)>,
}

impl<'a> TreeCopy<'a> {
    fn new(threads: Option<&'a rayon::ThreadPool>) -> Self {
        Self {
            threads,
            small_files: Vec::new(),
            entries: 0,
            failed: 0,
            last_error: None,
        }
    }

    /// Fails when nothing could be copied or the job was cancelled.
    fn copy(&mut self, source: &Path, destination: &Path) -> Result<(), String> {
        self.copy_folder(source, destination)?;
        self.copy_small_files()
    }

    fn copy_folder(&mut self, source: &Path, destination: &Path) -> Result<(), String> {
        check_cancel()?;

        // Never copies into a folder that is already there: an undo trashes what the copy made.
        fs::create_dir(destination)
            .map_err(|error| format!("{}: {}", destination.display(), error))?;

        let entries: Vec<_> = fs::read_dir(source)
            .map_err(|error| format!("{}: {}", source.display(), error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{}: {}", source.display(), error))?;

        for entry in entries {
            check_cancel()?;

            self.entries += 1;
            let place = self.entries;
            let source_path = entry.path();
            let dest_path = destination.join(entry.file_name());
            let is_small_file = match listed_metadata(&entry) {
                Ok(metadata) if metadata.is_dir() => {
                    let copied = self.copy_folder(&source_path, &dest_path);
                    self.count(place, copied)?;
                    continue;
                }
                Ok(metadata) => metadata.is_file() && metadata.len() <= SMALL_FILE_BYTES,
                Err(_) => false,
            };

            if is_small_file && self.threads.is_some() {
                self.small_files.push((place, source_path, dest_path));
                if self.small_files.len() == SMALL_FILE_GROUP {
                    self.copy_small_files()?;
                }
            } else {
                let copied = copy_leaf(&source_path, &dest_path);
                self.count(place, copied)?;
            }
        }

        Ok(())
    }

    fn copy_small_files(&mut self) -> Result<(), String> {
        let Some(threads) = self.threads else {
            return Ok(());
        };
        let files = std::mem::take(&mut self.small_files);
        let cancel = active_cancel_flag();
        let progress = ACTIVE_PROGRESS.with_borrow(Clone::clone);
        // The threads take part in the job of this one: its cancel, pause and progress.
        let copy = |(place, source, destination): &(usize, PathBuf, PathBuf)| {
            let _cancel_scope = CancelScope::enter(cancel.as_ref());
            let _progress_scope = progress.clone().map(ProgressScope::enter);
            (
                *place,
                check_cancel().and_then(|()| copy_leaf(source, destination)),
            )
        };
        let results: Vec<_> = threads.install(|| files.par_iter().map(copy).collect());
        results
            .into_iter()
            .try_for_each(|(place, copied)| self.count(place, copied))
    }

    /// Notes a failed entry; only a cancel ends the copy.
    fn count(&mut self, place: usize, copied: Result<(), String>) -> Result<(), String> {
        match copied {
            Err(error) if error == CANCELLED_MESSAGE => Err(error),
            Err(error) => {
                self.failed += 1;
                if self
                    .last_error
                    .as_ref()
                    .is_none_or(|(last, _)| *last < place)
                {
                    self.last_error = Some((place, error));
                }
                Ok(())
            }
            Ok(()) => Ok(()),
        }
    }
}

/// The errors of a finished copy or move, followed by warnings about items that are done but
/// left something behind. A job with only warnings still succeeds.
fn finished_message(
    failed_count: u32,
    last_error: Option<String>,
    warnings: Vec<String>,
) -> Option<String> {
    let messages: Vec<String> = file_operation_error_from_counts(failed_count, last_error)
        .into_iter()
        .chain(warnings)
        .collect();
    (!messages.is_empty()).then(|| messages.join("\n"))
}

fn file_operation_error_from_counts(
    failed_count: u32,
    last_error: Option<String>,
) -> Option<String> {
    match (failed_count, last_error) {
        (count, Some(last)) if count > 1 => {
            Some(format!("{} items failed. Last error: {}", count, last))
        }
        (_, Some(last)) => Some(last),
        (count, None) if count > 1 => Some(format!("{} items failed", count)),
        (_, None) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResolution {
    Replace,
    Skip,
    AutoRename,
}

impl ConflictResolution {
    fn from_str(value: &str) -> Self {
        match value {
            "replace" => ConflictResolution::Replace,
            "skip" => ConflictResolution::Skip,
            "auto-rename" => ConflictResolution::AutoRename,
            _ => ConflictResolution::AutoRename,
        }
    }
}

/// "Keep both" names like Windows: "name (2).ext", then "(3)" and so on.
fn get_unique_destination_path(destination: &Path, name: &str) -> std::path::PathBuf {
    unique_path_with_index(&destination.join(name), 2, name, None, None)
}

pub(crate) fn path_resolution_key(path: &Path) -> String {
    normalize_path(&path.to_string_lossy())
}

pub(crate) fn path_resolution_from_entries(
    entries: Vec<PathResolution>,
) -> HashMap<String, ConflictResolution> {
    entries
        .into_iter()
        .map(|entry| {
            (
                normalize_path(&entry.destination_path),
                ConflictResolution::from_str(&entry.resolution),
            )
        })
        .collect()
}

pub(crate) fn get_path_resolution(
    resolutions: &HashMap<String, ConflictResolution>,
    destination: &Path,
) -> ConflictResolution {
    resolutions
        .get(&path_resolution_key(destination))
        .copied()
        .unwrap_or(ConflictResolution::AutoRename)
}

fn join_relative(prefix: &str, name: &str) -> String {
    let normalized_name = name.replace('\\', "/");
    if prefix.is_empty() {
        normalized_name
    } else {
        format!("{}/{}", prefix.replace('\\', "/"), normalized_name)
    }
}

fn system_time_to_unix_ms(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis() as u64)
}

/// Two items that would end up under the same name. Their details are read afterwards.
struct ConflictPair {
    source: PathBuf,
    dest: PathBuf,
    relative_path: String,
    /// One side is a folder and the other is not.
    is_type_mismatch: bool,
    /// False when both are plain files in different folders, so neither path leads to the other.
    may_be_same_item: bool,
    source_details: Option<FileDetails>,
    dest_details: Option<FileDetails>,
}

/// Size and time of a file for the conflict dialog.
#[derive(Clone, Copy)]
struct FileDetails {
    size: u64,
    modified_ms: Option<u64>,
}

impl FileDetails {
    fn new(metadata: &fs::Metadata) -> Self {
        Self {
            size: metadata.len(),
            modified_ms: metadata.modified().ok().and_then(system_time_to_unix_ms),
        }
    }
}

impl ConflictPair {
    fn into_item(self) -> ConflictItem {
        let replace_removes_source =
            self.may_be_same_item && replace_would_remove_source(&self.source, &self.dest);
        // A file and a folder show no times, and only the file has a size.
        let is_dir = |path: &Path| self.is_type_mismatch && entry_kind(path) == EntryKind::Dir;
        let details = |path: &Path, listed: Option<FileDetails>| {
            if self.is_type_mismatch {
                let file = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
                return Some(FileDetails {
                    size: file.len(),
                    modified_ms: None,
                });
            }
            listed.or_else(|| Some(FileDetails::new(&fs::metadata(path).ok()?)))
        };
        let source = details(&self.source, self.source_details);
        let dest = details(&self.dest, self.dest_details);
        ConflictItem {
            source_path: self.source.to_string_lossy().to_string(),
            source_name: self
                .source
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
            source_is_dir: is_dir(&self.source),
            source_size: source.map(|details| details.size),
            source_modified_ms: source.and_then(|details| details.modified_ms),
            destination_path: self.dest.to_string_lossy().to_string(),
            destination_is_dir: is_dir(&self.dest),
            destination_size: dest.map(|details| details.size),
            destination_modified_ms: dest.and_then(|details| details.modified_ms),
            relative_path: self.relative_path,
            replace_removes_source,
        }
    }
}

impl ConflictItem {
    pub(crate) fn for_archive_entry(
        archive_path: &Path,
        relative_path: &Path,
        source_is_dir: bool,
        source_size: Option<u64>,
        destination_path: &Path,
    ) -> Self {
        let destination_metadata = fs::metadata(destination_path).ok();
        let destination_is_dir = entry_kind(destination_path) == EntryKind::Dir;

        ConflictItem {
            source_path: archive_path
                .join(relative_path)
                .to_string_lossy()
                .to_string(),
            source_name: relative_path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
            source_is_dir,
            source_size,
            source_modified_ms: None,
            destination_path: destination_path.to_string_lossy().to_string(),
            destination_is_dir,
            destination_size: destination_metadata
                .as_ref()
                .filter(|_| !destination_is_dir)
                .map(|metadata| metadata.len()),
            destination_modified_ms: destination_metadata
                .and_then(|metadata| metadata.modified().ok())
                .and_then(system_time_to_unix_ms),
            relative_path: normalize_path(&relative_path.to_string_lossy()),
            replace_removes_source: replace_would_remove_source(archive_path, destination_path),
        }
    }
}

/// What a listing says about an item.
#[derive(Clone, Copy)]
struct ListedItem {
    kind: EntryKind,
    is_link: bool,
    /// Size and time of a plain file in a network folder of the desktop, where reading them once
    /// more takes several round trips.
    details: Option<FileDetails>,
}

impl ListedItem {
    fn new(metadata: std::io::Result<fs::Metadata>, keep_details: bool) -> Self {
        match metadata {
            Err(_) => Self {
                kind: EntryKind::Missing,
                is_link: false,
                details: None,
            },
            Ok(metadata) => Self {
                kind: if metadata.is_dir() {
                    EntryKind::Dir
                } else {
                    EntryKind::Leaf
                },
                is_link: crate::folder_compare_copy::is_link(&metadata),
                details: (keep_details && metadata.is_file()).then(|| FileDetails::new(&metadata)),
            },
        }
    }

    fn read(path: &Path) -> Self {
        Self::new(fs::symlink_metadata(path), is_on_gvfs(path))
    }
}

/// Adds `source` and `dest` when both exist; two folders are merged, so their items are compared.
fn collect_conflicts(
    source: (PathBuf, ListedItem),
    dest: (PathBuf, ListedItem),
    relative_path: String,
    in_separate_folders: bool,
    out: &mut Vec<ConflictPair>,
) {
    let ((source, listed_source), (dest, listed_dest)) = (source, dest);
    match (listed_source.kind, listed_dest.kind) {
        (EntryKind::Missing, _) | (_, EntryKind::Missing) => {}
        (EntryKind::Dir, EntryKind::Dir) => {
            collect_merge_conflicts(&source, &dest, &relative_path, out)
        }
        (source_kind, dest_kind) => {
            let is_type_mismatch = source_kind != dest_kind;
            out.push(ConflictPair {
                source,
                dest,
                relative_path,
                is_type_mismatch,
                may_be_same_item: is_type_mismatch
                    || !in_separate_folders
                    || listed_source.is_link
                    || listed_dest.is_link,
                source_details: listed_source.details,
                dest_details: listed_dest.details,
            });
        }
    }
}

/// Whether the path is in a network folder that the desktop mounts.
fn is_on_gvfs(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    return crate::dir_reader::is_linux_gvfs_path(&path.to_string_lossy());
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}

/// Whether one listing of `folder` takes less time than looking up `items` names in it.
fn is_listing_faster(folder: &Path, items: usize) -> bool {
    // A network folder of the desktop needs several round trips for each name and brings the
    // details of all items with a listing, but always reads the whole folder for it.
    if is_on_gvfs(folder) {
        return items > 10;
    }
    // Windows opens each item for a lookup.
    cfg!(windows) && items > 32
}

fn collect_merge_conflicts(
    source: &Path,
    dest: &Path,
    relative_prefix: &str,
    out: &mut Vec<ConflictPair>,
) {
    let Ok(entries) = fs::read_dir(source) else {
        return;
    };
    let entries: Vec<fs::DirEntry> = entries.flatten().collect();
    let (source_on_gvfs, dest_on_gvfs) = (is_on_gvfs(source), is_on_gvfs(dest));
    // For a few items the listing of a large destination would take longer, so it also ends early.
    let mut dest_items: HashMap<OsString, ListedItem> = HashMap::new();
    if is_listing_faster(dest, entries.len()) {
        if let Ok(listed) = fs::read_dir(dest) {
            dest_items = listed
                .flatten()
                .take(entries.len() * 8)
                // An item that cannot be read here may still be found by its path.
                .filter_map(|entry| Some((entry.file_name(), listed_metadata(&entry).ok()?)))
                .map(|(name, metadata)| (name, ListedItem::new(Ok(metadata), dest_on_gvfs)))
                .collect();
        }
    }
    let in_separate_folders = matches!(
        (source.canonicalize(), dest.canonicalize()),
        (Ok(source_folder), Ok(dest_folder)) if source_folder != dest_folder
    );

    for entry in entries {
        let child_name = entry.file_name();
        let child_dest = dest.join(&child_name);
        // The disk decides whether a name in other case or a short name is the same item.
        let listed_dest = dest_items
            .get(&child_name)
            .copied()
            .unwrap_or_else(|| ListedItem::read(&child_dest));
        let relative_path = join_relative(relative_prefix, &child_name.to_string_lossy());
        collect_conflicts(
            (
                entry.path(),
                ListedItem::new(listed_metadata(&entry), source_on_gvfs),
            ),
            (child_dest, listed_dest),
            relative_path,
            in_separate_folders,
            out,
        );
    }
}

fn check_conflicts_sync(source_paths: Vec<String>, destination_path: String) -> Vec<ConflictItem> {
    let destination = Path::new(&destination_path);
    let mut conflicts = Vec::new();

    if !destination.is_dir() {
        return Vec::new();
    }

    for source_path_str in &source_paths {
        let source = Path::new(source_path_str);
        let Some(file_name) = source.file_name() else {
            continue;
        };
        let dest = destination.join(file_name);
        collect_conflicts(
            (source.to_path_buf(), ListedItem::read(source)),
            (dest.clone(), ListedItem::read(&dest)),
            file_name.to_string_lossy().replace('\\', "/"),
            false,
            &mut conflicts,
        );
    }

    const DETAIL_THREADS: usize = 8;
    if conflicts.len() > DETAIL_THREADS {
        if let Ok(threads) = disk_threads(DETAIL_THREADS) {
            return threads.install(|| {
                conflicts
                    .into_par_iter()
                    .map(ConflictPair::into_item)
                    .collect()
            });
        }
    }
    conflicts.into_iter().map(ConflictPair::into_item).collect()
}

#[tauri::command]
pub async fn check_conflicts(
    source_paths: Vec<String>,
    destination_path: String,
) -> Result<Vec<ConflictItem>, String> {
    tokio::task::spawn_blocking(move || check_conflicts_sync(source_paths, destination_path))
        .await
        .map_err(|_| "Conflict check task failed".to_string())
}

fn resolved_entry_path(path: &Path) -> Option<PathBuf> {
    let is_symlink = fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false);

    if !is_symlink {
        if let Ok(canonical_path) = path.canonicalize() {
            return Some(canonical_path);
        }
    }

    let parent = path.parent()?;
    let name = path.file_name()?;
    Some(parent.canonicalize().ok()?.join(name))
}

fn replace_would_remove_source(source: &Path, dest: &Path) -> bool {
    let (Some(source_entry), Some(dest_entry)) =
        (resolved_entry_path(source), resolved_entry_path(dest))
    else {
        return false;
    };

    if source_entry.starts_with(&dest_entry) {
        return true;
    }

    matches!(
        (source.canonicalize(), dest.canonicalize()),
        (Ok(source_target), Ok(dest_target)) if source_target == dest_target
    )
}

pub(crate) fn ensure_replace_keeps_source(source: &Path, dest: &Path) -> Result<(), String> {
    if replace_would_remove_source(source, dest) {
        return Err(format!(
            "Cannot replace {}: it is or contains the item being transferred",
            dest.display()
        ));
    }

    Ok(())
}

fn is_dir_empty(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut iterator| iterator.next().is_none())
        .unwrap_or(true)
}

fn resolve_existing_prefix(path: &Path) -> Option<PathBuf> {
    let mut existing_path = path;
    let mut missing_components = Vec::new();

    while !existing_path.exists() {
        missing_components.push(existing_path.file_name()?.to_os_string());
        existing_path = existing_path.parent()?;
    }

    let mut resolved_path = existing_path.canonicalize().ok()?;
    for component in missing_components.iter().rev() {
        resolved_path.push(component);
    }

    Some(resolved_path)
}

fn destination_is_inside_source_directory(source: &Path, dest: &Path) -> bool {
    if !source.is_dir() {
        return false;
    }

    let Ok(source_path) = source.canonicalize() else {
        return false;
    };

    let Some(dest_path) = resolve_existing_prefix(dest) else {
        return false;
    };

    dest_path != source_path && dest_path.starts_with(&source_path)
}

fn should_fallback_to_copy_delete(error: &std::io::Error, source: &Path, dest: &Path) -> bool {
    if destination_is_inside_source_directory(source, dest) {
        return false;
    }

    let other_volume = if cfg!(windows) { 17 } else { 18 };
    error.raw_os_error() == Some(other_volume)
}

/// Identity, size and modification time of an item. A different stamp means the item was
/// replaced or changed since the stamp was taken. No change time: unlinking one hard link of a
/// moved file changes it for the other names, though their content stays the same.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceStamp {
    identity: (u64, u64),
    size: u64,
    modified: i128,
}

#[cfg(unix)]
fn source_stamp(path: &Path) -> std::io::Result<SourceStamp> {
    current_metadata(path).map(stamp_of)
}

#[cfg(unix)]
fn stamp_of(metadata: fs::Metadata) -> SourceStamp {
    use std::os::unix::fs::MetadataExt;

    let nanos =
        |seconds: i64, nanoseconds: i64| seconds as i128 * 1_000_000_000 + nanoseconds as i128;
    SourceStamp {
        identity: (metadata.dev(), metadata.ino()),
        size: metadata.size(),
        modified: nanos(metadata.mtime(), metadata.mtime_nsec()),
    }
}

#[cfg(windows)]
fn source_stamp(path: &Path) -> std::io::Result<SourceStamp> {
    let wide = wide_path(path);
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if invalid_handle(handle) {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the struct only holds numbers, for which zeros are valid.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let read = if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    };
    unsafe { CloseHandle(handle) };
    let join = |high: u32, low: u32| ((high as u64) << 32) | low as u64;
    read.map(|()| SourceStamp {
        identity: (
            info.dwVolumeSerialNumber as u64,
            join(info.nFileIndexHigh, info.nFileIndexLow),
        ),
        size: join(info.nFileSizeHigh, info.nFileSizeLow),
        modified: join(
            info.ftLastWriteTime.dwHighDateTime,
            info.ftLastWriteTime.dwLowDateTime,
        ) as i128,
    })
}

/// Size and time of a copy. No identity: a name change or a full cache gives an item another one
/// on FAT and on network drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CopyStamp {
    pub(crate) size: u64,
    modified: SystemTime,
}

/// Really gone, not only out of reach.
fn is_missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// Whether every folder of a copy at `dest` is still a folder. A link in its place could lead back
/// to the source, which then would pass for its own copy.
fn has_real_folders(copied: &CopiedForMove, dest: &Path) -> bool {
    copied
        .folders
        .iter()
        .all(|folder| entry_kind(&below(dest, folder)) == EntryKind::Dir)
}

/// Fails for a folder, as only what is not a folder is copied or replaced in one piece.
pub(crate) fn copy_stamp(path: &Path) -> std::io::Result<CopyStamp> {
    current_metadata(path).and_then(copy_stamp_of)
}

fn copy_stamp_of(metadata: fs::Metadata) -> std::io::Result<CopyStamp> {
    if metadata.is_dir() {
        return Err(std::io::Error::other("it is a folder"));
    }
    Ok(CopyStamp {
        size: metadata.len(),
        modified: metadata.modified()?,
    })
}

/// The stamp of a file that is going to be replaced. One that may not be read, for which SSHFS
/// cannot ask the server, can still be replaced.
fn target_stamp(path: &Path) -> std::io::Result<CopyStamp> {
    match current_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            fs::symlink_metadata(path)
        }
        metadata => metadata,
    }
    .and_then(copy_stamp_of)
}

/// The stamp of what is at the place of a copy. Fails when that is another file, or the source
/// itself: a link that took the place of a folder on the way can lead back to it.
fn stamp_of_copy(copy: &Path, file: &CopiedFile) -> std::io::Result<CopyStamp> {
    #[cfg(unix)]
    let (stamp, identity) = {
        let metadata = current_metadata(copy)?;
        let identity = stamp_of(metadata.clone()).identity;
        (copy_stamp_of(metadata)?, identity)
    };
    #[cfg(windows)]
    let (stamp, identity) = (copy_stamp(copy)?, source_stamp(copy)?.identity);
    if identity == file.source.identity {
        return Err(std::io::Error::other("its place leads to the original"));
    }
    if file.number.is_some_and(|number| number != identity) {
        return Err(std::io::Error::other("another file took its place"));
    }
    Ok(stamp)
}

struct CopiedFile {
    path: PathBuf,
    source: SourceStamp,
    /// None for a link that arrived as the folder it points to, and for a copy that is not as it was
    /// written. Such a source is never deleted.
    copy: Option<CopyStamp>,
    /// Why the drive did not confirm the copy.
    unconfirmed: Option<String>,
    /// Device and number of the copy, on drives that never give a file another one.
    number: Option<(u64, u64)>,
}

/// Whether a file keeps its number here as long as it exists. FAT and network drives make them up.
#[cfg(target_os = "linux")]
pub(crate) fn keeps_file_numbers(path: &Path) -> bool {
    // ext, Btrfs, XFS, tmpfs, F2FS, ZFS and the NTFS driver of the kernel.
    const KEEPING: [i64; 7] = [
        0xEF53,
        0x9123_683E,
        0x5846_5342,
        0x0102_1994,
        0xF2F5_2010,
        0x2FC1_2FC1,
        0x7366_746E,
    ];
    let Ok(path) = cstring_path(path) else {
        return false;
    };
    // SAFETY: zeros are valid for this struct of numbers, and `path` is a C string.
    let mut details: libc::statfs = unsafe { std::mem::zeroed() };
    let known = unsafe { libc::statfs(path.as_ptr(), &mut details) } == 0;
    known && KEEPING.contains(&(details.f_type as i64))
}

#[cfg(windows)]
pub(crate) fn keeps_file_numbers(_path: &Path) -> bool {
    false
}

/// What a move to another volume copied: the sources go only once the copy is in place, and only
/// those that are still the item that was copied. Paths are relative to the moved item, so the
/// copy can be published under another name.
#[derive(Default)]
struct CopiedForMove {
    files: Vec<CopiedFile>,
    /// Folders, parents first.
    folders: Vec<PathBuf>,
    keeps_numbers: bool,
}

impl CopiedForMove {
    /// Takes the copy at `dest` back. Whatever this move did not make, or what was changed since,
    /// stays, and the result says so.
    fn remove_copies(&self, dest: &Path) -> Result<(), String> {
        if is_missing(dest) {
            return Ok(());
        }
        if !has_real_folders(self, dest) {
            return Err(format!(
                "{} was not removed: its folders were changed",
                dest.display()
            ));
        }
        let mut kept = None;
        let mut keep = |path: &Path, reason: String| {
            if !is_missing(path) {
                kept.get_or_insert(format!("{} was not removed: {reason}", path.display()));
            }
        };
        for file in &self.files {
            let path = below(dest, &file.path);
            // The folder that came through a link: its name was not shown to anybody yet.
            if file.copy.is_none() && entry_kind(&path) == EntryKind::Dir {
                if let Err(error) = remove_dir_or_file(&path) {
                    keep(&path, error);
                }
                continue;
            }
            match stamp_of_copy(&path, file) {
                Ok(stamp) if Some(stamp) == file.copy => {
                    if let Err(error) = retry_transient(|| remove_non_folder(&path)) {
                        keep(&path, error.to_string());
                    }
                }
                Ok(_) => keep(&path, "it changed after it was copied".to_string()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    // Without an answer from the drive nothing more can be decided here.
                    current_metadata(dest)
                        .map_err(|error| format!("{} was not removed: {error}", dest.display()))?;
                    keep(&path, error.to_string());
                }
            }
        }
        for folder in self.folders.iter().rev() {
            let path = below(dest, folder);
            // Fails when something else is in the folder; that stays.
            if let Err(error) = fs::remove_dir(&path) {
                keep(&path, error.to_string());
            }
        }
        // For example a partial file on a drive that takes no changes any more.
        if kept.is_none() && !is_missing(dest) {
            kept = Some(format!("{} was not removed", dest.display()));
        }
        kept.map_or(Ok(()), Err)
    }
}

/// An item that was copied to its target. Its source waits until the drive has the copy.
struct Arrived {
    copied: CopiedForMove,
    source: PathBuf,
    dest: PathBuf,
    /// Number of the selected item that it belongs to.
    item: usize,
}

/// Longest time that copies wait for the drive together, so a move that is cut off has not much
/// left in both places.
const SYNC_INTERVAL: Duration = Duration::from_secs(1);

/// What a move did so far.
#[derive(Default)]
struct Moves {
    /// Every item moved on the way, so a move that stops halfway still reports what it moved.
    paths: Vec<MovedPathPair>,
    /// Items that a finished, failed or cancelled move left behind.
    warnings: Vec<String>,
    /// Number of the selected item that is moved now.
    item: usize,
    /// One wait for the drive serves all of them; one per small file would take minutes.
    arrived: Vec<Arrived>,
    waiting_since: Option<std::time::Instant>,
    /// Merged folders with their targets, the inner ones first, and what to report once they are
    /// gone.
    merged_folders: Vec<(PathBuf, PathBuf, Option<MovedPathPair>)>,
    /// What went wrong after an item had arrived.
    errors: Vec<(usize, String)>,
    drives: WrittenDrives,
}

impl Moves {
    fn wait_for_drive(&mut self, copied: CopiedForMove, source: &Path, dest: &Path) {
        self.arrived.push(Arrived {
            copied,
            source: source.to_path_buf(),
            dest: dest.to_path_buf(),
            item: self.item,
        });
        let since = *self
            .waiting_since
            .get_or_insert_with(std::time::Instant::now);
        if since.elapsed() >= SYNC_INTERVAL {
            self.finish();
        }
    }

    /// Makes sure that the copies are on the drive, then deletes their sources. What was moved goes
    /// to `paths`: the whole item, or after an error or a cancel the files that are moved already.
    fn finish(&mut self) {
        self.waiting_since = None;
        let arrived = std::mem::take(&mut self.arrived);
        let on_drive = if arrived.is_empty() {
            Ok(Unconfirmed::new())
        } else {
            self.drives.sync(&written_files(&arrived))
        };
        let mut in_both_places: Vec<PathBuf> = Vec::new();
        for Arrived {
            mut copied,
            source,
            dest,
            item,
        } in arrived
        {
            let mut deleted = Vec::new();
            let finished = match &on_drive {
                Ok(unconfirmed) => {
                    if !unconfirmed.is_empty() {
                        for file in &mut copied.files {
                            file.unconfirmed = unconfirmed.get(&below(&dest, &file.path)).cloned();
                        }
                    }
                    delete_moved_sources(&copied, &source, &dest, &mut deleted)
                }
                Err(error) if is_cancelled_io_error(error) => Err(CANCELLED_MESSAGE.to_string()),
                Err(error) => Err(format!(
                    "{} was kept, as the drive did not confirm its copy: {error}",
                    source.display()
                )),
            };
            match finished {
                Ok(()) => self.paths.push(moved_path_pair(&source, &dest)),
                Err(error) => {
                    self.paths.append(&mut deleted);
                    if error == CANCELLED_MESSAGE {
                        in_both_places.push(source);
                    }
                    self.errors.push((item, error));
                }
            }
        }
        if let Some(first) = in_both_places.first() {
            let others = match in_both_places.len() - 1 {
                0 => String::new(),
                others => format!(" and {others} more"),
            };
            self.warnings.push(format!(
                "Copied, but not or not completely removed from the old place: {}{others}",
                first.display()
            ));
        }
        for (folder, target, pair) in std::mem::take(&mut self.merged_folders) {
            if !is_dir_empty(&folder) || entry_kind(&target) != EntryKind::Dir {
                continue;
            }
            match fs::remove_dir(&folder) {
                Ok(()) => self.paths.extend(pair),
                Err(error) => {
                    let error = format!("{}: {error}", folder.display());
                    self.errors.push((self.item, error));
                }
            }
        }
    }
}

/// Files that a drive did not confirm, and why.
pub(crate) type Unconfirmed = HashMap<PathBuf, String>;

/// The files that must be on the drive before their sources go.
fn written_files(arrived: &[Arrived]) -> Vec<PathBuf> {
    let of_item = |item: &Arrived| -> Vec<PathBuf> {
        let copies = item.copied.files.iter().filter(|file| file.copy.is_some());
        copies.map(|file| below(&item.dest, &file.path)).collect()
    };
    arrived.iter().flat_map(of_item).collect()
}

/// The drives that a move writes to.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub(crate) struct WrittenDrives {
    /// Device number, and a folder on it that was opened before the first copy: the system then
    /// also tells about write errors from before the wait. None when the folder cannot be opened.
    drives: Vec<(u64, Option<fs::File>)>,
    /// How long to wait for a drive. Without it a wait ends only with a cancel.
    patience: Option<Duration>,
}

#[cfg(target_os = "linux")]
impl WrittenDrives {
    /// Call before the first copy into `folder`.
    pub(crate) fn add(&mut self, folder: &Path) -> std::io::Result<()> {
        use std::os::unix::fs::MetadataExt;

        let device = fs::metadata(folder)?.dev();
        if !self.drives.iter().any(|(known, _)| *known == device) {
            let folder = open_on_device(folder, device, libc::O_DIRECTORY);
            self.drives.push((device, folder));
        }
        Ok(())
    }

    fn give_up_after(&mut self, patience: Duration) {
        self.patience = Some(patience);
    }

    /// Waits until everything written so far is on the drives. Network folders of the desktop and
    /// SSHFS have nothing to wait for: they send the content before a file is closed.
    pub(crate) fn sync(&self, written: &[PathBuf]) -> std::io::Result<Unconfirmed> {
        use std::os::fd::AsRawFd;

        #[cfg(test)]
        if let Some(error) = SYNC_ERROR.take() {
            return Err(std::io::Error::from_raw_os_error(error));
        }
        // A slow stick can need minutes, and the system has no way to stop that. So a thread waits,
        // and a cancel leaves it behind.
        let sync = |file: &fs::File| {
            let file = file.try_clone()?;
            let started = std::time::Instant::now();
            let (done, result) = std::sync::mpsc::channel();
            std::thread::Builder::new().spawn(move || {
                // SAFETY: the file is open.
                let synced = if unsafe { libc::syncfs(file.as_raw_fd()) } == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                };
                let _ = done.send(synced);
            })?;
            loop {
                match result.recv_timeout(Duration::from_millis(100)) {
                    Ok(synced) => return synced,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) if is_cancel_requested() => {
                        return Err(cancelled_io_error());
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if self.patience.is_some_and(|it| started.elapsed() > it) {
                            return Err(std::io::Error::other("it still writes"));
                        }
                    }
                    Err(error) => return Err(std::io::Error::other(error)),
                }
            }
        };
        for (device, folder) in &self.drives {
            match folder {
                Some(folder) => sync(folder)?,
                None => {
                    // Any file on the drive will do. Never through a link or into a pipe.
                    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK;
                    let file = written
                        .iter()
                        .find_map(|path| open_on_device(path, *device, flags));
                    let error = "its folder cannot be opened";
                    sync(&file.ok_or_else(|| std::io::Error::other(error))?)?;
                }
            }
        }
        Ok(Unconfirmed::new())
    }
}

/// Opens a file or folder, if it is on this device.
#[cfg(target_os = "linux")]
fn open_on_device(path: &Path, device: u64, flags: i32) -> Option<fs::File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let mut options = fs::OpenOptions::new();
    let file = options.read(true).custom_flags(flags).open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let fits = metadata.dev() == device && (metadata.is_file() || metadata.is_dir());
    fits.then_some(file)
}

#[cfg(windows)]
#[derive(Default)]
pub(crate) struct WrittenDrives;

#[cfg(windows)]
impl WrittenDrives {
    pub(crate) fn add(&mut self, _folder: &Path) -> std::io::Result<()> {
        Ok(())
    }

    fn give_up_after(&mut self, _patience: Duration) {}

    /// Windows flushes a whole drive only for administrators, so each file is flushed. A read-only
    /// file cannot be opened for that and is left to the system.
    pub(crate) fn sync(&self, written: &[PathBuf]) -> std::io::Result<Unconfirmed> {
        #[cfg(test)]
        if let Some(error) = SYNC_ERROR.take() {
            return Err(std::io::Error::from_raw_os_error(error));
        }
        let flush = |path: &PathBuf| {
            let metadata = fs::symlink_metadata(path)?;
            if !metadata.is_file() || metadata.permissions().readonly() {
                return Ok(());
            }
            retry_transient(|| fs::OpenOptions::new().write(true).open(path)?.sync_all())
        };
        let error_of = |path: &PathBuf| Some((path.clone(), flush(path).err()?.to_string()));
        Ok(disk_threads(COPY_THREADS)
            .map_err(std::io::Error::other)?
            .install(|| written.par_iter().filter_map(error_of).collect()))
    }
}

/// A move that has arrived at its target. A renamed source is gone; a copied one is still there.
enum StagedMove {
    Renamed,
    Copied(CopiedForMove),
}

/// `root` itself for the empty path, which `join` would give a trailing separator.
fn below(root: &Path, relative: &Path) -> PathBuf {
    if relative.as_os_str().is_empty() {
        root.to_path_buf()
    } else {
        root.join(relative)
    }
}

fn copy_for_move(source: &Path, dest: &Path, copied: &mut CopiedForMove) -> Result<(), String> {
    copy_for_move_below(source, dest, Path::new(""), copied)
}

fn copy_for_move_below(
    source_root: &Path,
    dest_root: &Path,
    relative: &Path,
    copied: &mut CopiedForMove,
) -> Result<(), String> {
    check_cancel()?;
    let (source, dest) = (below(source_root, relative), below(dest_root, relative));
    if entry_kind(&source) != EntryKind::Dir {
        let stamp = source_stamp(&source)
            .map_err(|error| format!("{} cannot be checked: {}", source.display(), error))?;
        // A failed copy removes its own partial file; what is at `dest` then may belong to
        // someone else, so only a finished copy counts as made here.
        let written = copy_leaf_counted(&source, &dest)?;
        let copied_bytes = written.map(|written| written.bytes);
        let is_folder = copied_bytes.is_none() && entry_kind(&dest) == EntryKind::Dir;
        let copy = if is_folder {
            None
        } else {
            let copy = copy_stamp(&dest).map_err(|error| {
                let _ = remove_non_folder(&dest);
                format!("{}: {}", dest.display(), error)
            })?;
            // Another size means that somebody wrote to it, so it is not taken back either.
            Some(copy).filter(|copy| copied_bytes.is_none_or(|bytes| bytes == copy.size))
        };
        let is_complete = is_folder || copy.is_some();
        copied.files.push(CopiedFile {
            path: relative.to_path_buf(),
            source: stamp.clone(),
            copy,
            unconfirmed: None,
            number: written
                .and_then(|written| written.number)
                .filter(|_| copied.keeps_numbers),
        });
        let now = source_stamp(&source)
            .map_err(|error| format!("{} cannot be checked: {}", source.display(), error))?;
        if now != stamp {
            return Err(format!(
                "{} changed while it was moved, so it was not moved",
                source.display()
            ));
        }
        if !is_complete || copied_bytes.is_some_and(|bytes| bytes != stamp.size) {
            return Err(format!(
                "{} was not copied completely, so it was not moved",
                source.display()
            ));
        }
        return Ok(());
    }

    fs::create_dir(&dest).map_err(|error| format!("{}: {}", dest.display(), error))?;
    copied.folders.push(relative.to_path_buf());
    for entry in
        fs::read_dir(&source).map_err(|error| format!("{}: {}", source.display(), error))?
    {
        let entry = entry.map_err(|error| format!("{}: {}", source.display(), error))?;
        copy_for_move_below(
            source_root,
            dest_root,
            &relative.join(entry.file_name()),
            copied,
        )?;
    }
    Ok(())
}

/// Moves an item on the same drive. False when `dest` is on another one.
fn rename_on_drive(source: &Path, dest: &Path) -> Result<bool, String> {
    start_progress_item(source);
    // A pause can end with a cancel; the rename must not run then.
    check_cancel()?;

    match rename_exclusive(source, dest) {
        Ok(()) => {
            finish_progress_item();
            Ok(true)
        }
        Err(error) if should_fallback_to_copy_delete(&error, source, dest) => Ok(false),
        Err(error) => Err(format!("{}: {}", dest.display(), error)),
    }
}

/// Copies an item to `temporary` on another drive. The source stays for now. A failed copy is
/// removed again, except for what someone else put there, which goes to the warnings.
fn copy_to_drive(
    source: &Path,
    temporary: &Path,
    moves: &mut Moves,
) -> Result<CopiedForMove, String> {
    moves
        .drives
        .add(temporary.parent().unwrap_or(temporary))
        .map_err(|error| format!("{}: {}", temporary.display(), error))?;
    let mut copied = CopiedForMove {
        keeps_numbers: keeps_file_numbers(temporary.parent().unwrap_or(temporary)),
        ..Default::default()
    };
    match copy_for_move(source, temporary, &mut copied) {
        Ok(()) => Ok(copied),
        Err(error) => {
            // Nothing was deleted yet, so the partial copy is all that goes.
            moves.warnings.extend(copied.remove_copies(temporary).err());
            Err(error)
        }
    }
}

/// Brings one item to the hidden name `temporary`: a rename on the same drive, else a full copy.
fn stage_move(source: &Path, temporary: &Path, moves: &mut Moves) -> Result<StagedMove, String> {
    if rename_on_drive(source, temporary)? {
        return Ok(StagedMove::Renamed);
    }
    copy_to_drive(source, temporary, moves).map(StagedMove::Copied)
}

#[cfg(test)]
thread_local! {
    /// Error numbers that the next close of a copied file and the next wait for the drive report.
    pub(crate) static CLOSE_ERROR: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
    pub(crate) static SYNC_ERROR: std::cell::Cell<Option<i32>> = const { std::cell::Cell::new(None) };
    /// Runs right before a source is deleted, where another program can come in between.
    static BEFORE_DELETE: std::cell::RefCell<Option<fn(&Path)>> = const { std::cell::RefCell::new(None) };
}

/// Deletes one source, if its copy is the one that was made and the source is what was copied.
fn delete_moved_source(file: &CopiedFile, source: &Path, copy: &Path) -> Result<(), String> {
    let Some(made) = file.copy else {
        return Err("the link was copied with its content, so it was kept".to_string());
    };
    if let Some(error) = &file.unconfirmed {
        return Err(format!(
            "the drive did not confirm its copy, so it was kept: {error}"
        ));
    }
    #[cfg(test)]
    let mut before_delete = BEFORE_DELETE.take();
    // Checked again before every try, as a scanner on Windows can hold the file for a while.
    retry_transient(|| {
        let found = stamp_of_copy(copy, file).map_err(|error| {
            let reason = format!("its copy cannot be checked, so it was kept: {error}");
            std::io::Error::other(reason)
        })?;
        if found != made {
            let reason = "its copy changed, so it was kept";
            return Err(std::io::Error::other(reason));
        }
        let now = source_stamp(source).map_err(|error| {
            let reason = format!("it cannot be checked, so it was kept in both places: {error}");
            std::io::Error::other(reason)
        })?;
        if now != file.source {
            let reason = "it changed after it was copied, so it was kept in both places";
            return Err(std::io::Error::other(reason));
        }
        #[cfg(test)]
        if let Some(action) = before_delete.take() {
            action(source);
        }
        remove_non_folder(source)
    })
    .map_err(|error| error.to_string())
}

/// Deletes the sources of a copied move, published at `dest`, that did not change since they
/// were copied. Each file whose source is gone goes to `deleted`, as it is moved even when the
/// rest is not. After any error the source folders stay, so an undo finds them.
fn delete_moved_sources(
    copied: &CopiedForMove,
    source: &Path,
    dest: &Path,
    deleted: &mut Vec<MovedPathPair>,
) -> Result<(), String> {
    if !has_real_folders(copied, dest) {
        return Err(format!(
            "{} was kept, as the folders of its copy were changed",
            source.display()
        ));
    }
    let mut first_error = None;
    for file in &copied.files {
        check_cancel()?;
        let (path, copy) = (below(source, &file.path), below(dest, &file.path));
        let removed = delete_moved_source(file, &path, &copy);
        match removed {
            Ok(()) => deleted.push(moved_path_pair(&path, &copy)),
            Err(error) => {
                first_error.get_or_insert(format!("{}: {}", path.display(), error));
            }
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    let mut removed = Vec::new();
    for folder in copied.folders.iter().rev() {
        let folder = below(source, folder);
        let permissions = fs::metadata(&folder).map(|metadata| metadata.permissions());
        // Fails when something appeared in the folder meanwhile; that stays.
        let result = check_cancel().and_then(|()| {
            fs::remove_dir(&folder).map_err(|error| format!("{}: {}", folder.display(), error))
        });
        if let Err(error) = result {
            for (folder, permissions) in removed.into_iter().rev() {
                if let (Ok(()), Ok(permissions)) = (fs::create_dir(&folder), permissions) {
                    let _ = fs::set_permissions(&folder, permissions);
                }
            }
            return Err(error);
        }
        removed.push((folder, permissions));
    }
    Ok(())
}

/// A renamed item is moved; the source of a copied one goes when the drive has the copy.
fn finish_move(staged: StagedMove, source: &Path, dest: &Path, moves: &mut Moves) {
    match staged {
        StagedMove::Renamed => moves.paths.push(moved_path_pair(source, dest)),
        StagedMove::Copied(copied) => moves.wait_for_drive(copied, source, dest),
    }
}

/// Moves one item and never replaces what is at `dest`. On another drive it copies first, under a
/// hidden name so nobody works in a half copy, and deletes from the source only what was copied and
/// did not change meanwhile.
fn move_entry(source: &Path, dest: &Path, moves: &mut Moves) -> Result<(), String> {
    if rename_on_drive(source, dest)? {
        finish_move(StagedMove::Renamed, source, dest, moves);
        return Ok(());
    }
    let temporary = free_sibling_path(dest)?;
    let staged = StagedMove::Copied(copy_to_drive(source, &temporary, moves)?);
    let hidden = hide_temporary(&temporary);
    let published = check_cancel().and_then(|()| {
        rename_copy(&temporary, dest).map_err(|error| copy_error_message(dest, &error))
    });
    if let Err(error) = published {
        return Err(take_back(staged, source, &temporary, hidden, error, moves));
    }
    unhide(dest, hidden);
    finish_move(staged, source, dest, moves);
    Ok(())
}

/// Replace only swaps like with like; a file never replaces a folder or the other way round.
fn ensure_replace_allowed(source: &Path, dest: &Path) -> Result<(), String> {
    if (entry_kind(source) == EntryKind::Dir) != (entry_kind(dest) == EntryKind::Dir) {
        return Err(format!(
            "Cannot replace {}: a file and a folder cannot replace each other",
            dest.display()
        ));
    }
    ensure_replace_keeps_source(source, dest)
}

thread_local! {
    /// The files that a job is going to replace, as they were when it began: their turn can come
    /// much later. None for one that could not be checked then.
    static AGREED_TARGETS: std::cell::RefCell<HashMap<String, Option<CopyStamp>>> = Default::default();
}

fn note_agreed_targets(targets: impl IntoIterator<Item = PathBuf>) {
    let stamps = targets
        .into_iter()
        .map(|target| (path_resolution_key(&target), target_stamp(&target).ok()));
    AGREED_TARGETS.set(stamps.collect());
}

/// The targets that a job may replace.
fn agreed_targets(
    sources: &[String],
    destination: &Path,
    legacy: Option<ConflictResolution>,
    resolutions: Option<&HashMap<String, ConflictResolution>>,
) -> Vec<PathBuf> {
    if let Some(resolutions) = resolutions {
        return resolutions
            .iter()
            .filter(|(_, resolution)| **resolution == ConflictResolution::Replace)
            .map(|(path, _)| PathBuf::from(path))
            .collect();
    }
    if legacy != Some(ConflictResolution::Replace) {
        return Vec::new();
    }
    let names = sources
        .iter()
        .filter_map(|path| Path::new(path).file_name());
    names.map(|name| destination.join(name)).collect()
}

/// The file that a transfer is going to replace, None for a folder.
fn replaced_stamp(dest: &Path, folder: bool) -> Result<Option<CopyStamp>, String> {
    // Taken out, as a second source with the same name replaces what the first one brought.
    let agreed =
        AGREED_TARGETS.with_borrow_mut(|targets| targets.remove(&path_resolution_key(dest)));
    if folder || !path_entry_exists(dest) {
        return Ok(None);
    }
    if let Some(agreed) = agreed {
        return agreed.map(Some).ok_or_else(|| {
            format!(
                "{}: it could not be checked when the transfer began, so it was not replaced",
                dest.display()
            )
        });
    }
    target_stamp(dest)
        .map(Some)
        .map_err(|error| format!("{}: {}", dest.display(), error))
}

fn free_sibling_path(dest: &Path) -> Result<PathBuf, String> {
    let parent = dest.parent().ok_or("No parent directory")?;
    (0..100)
        .map(|attempt| temporary_rename_candidate(parent, attempt))
        .find(|candidate| !path_entry_exists(candidate))
        .ok_or_else(|| format!("No free temporary name in {}", parent.display()))
}

/// Hides a temporary name in Explorer. Returns whether it was hidden here, so the attribute can
/// be taken off again once the item has its real name.
fn hide_temporary(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let wide = wide_path(path);
        let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
        attributes != INVALID_FILE_ATTRIBUTES
            && attributes & FILE_ATTRIBUTE_HIDDEN == 0
            && unsafe { SetFileAttributesW(wide.as_ptr(), attributes | FILE_ATTRIBUTE_HIDDEN) } != 0
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

fn unhide(path: &Path, hidden_here: bool) {
    #[cfg(windows)]
    if hidden_here {
        let wide = wide_path(path);
        let attributes = unsafe { GetFileAttributesW(wide.as_ptr()) };
        if attributes != INVALID_FILE_ATTRIBUTES {
            unsafe { SetFileAttributesW(wide.as_ptr(), attributes & !FILE_ATTRIBUTE_HIDDEN) };
        }
    }
    #[cfg(not(windows))]
    let _ = (path, hidden_here);
}

/// Windows refuses some file actions for a moment while a scanner or indexer has the file open.
fn retry_transient<T>(mut action: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    #[cfg(windows)]
    {
        let mut attempt = 0u64;
        loop {
            match action() {
                Err(error) if attempt < 5 && matches!(error.raw_os_error(), Some(5 | 32 | 33)) => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(20 * attempt));
                }
                result => return result,
            }
        }
    }
    #[cfg(not(windows))]
    {
        action()
    }
}

/// Gives a finished copy its name. Windows refuses to rename a folder while a scanner reads one of
/// its new files, so this waits up to four seconds.
fn rename_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    for attempt in 1..20 {
        match retry_transient(|| rename_exclusive(from, to)) {
            Err(error) if matches!(error.raw_os_error(), Some(5 | 32 | 33)) => {
                if check_cancel().is_err() {
                    return Err(cancelled_io_error());
                }
                std::thread::sleep(Duration::from_millis(10 * attempt));
            }
            result => return result,
        }
    }
    rename_exclusive(from, to)
}

/// Renames a file over another file in one step, so `dest` is never missing. `old` is the file as
/// it was when the transfer began.
fn replace_file(from: &Path, dest: &Path, old: Option<CopyStamp>) -> std::io::Result<()> {
    let check = || {
        if target_stamp(dest).map(Some)? == old {
            return Ok(());
        }
        Err(std::io::Error::other(
            "it changed meanwhile, so it was not replaced",
        ))
    };
    #[cfg(windows)]
    {
        let (from_wide, dest_wide) = (wide_path(from), wide_path(dest));
        retry_transient(|| {
            check()?;
            let moved = unsafe {
                MoveFileExW(
                    from_wide.as_ptr(),
                    dest_wide.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING,
                )
            };
            if moved == 0 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        })
    }
    #[cfg(not(windows))]
    {
        check()?;
        fs::rename(from, dest)
    }
}

/// Puts a finished temporary item in place of `dest`. `dest` must still be the kind the user
/// agreed to replace, and the old item goes only once the new one is in place. `Ok(Some(..))`
/// means the new item is in place, but the old one could not be removed and is still there.
/// `old` is the file as it was when the transfer began; one that was edited since is kept.
fn publish_replacement(
    temporary: &Path,
    dest: &Path,
    folder: bool,
    old: Option<CopyStamp>,
) -> Result<Option<String>, String> {
    let at_dest = |error: &dyn std::fmt::Display| format!("{}: {}", dest.display(), error);
    match entry_kind(dest) {
        EntryKind::Missing => {
            return rename_copy(temporary, dest)
                .map(|()| None)
                .map_err(|e| at_dest(&e))
        }
        EntryKind::Leaf if !folder => {
            return replace_file(temporary, dest, old)
                .map(|()| None)
                .map_err(|e| at_dest(&e));
        }
        EntryKind::Dir if folder => {}
        _ => {
            return Err(at_dest(
                &"it is no longer the kind of item that was to be replaced",
            ))
        }
    }

    let aside = free_sibling_path(dest)?;
    rename_exclusive(dest, &aside).map_err(|error| at_dest(&error))?;
    let hidden = hide_temporary(&aside);
    if let Err(error) = rename_copy(temporary, dest) {
        return Err(match rename_exclusive(&aside, dest) {
            Ok(()) => {
                unhide(dest, hidden);
                at_dest(&error)
            }
            Err(_) => {
                unhide(&aside, hidden);
                format!(
                    "{}: {error}. The old item is at {}",
                    dest.display(),
                    aside.display()
                )
            }
        });
    }
    Ok(remove_dir_or_file(&aside).err().map(|error| {
        unhide(&aside, hidden);
        format!(
            "{}: the replaced item could not be removed and is at {}: {error}",
            dest.display(),
            aside.display()
        )
    }))
}

/// Copies next to `dest` first and swaps the copy in only when it is complete, so a cancel or
/// an error leaves the old item as it was. An old item that stayed goes to `warnings`.
fn copy_replacing(source: &Path, dest: &Path, warnings: &mut Vec<String>) -> Result<(), String> {
    ensure_replace_allowed(source, dest)?;
    let folder = entry_kind(source) == EntryKind::Dir;
    let old = replaced_stamp(dest, folder)?;
    let temporary = free_sibling_path(dest)?;
    let copied = if folder {
        copy_dir_recursive(source, &temporary)
    } else {
        copy_leaf(source, &temporary)
    };
    // Also for a link that the target drive cannot hold: it arrives as the folder it points to.
    let made_folder = entry_kind(&temporary) == EntryKind::Dir;
    let mut hidden = false;
    let published = copied.and_then(|()| {
        hidden = hide_temporary(&temporary);
        check_cancel()?;
        check_compared(source, dest.parent().unwrap_or(dest)).unwrap_or(Ok(()))?;
        publish_replacement(&temporary, dest, folder, old)
    });
    match published {
        Ok(leftover) => {
            unhide(dest, hidden);
            warnings.extend(leftover);
            Ok(())
        }
        Err(error)
            if error != CANCELLED_MESSAGE
                && verified_entries().is_some()
                && path_entry_exists(&temporary) =>
        {
            unhide(&temporary, hidden);
            Err(format!(
                "{error}. Replacement for {} is at {}",
                dest.display(),
                temporary.display()
            ))
        }
        Err(error) => {
            // The source is still there, so the temporary copy is not needed.
            let _ = if made_folder {
                remove_dir_or_file(&temporary)
            } else {
                remove_non_folder(&temporary).map_err(|error| error.to_string())
            };
            Err(error)
        }
    }
}

/// Takes a staged move back after it could not be put in place.
fn unstage_move(
    staged: StagedMove,
    source: &Path,
    temporary: &Path,
    hidden: bool,
) -> Result<(), String> {
    match staged {
        // The source is still there.
        StagedMove::Copied(copied) => copied.remove_copies(temporary),
        StagedMove::Renamed => rename_exclusive(temporary, source)
            .map(|()| unhide(source, hidden))
            .map_err(|error| {
                unhide(temporary, hidden);
                format!("{error}. The moved item is at {}", temporary.display())
            }),
    }
}

/// Like `copy_replacing`: the item arrives under a free name and replaces `dest` at the end. On
/// another volume the source stays until the new item is in place.
fn move_replacing(source: &Path, dest: &Path, moves: &mut Moves) -> Result<(), String> {
    ensure_replace_allowed(source, dest)?;
    let folder = entry_kind(source) == EntryKind::Dir;
    let old = replaced_stamp(dest, folder)?;
    let temporary = free_sibling_path(dest)?;
    let staged = stage_move(source, &temporary, moves)?;
    let hidden = hide_temporary(&temporary);
    match check_cancel().and_then(|()| publish_replacement(&temporary, dest, folder, old)) {
        Ok(leftover) => {
            unhide(dest, hidden);
            moves.warnings.extend(leftover);
            finish_move(staged, source, dest, moves);
            Ok(())
        }
        Err(error) => Err(take_back(staged, source, &temporary, hidden, error, moves)),
    }
}

/// Undoes a staged move after `error` and returns the error. What could not be undone goes to the
/// warnings, which are also shown after a cancel.
fn take_back(
    staged: StagedMove,
    source: &Path,
    temporary: &Path,
    hidden: bool,
    error: String,
    moves: &mut Moves,
) -> String {
    let undone = unstage_move(staged, source, temporary, hidden);
    moves.warnings.extend(undone.err());
    error
}

fn moved_path_pair(from: &Path, to: &Path) -> MovedPathPair {
    MovedPathPair {
        from: normalize_path(&from.to_string_lossy()),
        to: normalize_path(&to.to_string_lossy()),
    }
}

/// What a merge reports besides errors: skipped items and old items a replace left behind.
#[derive(Default)]
struct MergeTally {
    skipped: u32,
    warnings: Vec<String>,
}

fn copy_merge_children(
    source: &Path,
    dest: &Path,
    resolutions: &HashMap<String, ConflictResolution>,
    tally: &mut MergeTally,
) -> Result<(), String> {
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        check_cancel()?;
        let entry = entry.map_err(|error| error.to_string())?;
        let source_path = entry.path();
        let file_name = source_path.file_name().ok_or("Invalid file name")?;
        copy_merge(&source_path, &dest.join(file_name), resolutions, tally)?;
    }
    Ok(())
}

pub(crate) fn unique_sibling_path(dest: &Path) -> Result<PathBuf, String> {
    let parent = dest.parent().ok_or("No parent directory")?;
    let name = dest.file_name().ok_or("Invalid destination file name")?;
    Ok(get_unique_destination_path(
        parent,
        name.to_string_lossy().as_ref(),
    ))
}

/// The new path of a merge copy that adds an item (no conflict, or a file kept as both).
/// Such a copy is a plain copy that is reported and can be undone.
fn new_copy_target(
    source: &Path,
    dest: &Path,
    resolutions: &HashMap<String, ConflictResolution>,
) -> Option<PathBuf> {
    match entry_kind(dest) {
        EntryKind::Missing => Some(dest.to_path_buf()),
        _ if entry_kind(source) == EntryKind::Leaf
            && get_path_resolution(resolutions, dest) == ConflictResolution::AutoRename =>
        {
            unique_sibling_path(dest).ok()
        }
        _ => None,
    }
}

fn copy_merge(
    source: &Path,
    dest: &Path,
    resolutions: &HashMap<String, ConflictResolution>,
    tally: &mut MergeTally,
) -> Result<(), String> {
    let source_kind = entry_kind(source);

    if source_kind == EntryKind::Missing {
        return Err(format!("Source path does not exist: {}", source.display()));
    }

    if normalize_path(&source.to_string_lossy()) == normalize_path(&dest.to_string_lossy()) {
        if source_kind == EntryKind::Leaf {
            return match get_path_resolution(resolutions, dest) {
                ConflictResolution::Skip => {
                    tally.skipped += 1;
                    Ok(())
                }
                ConflictResolution::Replace => {
                    if verified_entries().is_some() {
                        tally.skipped += 1;
                    }
                    Ok(())
                }
                ConflictResolution::AutoRename => copy_leaf(source, &unique_sibling_path(dest)?),
            };
        }

        let child_paths: Vec<PathBuf> = fs::read_dir(source)
            .map_err(|error| error.to_string())?
            .map(|entry| entry.map(|dir_entry| dir_entry.path()))
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string())?;

        for source_path in child_paths {
            copy_merge(&source_path, &source_path, resolutions, tally)?;
        }

        return Ok(());
    }

    match (source_kind, entry_kind(dest)) {
        (EntryKind::Leaf, EntryKind::Missing) => {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            copy_leaf(source, dest)
        }
        (_, EntryKind::Missing) => {
            fs::create_dir_all(dest).map_err(|error| error.to_string())?;
            verify_entry(source, dest, CopiedKind::Directory)?;
            copy_merge_children(source, dest, resolutions, tally)
        }
        (EntryKind::Leaf, _) => match get_path_resolution(resolutions, dest) {
            ConflictResolution::Skip => {
                tally.skipped += 1;
                Ok(())
            }
            ConflictResolution::Replace => copy_replacing(source, dest, &mut tally.warnings),
            ConflictResolution::AutoRename => copy_leaf(source, &unique_sibling_path(dest)?),
        },
        (_, EntryKind::Leaf) => match get_path_resolution(resolutions, dest) {
            ConflictResolution::Skip => {
                tally.skipped += 1;
                Ok(())
            }
            ConflictResolution::Replace => ensure_replace_allowed(source, dest),
            ConflictResolution::AutoRename => {
                let unique_dest = unique_sibling_path(dest)?;
                fs::create_dir_all(&unique_dest).map_err(|error| error.to_string())?;
                verify_entry(source, &unique_dest, CopiedKind::Directory)?;
                copy_merge_children(source, &unique_dest, resolutions, tally)
            }
        },
        _ => copy_merge_children(source, dest, resolutions, tally),
    }
}

fn move_merge_children(
    source: &Path,
    dest: &Path,
    resolutions: &HashMap<String, ConflictResolution>,
    skipped: &mut u32,
    moves: &mut Moves,
) -> Result<(), String> {
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        check_cancel()?;
        let entry = entry.map_err(|error| error.to_string())?;
        let source_path = entry.path();
        let file_name = source_path.file_name().ok_or("Invalid file name")?;
        move_merge(
            &source_path,
            &dest.join(file_name),
            resolutions,
            skipped,
            moves,
        )?;
    }
    check_cancel()?;
    moves
        .merged_folders
        .push((source.to_path_buf(), dest.to_path_buf(), None));
    Ok(())
}

/// Merges `source` into `dest`. Every item moved on the way goes to `moves` right away, so a
/// merge that stops halfway still reports what it moved.
fn move_merge(
    source: &Path,
    dest: &Path,
    resolutions: &HashMap<String, ConflictResolution>,
    skipped: &mut u32,
    moves: &mut Moves,
) -> Result<(), String> {
    let source_kind = entry_kind(source);

    if source_kind == EntryKind::Missing {
        return Err(format!("Source path does not exist: {}", source.display()));
    }

    match (source_kind, entry_kind(dest)) {
        (_, EntryKind::Missing) => {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            move_entry(source, dest, moves)
        }
        (EntryKind::Leaf, _) => match get_path_resolution(resolutions, dest) {
            ConflictResolution::Skip => {
                *skipped += 1;
                Ok(())
            }
            ConflictResolution::Replace => move_replacing(source, dest, moves),
            ConflictResolution::AutoRename => {
                move_entry(source, &unique_sibling_path(dest)?, moves)
            }
        },
        (_, EntryKind::Leaf) => match get_path_resolution(resolutions, dest) {
            ConflictResolution::Skip => {
                *skipped += 1;
                Ok(())
            }
            ConflictResolution::Replace => ensure_replace_allowed(source, dest),
            ConflictResolution::AutoRename => {
                let unique_dest = unique_sibling_path(dest)?;
                fs::create_dir_all(&unique_dest).map_err(|error| error.to_string())?;
                move_merge_children(source, &unique_dest, resolutions, skipped, moves)?;
                if let Some((_, _, pair)) = moves.merged_folders.last_mut() {
                    *pair = Some(moved_path_pair(source, &unique_dest));
                }
                Ok(())
            }
        },
        _ => move_merge_children(source, dest, resolutions, skipped, moves),
    }
}

fn check_destination(destination_path: &str) -> Result<(), String> {
    let destination = Path::new(destination_path);
    if !destination.exists() {
        return Err(format!(
            "Destination path does not exist: {destination_path}"
        ));
    }
    if !destination.is_dir() {
        return Err(format!(
            "Destination is not a directory: {destination_path}"
        ));
    }
    Ok(())
}

pub(crate) fn copy_items_impl(
    source_paths: Vec<String>,
    destination_path: String,
    conflict_resolution: Option<String>,
    per_path_resolutions: Option<Vec<PathResolution>>,
    cancel: Option<&Arc<AtomicBool>>,
) -> (FileOperationResult, bool) {
    let destination = Path::new(&destination_path);
    let legacy_resolution = conflict_resolution
        .as_ref()
        .map(|value| ConflictResolution::from_str(value.as_str()));

    let merge_map: Option<HashMap<String, ConflictResolution>> =
        per_path_resolutions.map(path_resolution_from_entries);

    if let Err(error) = check_destination(&destination_path) {
        return (operation_failed(error), false);
    }

    note_agreed_targets(agreed_targets(
        &source_paths,
        destination,
        legacy_resolution,
        merge_map.as_ref(),
    ));
    let _cancel_scope = CancelScope::enter(cancel);
    let mut copied_count: u32 = 0;
    let mut failed_count: u32 = 0;
    let mut skipped_count: u32 = 0;
    let mut copied_paths: Vec<MovedPathPair> = Vec::new();
    let mut last_error: Option<String> = None;
    let mut warnings = Vec::new();
    let mut cancelled = false;
    let verify = verified_entries().is_some();
    let mut copy_threads = None;

    for (index, source_path_str) in source_paths.iter().enumerate() {
        // Preserve the paths of the first failed check instead of overwriting its error.
        if verify && failed_count > 0 {
            skipped_count += (source_paths.len() - index) as u32;
            break;
        }
        if is_cancel_requested() {
            cancelled = true;
            break;
        }

        let source = Path::new(source_path_str);

        // A stale comparison ends the job: the first change, or any error after a check.
        if let Some(checked) = check_compared(source, destination) {
            if let Err(error) = checked {
                failed_count += 1;
                last_error = Some(error);
            }
            if failed_count > 0 {
                break;
            }
        }

        if !path_entry_exists(source) {
            failed_count += 1;
            last_error = Some(format!("Source path does not exist: {}", source_path_str));
            continue;
        }

        let is_same_directory = source_and_destination_same_directory(source, destination);

        let file_name = match source.file_name() {
            Some(name) => name.to_string_lossy().to_string(),
            None => {
                failed_count += 1;
                last_error = Some(format!("Invalid source path: {}", source_path_str));
                continue;
            }
        };

        let new_copy_target = merge_map
            .as_ref()
            .and_then(|map| new_copy_target(source, &destination.join(&file_name), map));

        if let (Some(map), None) = (&merge_map, &new_copy_target) {
            let dest_path = destination.join(&file_name);
            let mut tally = MergeTally::default();
            let before = verified_entries();
            let merged = copy_merge(source, &dest_path, map, &mut tally);
            warnings.append(&mut tally.warnings);
            match merged {
                Ok(()) => {
                    if verify && before == verified_entries() {
                        skipped_count += tally.skipped.max(1);
                    } else {
                        copied_count += 1;
                        skipped_count += tally.skipped;
                    }
                }
                Err(error) if error == CANCELLED_MESSAGE => {
                    cancelled = true;
                }
                Err(error) => {
                    failed_count += 1;
                    last_error = Some(error);
                }
            }
            continue;
        }

        let dest_path = if let Some(target) = new_copy_target {
            target
        } else if is_same_directory {
            get_unique_destination_path(destination, &file_name)
        } else {
            let initial_dest = destination.join(&file_name);
            if path_entry_exists(&initial_dest) {
                let resolution = legacy_resolution.unwrap_or(ConflictResolution::AutoRename);
                match resolution {
                    ConflictResolution::Skip => {
                        skipped_count += 1;
                        continue;
                    }
                    ConflictResolution::Replace => {
                        match copy_replacing(source, &initial_dest, &mut warnings) {
                            // Not reported: undo of a copy only trashes items the copy created.
                            Ok(()) => copied_count += 1,
                            Err(error) if error == CANCELLED_MESSAGE => cancelled = true,
                            Err(error) => {
                                failed_count += 1;
                                last_error = Some(error);
                            }
                        }
                        continue;
                    }
                    ConflictResolution::AutoRename => {
                        get_unique_destination_path(destination, &file_name)
                    }
                }
            } else {
                initial_dest
            }
        };

        let mut inner_failed: u32 = 0;
        let mut inner_last_error: Option<String> = None;

        let copy_result = if !source.is_dir() {
            copy_top_level_leaf(source, &dest_path)
        } else if verify {
            copy_dir_recursive(source, &dest_path)
        } else {
            // Some devices play the files of a USB stick or card in the order they were written.
            if copy_threads.is_none() && !path_is_on_removable_drive(destination) {
                copy_threads = disk_threads(COPY_THREADS).ok();
            }
            let mut tree = TreeCopy::new(copy_threads.as_ref());
            let copied = tree.copy(source, &dest_path);
            inner_failed = tree.failed;
            inner_last_error = tree.last_error.map(|(_, error)| error);
            copied
        };

        match copy_result {
            Ok(()) => {
                copied_count += 1;
                copied_paths.push(moved_path_pair(source, &dest_path));
                failed_count += inner_failed;
                if inner_last_error.is_some() {
                    last_error = inner_last_error;
                }
            }
            Err(error) => {
                if error == CANCELLED_MESSAGE {
                    cancelled = true;
                } else {
                    failed_count += 1 + inner_failed;
                    last_error = Some(error);
                }
            }
        }
    }

    let result = FileOperationResult {
        success: !cancelled && failed_count == 0,
        error: finished_message(failed_count, last_error, warnings),
        copied_count: Some(copied_count),
        skipped_count: Some(skipped_count),
        moved_paths: copied_paths,
    };
    (result, cancelled)
}

/// Runs a file operation off the main thread, so a slow disk does not freeze the window.
async fn run_blocking_operation(
    work: impl FnOnce() -> FileOperationResult + Send + 'static,
) -> FileOperationResult {
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    tauri::async_runtime::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| operation_failed(error.to_string()))
}

#[tauri::command]
pub async fn copy_items(
    source_paths: Vec<String>,
    destination_path: String,
    conflict_resolution: Option<String>,
    per_path_resolutions: Option<Vec<PathResolution>>,
) -> FileOperationResult {
    run_blocking_operation(move || {
        copy_items_blocking(
            source_paths,
            destination_path,
            conflict_resolution,
            per_path_resolutions,
        )
    })
    .await
}

pub(crate) fn copy_items_blocking(
    source_paths: Vec<String>,
    destination_path: String,
    conflict_resolution: Option<String>,
    per_path_resolutions: Option<Vec<PathResolution>>,
) -> FileOperationResult {
    copy_items_impl(
        source_paths,
        destination_path,
        conflict_resolution,
        per_path_resolutions,
        None,
    )
    .0
}

pub(crate) fn move_items_impl(
    source_paths: Vec<String>,
    destination_path: String,
    conflict_resolution: Option<String>,
    per_path_resolutions: Option<Vec<PathResolution>>,
    cancel: Option<&Arc<AtomicBool>>,
) -> (FileOperationResult, bool) {
    let destination = Path::new(&destination_path);
    let legacy_resolution = conflict_resolution
        .as_ref()
        .map(|value| ConflictResolution::from_str(value.as_str()));

    let merge_map: Option<HashMap<String, ConflictResolution>> =
        per_path_resolutions.map(path_resolution_from_entries);

    if let Err(error) = check_destination(&destination_path) {
        return (operation_failed(error), false);
    }

    note_agreed_targets(agreed_targets(
        &source_paths,
        destination,
        legacy_resolution,
        merge_map.as_ref(),
    ));
    let mut moved_items = std::collections::BTreeSet::new();
    let mut failed_count: u32 = 0;
    let _cancel_scope = CancelScope::enter(cancel);
    let mut skipped_count: u32 = 0;
    let mut moves = Moves::default();
    let mut last_error: Option<String> = None;
    let mut cancelled = false;

    for (item, source_path_str) in source_paths.iter().enumerate() {
        if is_cancel_requested() {
            cancelled = true;
            break;
        }

        moves.item = item;
        let source = Path::new(source_path_str);

        if !path_entry_exists(source) {
            failed_count += 1;
            last_error = Some(format!("Source path does not exist: {}", source_path_str));
            continue;
        }

        if source_and_destination_same_directory(source, destination) {
            continue;
        }

        let file_name = match source.file_name() {
            Some(name) => name.to_string_lossy().to_string(),
            None => {
                failed_count += 1;
                last_error = Some(format!("Invalid source path: {}", source_path_str));
                continue;
            }
        };

        if let Some(ref map) = merge_map {
            let dest_path = destination.join(&file_name);
            let mut skipped = 0;
            let already_moved = moves.paths.len();
            let is_folder = entry_kind(source) == EntryKind::Dir;
            let merge_result = move_merge(source, &dest_path, map, &mut skipped, &mut moves);
            // The folder itself can only go once the files in it are gone.
            if is_folder
                && merge_result.as_ref().err().map(String::as_str) != Some(CANCELLED_MESSAGE)
            {
                moves.finish();
            }
            let source_pair = moved_path_pair(source, &dest_path);
            let source_was_reported = moves.paths[already_moved..]
                .iter()
                .any(|pair| pair.from == source_pair.from);
            match merge_result {
                Ok(()) => {
                    moved_items.insert(item);
                    skipped_count += skipped;
                    // After the items inside, so their exact pairs come first.
                    if !source_was_reported && !path_entry_exists(source) {
                        moves.paths.push(source_pair);
                    }
                }
                Err(error) if error == CANCELLED_MESSAGE => {
                    cancelled = true;
                }
                Err(error) => {
                    failed_count += 1;
                    last_error = Some(error);
                }
            }
            continue;
        }

        let dest_path = destination.join(&file_name);

        let replace =
            path_entry_exists(&dest_path) && legacy_resolution == Some(ConflictResolution::Replace);
        let final_dest_path = if !path_entry_exists(&dest_path) || replace {
            dest_path
        } else if legacy_resolution == Some(ConflictResolution::AutoRename) {
            get_unique_destination_path(destination, &file_name)
        } else {
            skipped_count += 1;
            continue;
        };

        // Reports what was moved itself, also the part of a move that failed later.
        let moved = if replace {
            move_replacing(source, &final_dest_path, &mut moves)
        } else {
            move_entry(source, &final_dest_path, &mut moves)
        };
        match moved {
            Ok(()) => {
                moved_items.insert(item);
            }
            Err(error) if error == CANCELLED_MESSAGE => cancelled = true,
            Err(error) => {
                failed_count += 1;
                last_error = Some(error);
            }
        }
    }

    if cancelled {
        // What had arrived before the cancel is still moved to its end, unless the drive is slow.
        moves.drives.give_up_after(Duration::from_secs(10));
        let _finish_scope = CancelScope::enter(None);
        with_progress(|progress| progress.paused.store(false, Ordering::Relaxed));
        moves.finish();
    } else {
        moves.finish();
    }
    for (item, error) in moves.errors {
        // An item with several errors, or one that had failed before, counts once.
        if moved_items.remove(&item) && error != CANCELLED_MESSAGE {
            failed_count += 1;
        }
        if error == CANCELLED_MESSAGE {
            cancelled = true;
        } else {
            last_error = Some(error);
        }
    }

    let result = FileOperationResult {
        success: !cancelled && failed_count == 0,
        error: finished_message(failed_count, last_error, moves.warnings),
        copied_count: Some(moved_items.len() as u32),
        skipped_count: Some(skipped_count),
        moved_paths: moves.paths,
    };
    (result, cancelled)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RenameConflict {
    None,
    CaseOnlySource,
    OtherEntry,
}

fn names_equal_case_insensitive(left: &OsStr, right: &OsStr) -> bool {
    if left == right {
        return true;
    }

    match (left.to_str(), right.to_str()) {
        (Some(left_text), Some(right_text)) => {
            left_text.eq_ignore_ascii_case(right_text)
                || left_text.to_lowercase() == right_text.to_lowercase()
        }
        _ => false,
    }
}

fn volume_is_case_insensitive(path: &Path) -> bool {
    match crate::dir_reader::path_volume_is_case_sensitive(path.to_string_lossy().into_owned()) {
        Ok(is_case_sensitive) => !is_case_sensitive,
        Err(_) => cfg!(windows),
    }
}

fn read_directory_names(directory: &Path) -> std::io::Result<Vec<OsString>> {
    let mut names = Vec::new();

    for entry in fs::read_dir(directory)? {
        names.push(entry?.file_name());
    }

    Ok(names)
}

fn classify_rename_conflict(
    directory_names: &[OsString],
    source_name: &OsStr,
    new_name: &OsStr,
    case_insensitive: bool,
) -> RenameConflict {
    let mut source_seen = false;

    for name in directory_names {
        let is_source = name.as_os_str() == source_name
            || (case_insensitive && names_equal_case_insensitive(name.as_os_str(), source_name));

        if is_source {
            source_seen = true;
            continue;
        }

        let conflicts = if case_insensitive {
            names_equal_case_insensitive(name.as_os_str(), new_name)
        } else {
            name.as_os_str() == new_name
        };

        if conflicts {
            return RenameConflict::OtherEntry;
        }
    }

    if case_insensitive
        && source_seen
        && source_name != new_name
        && names_equal_case_insensitive(source_name, new_name)
    {
        return RenameConflict::CaseOnlySource;
    }

    RenameConflict::None
}

fn classify_unreadable_directory_rename(
    source: &Path,
    dest: &Path,
    source_name: &OsStr,
    new_name: &OsStr,
) -> RenameConflict {
    if dest.exists() && !paths_are_same_file(source, dest) {
        return RenameConflict::OtherEntry;
    }

    if dest.exists()
        && source_name != new_name
        && names_equal_case_insensitive(source_name, new_name)
        && paths_are_same_file(source, dest)
    {
        return RenameConflict::CaseOnlySource;
    }

    if dest.exists() {
        return RenameConflict::OtherEntry;
    }

    RenameConflict::None
}

fn paths_are_same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left_path), Ok(right_path)) => left_path == right_path,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ObservedName {
    Found(OsString),
    Missing,
    Unreadable,
}

fn read_directory_entry_name(
    directory: &Path,
    wanted: &OsStr,
) -> std::io::Result<Option<OsString>> {
    let mut case_match = None;

    for entry in fs::read_dir(directory)? {
        let name = entry?.file_name();

        if name.as_os_str() == wanted {
            return Ok(Some(name));
        }

        if case_match.is_none() && names_equal_case_insensitive(name.as_os_str(), wanted) {
            case_match = Some(name);
        }
    }

    Ok(case_match)
}

fn observe_directory_name(directory: &Path, wanted: &OsStr) -> ObservedName {
    match read_directory_entry_name(directory, wanted) {
        Ok(Some(name)) => ObservedName::Found(name),
        Ok(None) => ObservedName::Missing,
        Err(_) => match read_directory_entry_name(directory, wanted) {
            Ok(Some(name)) => ObservedName::Found(name),
            Ok(None) => ObservedName::Missing,
            Err(_) => ObservedName::Unreadable,
        },
    }
}

fn case_only_rename_needs_intermediate(
    direct_succeeded: bool,
    observed: &ObservedName,
    new_name: &OsStr,
) -> bool {
    match observed {
        ObservedName::Unreadable | ObservedName::Missing => !direct_succeeded,
        ObservedName::Found(stored_name) => stored_name.as_os_str() != new_name,
    }
}

pub(crate) fn operation_failed(error: String) -> FileOperationResult {
    FileOperationResult {
        success: false,
        error: Some(error),
        copied_count: None,
        skipped_count: None,
        moved_paths: Vec::new(),
    }
}

fn operation_succeeded() -> FileOperationResult {
    FileOperationResult {
        success: true,
        error: None,
        copied_count: Some(1),
        skipped_count: Some(0),
        moved_paths: Vec::new(),
    }
}

fn rename_name_already_exists(new_name: &str) -> FileOperationResult {
    operation_failed(format!(
        "A file or folder with the name '{new_name}' already exists"
    ))
}

#[derive(Debug)]
struct RenameFailure {
    message: String,
    stranded_at: Option<PathBuf>,
}

fn temporary_rename_candidate(parent: &Path, attempt: u32) -> PathBuf {
    parent.join(format!(
        ".vela-rename-{}-{}-{attempt}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0),
    ))
}

/// Renames `from` to `to`, failing with `AlreadyExists` instead of replacing a file that is
/// there, even one that appears at the same moment.
pub(crate) fn rename_exclusive(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        rename_exclusive_linux(from, to)
    }
    #[cfg(windows)]
    {
        rename_exclusive_windows(from, to)
    }
}

#[cfg(target_os = "linux")]
fn rename_exclusive_linux(from: &Path, to: &Path) -> std::io::Result<()> {
    let from_c = cstring_path(from)?;
    let to_c = cstring_path(to)?;
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from_c.as_ptr(),
            libc::AT_FDCWD,
            to_c.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };

    if result == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    // Some file systems have no RENAME_NOREPLACE.
    if !matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) {
        return Err(error);
    }
    // For anything but a folder (files, links and other special entries), linking fails as well
    // when the name is taken, so link and unlink does the same.
    if fs::symlink_metadata(from).is_ok_and(|metadata| !metadata.is_dir()) {
        match fs::hard_link(from, to) {
            Ok(()) => return fs::remove_file(from),
            Err(link_error) if !hard_links_unsupported(&link_error) => return Err(link_error),
            Err(_) => {}
        }
    }
    // Folders, and files where links are not supported either (many FUSE file systems): checking
    // first is the best such a file system allows.
    match fs::symlink_metadata(to) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => fs::rename(from, to),
        Err(error) => Err(error),
        Ok(_) => Err(std::io::ErrorKind::AlreadyExists.into()),
    }
}

#[cfg(target_os = "linux")]
fn hard_links_unsupported(error: &std::io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EPERM | libc::ENOSYS | libc::EOPNOTSUPP | libc::EXDEV)
    )
}

#[cfg(target_os = "linux")]
fn cstring_path(path: &Path) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;

    std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path contains a NUL byte")
    })
}

/// The path for a Windows function. Windows takes a long path only with the `\\?\` prefix, which
/// Rust's own file functions add in the same way.
#[cfg(windows)]
fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};

    /// The limit for a new folder with its final NUL; files may have 12 characters more.
    const MAX_SHORT_PATH: usize = 248;

    let with_nul =
        |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain(Some(0)).collect() };
    let short = with_nul(path);
    if short.len() <= MAX_SHORT_PATH {
        return short;
    }
    // Windows does not resolve `/`, `.` and `..` behind the prefix, so that is done before.
    let Ok(absolute) = std::path::absolute(path) else {
        return short;
    };
    let kind = absolute.components().next().and_then(|first| match first {
        Component::Prefix(prefix) => Some(prefix.kind()),
        _ => None,
    });
    let (prefix, skipped) = match kind {
        Some(Prefix::Disk(_)) => (r"\\?\", 0),
        Some(Prefix::UNC(..)) => (r"\\?\UNC\", r"\\".len()),
        _ => ("", 0),
    };
    prefix
        .encode_utf16()
        .chain(with_nul(&absolute).into_iter().skip(skipped))
        .collect()
}

#[cfg(windows)]
fn invalid_handle(handle: HANDLE) -> bool {
    handle.is_null() || handle == INVALID_HANDLE_VALUE
}

#[cfg(windows)]
fn rename_exclusive_windows(from: &Path, to: &Path) -> std::io::Result<()> {
    let from_wide = wide_path(from);
    let to_wide = wide_path(to);
    let moved = unsafe { MoveFileExW(from_wide.as_ptr(), to_wide.as_ptr(), 0) };

    if moved == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn rename_case_in_place(source: &Path, dest: &Path) -> std::io::Result<()> {
    let source_wide = wide_path(source);
    let handle = unsafe {
        CreateFileW(
            source_wide.as_ptr(),
            DELETE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };

    if invalid_handle(handle) {
        return Err(std::io::Error::last_os_error());
    }

    let buffer = file_rename_info_ex_buffer(dest);
    let renamed = unsafe {
        SetFileInformationByHandle(
            handle,
            FileRenameInfoEx,
            buffer.as_ptr().cast(),
            buffer.len() as u32,
        )
    };
    // Read first, closing the handle can replace the error.
    let result = if renamed == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    };
    unsafe {
        CloseHandle(handle);
    }

    result
}

#[cfg(windows)]
fn file_rename_info_ex_buffer(destination: &Path) -> Vec<u8> {
    let wide = wide_path(destination);
    let name_bytes = ((wide.len() - 1) * 2) as u32;
    let header = if cfg!(target_pointer_width = "64") {
        20
    } else {
        12
    };
    let mut buffer = vec![0u8; header + (wide.len() * 2)];
    let length_offset = header - 4;
    buffer[length_offset..length_offset + 4].copy_from_slice(&name_bytes.to_ne_bytes());

    for (index, unit) in wide.iter().enumerate() {
        let offset = header + (index * 2);
        buffer[offset..offset + 2].copy_from_slice(&unit.to_ne_bytes());
    }

    buffer
}

#[cfg(windows)]
fn windows_case_rename_done(source: &Path, dest: &Path, new_name: &OsStr) -> bool {
    if rename_case_in_place(source, dest).is_err() {
        return false;
    }

    let Some(parent) = dest.parent().or_else(|| source.parent()) else {
        return true;
    };

    match observe_directory_name(parent, new_name) {
        ObservedName::Found(stored_name) => stored_name.as_os_str() == new_name,
        ObservedName::Missing | ObservedName::Unreadable => true,
    }
}

fn rename_through_temporary(
    source: &Path,
    dest: &Path,
    restore_path: &Path,
) -> Result<(), RenameFailure> {
    let parent = source.parent().ok_or_else(|| RenameFailure {
        message: "Cannot determine parent directory".to_string(),
        stranded_at: None,
    })?;

    for attempt in 0..100 {
        let temporary = temporary_rename_candidate(parent, attempt);

        match rename_exclusive(source, &temporary) {
            Ok(()) => return finish_temporary_rename(temporary, dest, restore_path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(RenameFailure {
                    message: error.to_string(),
                    stranded_at: None,
                });
            }
        }
    }

    Err(RenameFailure {
        message: "Could not choose a temporary name for the rename".to_string(),
        stranded_at: None,
    })
}

fn finish_temporary_rename(
    temporary: PathBuf,
    dest: &Path,
    restore_path: &Path,
) -> Result<(), RenameFailure> {
    if let Err(error) = rename_exclusive(&temporary, dest) {
        return match rename_exclusive(&temporary, restore_path) {
            Ok(()) => Err(RenameFailure {
                message: error.to_string(),
                stranded_at: None,
            }),
            Err(rollback_error) => {
                let temporary_path = temporary.display().to_string();
                Err(RenameFailure {
                    message: format!(
                        "{error}. Failed to restore the original name: {rollback_error}. The item is at {temporary_path}"
                    ),
                    stranded_at: Some(temporary),
                })
            }
        };
    }

    Ok(())
}

fn source_entry_name<'a>(
    directory_names: &'a [OsString],
    source_name: &OsStr,
) -> Option<&'a OsStr> {
    if let Some(exact_source) = directory_names
        .iter()
        .find(|name| name.as_os_str() == source_name)
    {
        return Some(exact_source.as_os_str());
    }

    let mut case_matches = directory_names
        .iter()
        .filter(|name| names_equal_case_insensitive(name.as_os_str(), source_name));
    let only_match = case_matches.next()?;

    if case_matches.next().is_some() {
        return None;
    }

    Some(only_match.as_os_str())
}

fn separate_exact_new_name_exists(
    directory_names: &[OsString],
    source_name: &OsStr,
    new_name: &OsStr,
) -> bool {
    let source_entry = source_entry_name(directory_names, source_name);

    directory_names.iter().any(|name| {
        let entry_name = name.as_os_str();
        entry_name == new_name && source_entry != Some(entry_name)
    })
}

/// For two names that differ only in letter case. A folder that cannot be read counts as "no".
fn listing_shows_same_file(
    listed_names: Option<&[OsString]>,
    source_name: &OsStr,
    new_name: &OsStr,
) -> bool {
    listed_names.is_some_and(|names| !separate_exact_new_name_exists(names, source_name, new_name))
}

fn case_only_destination_is_same_file(source: &Path, dest: &Path) -> bool {
    let (Some(source_name), Some(new_name)) = (source.file_name(), dest.file_name()) else {
        return false;
    };

    if source_name == new_name || !names_equal_case_insensitive(source_name, new_name) {
        return false;
    }

    if paths_are_same_file(source, dest) {
        return true;
    }

    let Some(parent) = dest.parent().or_else(|| source.parent()) else {
        return false;
    };

    let listed_names = read_directory_names(parent).ok();

    listing_shows_same_file(listed_names.as_deref(), source_name, new_name)
}

fn destination_blocks_rename(source: &Path, dest: &Path) -> bool {
    path_entry_exists(dest) && !case_only_destination_is_same_file(source, dest)
}

fn finish_case_only_rename(
    direct_succeeded: bool,
    current: &Path,
    dest: &Path,
    restore_path: &Path,
    observed: ObservedName,
    new_name: &OsStr,
) -> FileOperationResult {
    if !case_only_rename_needs_intermediate(direct_succeeded, &observed, new_name) {
        return operation_succeeded();
    }

    match rename_through_temporary(current, dest, restore_path) {
        Ok(()) => operation_succeeded(),
        Err(failure) => {
            let mut result = operation_failed(failure.message);

            if let Some(stranded) = failure.stranded_at {
                result.moved_paths.push(MovedPathPair {
                    from: restore_path.display().to_string(),
                    to: stranded.display().to_string(),
                });
            }

            result
        }
    }
}

fn rename_case_only(source: &Path, dest: &Path, new_name: &str) -> FileOperationResult {
    if destination_blocks_rename(source, dest) {
        return rename_name_already_exists(new_name);
    }

    let new_name_os = OsStr::new(new_name);

    #[cfg(windows)]
    if windows_case_rename_done(source, dest, new_name_os) {
        return operation_succeeded();
    }

    let direct_succeeded = fs::rename(source, dest).is_ok();
    let current = if direct_succeeded { dest } else { source };
    let Some(parent) = current.parent() else {
        return operation_failed("Cannot determine parent directory".to_string());
    };
    let observed = observe_directory_name(parent, new_name_os);

    finish_case_only_rename(
        direct_succeeded,
        current,
        dest,
        source,
        observed,
        new_name_os,
    )
}

/// One atomic rename that fails instead of replacing an item that is there or appears meanwhile.
fn rename_without_conflict(source: &Path, dest: &Path, new_name: &str) -> FileOperationResult {
    match rename_exclusive(source, dest) {
        Ok(()) => operation_succeeded(),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            rename_name_already_exists(new_name)
        }
        Err(error) => operation_failed(error.to_string()),
    }
}

fn validate_item_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Name cannot be empty".to_string());
    }

    if name.contains('/') || name.contains('\\') {
        return Err("Name contains invalid path separators".to_string());
    }

    if cfg!(windows) && !is_allowed_windows_name(name) {
        return Err(format!("Windows does not allow this name: {name}"));
    }

    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(std::path::Component::Normal(_)), None) => Ok(()),
        _ => Err(format!("Invalid name: {name}")),
    }
}

/// Windows refuses device names (also with an extension), a trailing dot or space and
/// the characters < > : " | ? * and control characters.
fn is_allowed_windows_name(name: &str) -> bool {
    const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let is_device = RESERVED.contains(&stem.as_str())
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|number| {
                matches!(
                    number,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    !is_device
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !name
            .chars()
            .any(|character| "<>:\"|?*".contains(character) || character < ' ')
}

#[tauri::command]
pub async fn rename_item(source_path: String, new_name: String) -> FileOperationResult {
    run_blocking_operation(move || rename_item_blocking(source_path, new_name)).await
}

pub(crate) fn rename_item_blocking(source_path: String, new_name: String) -> FileOperationResult {
    let source = Path::new(&source_path);

    if let Err(error) = validate_item_name(&new_name) {
        return operation_failed(error);
    }

    if !path_entry_exists(source) {
        return operation_failed(format!("Source path does not exist: {source_path}"));
    }

    let Some(parent) = source.parent() else {
        return operation_failed("Cannot determine parent directory".to_string());
    };
    let Some(source_name) = source.file_name() else {
        return operation_failed("Cannot determine parent directory".to_string());
    };

    let dest_path = parent.join(&new_name);
    let new_name_os = OsStr::new(&new_name);
    // Windows renames an item onto its own name without an error.
    if source_name == new_name_os {
        return rename_name_already_exists(&new_name);
    }
    // Only a change of letter case needs the folder listing; any other rename is one atomic
    // step, so a batch of many items does not read the folder for every item.
    let case_only = source_name != new_name_os
        && names_equal_case_insensitive(source_name, new_name_os)
        && volume_is_case_insensitive(parent);
    if !case_only {
        return rename_without_conflict(source, &dest_path, &new_name);
    }

    let conflict = match read_directory_names(parent) {
        Ok(names) => classify_rename_conflict(&names, source_name, new_name_os, true),
        Err(_) => {
            classify_unreadable_directory_rename(source, &dest_path, source_name, new_name_os)
        }
    };

    match conflict {
        RenameConflict::OtherEntry => rename_name_already_exists(&new_name),
        RenameConflict::CaseOnlySource => rename_case_only(source, &dest_path, &new_name),
        RenameConflict::None => {
            if path_entry_exists(&dest_path)
                && case_only_destination_is_same_file(source, &dest_path)
            {
                rename_case_only(source, &dest_path, &new_name)
            } else if path_entry_exists(&dest_path) {
                rename_name_already_exists(&new_name)
            } else {
                rename_without_conflict(source, &dest_path, &new_name)
            }
        }
    }
}

#[tauri::command]
pub async fn delete_items(paths: Vec<String>, use_trash: bool) -> FileOperationResult {
    run_blocking_operation(move || delete_items_blocking(paths, use_trash)).await
}

pub(crate) fn delete_items_blocking(paths: Vec<String>, use_trash: bool) -> FileOperationResult {
    let paths = minimize_delete_paths(paths);
    if paths.is_empty() {
        return operation_failed("No paths to delete".to_string());
    }

    let mut deleted_count: u32 = 0;
    let mut failed_count: u32 = 0;
    let mut last_error: Option<String> = None;

    for path_str in &paths {
        let path = Path::new(path_str);

        if !path_entry_exists(path) {
            failed_count += 1;
            last_error = Some(format!("Path does not exist: {}", path_str));
            continue;
        }

        let result = if use_trash {
            delete_path_to_trash(path, path_str)
        } else {
            remove_dir_or_file(path)
        };

        match result {
            Ok(()) => deleted_count += 1,
            Err(error) => {
                failed_count += 1;
                last_error = Some(error);
            }
        }
    }

    let error = match (failed_count, last_error) {
        (count, Some(last)) if count > 1 => {
            Some(format!("{} paths failed. Last error: {}", count, last))
        }
        (_, Some(last)) => Some(last),
        (count, None) if count > 1 => Some(format!("{} paths failed", count)),
        (_, None) => None,
    };

    FileOperationResult {
        success: failed_count == 0,
        error,
        copied_count: Some(deleted_count),
        skipped_count: Some(0),
        moved_paths: Vec::new(),
    }
}

#[tauri::command]
pub async fn ensure_directory(directory_path: String) -> FileOperationResult {
    run_blocking_operation(
        move || match fs::create_dir_all(Path::new(&directory_path)) {
            Ok(()) => operation_succeeded(),
            Err(error) => operation_failed(error.to_string()),
        },
    )
    .await
}

const CREATE_EXISTS_PREFIX: &str = "Path already exists: ";

#[tauri::command]
pub async fn create_item(
    directory_path: String,
    name: String,
    is_directory: bool,
) -> FileOperationResult {
    run_blocking_operation(move || create_item_blocking(directory_path, name, is_directory)).await
}

pub(crate) fn create_item_blocking(
    directory_path: String,
    name: String,
    is_directory: bool,
) -> FileOperationResult {
    let trimmed_name = name.trim();

    if let Err(error) = validate_item_name(trimmed_name) {
        return operation_failed(error);
    }

    let directory = Path::new(&directory_path);

    // One stat answers both checks: it fails when nothing is there.
    let Ok(directory_metadata) = fs::metadata(directory) else {
        return operation_failed(format!("Directory does not exist: {}", directory_path));
    };

    if !directory_metadata.is_dir() {
        return operation_failed(format!("Path is not a directory: {}", directory_path));
    }

    let dest_path = directory.join(trimmed_name);
    // The frontend looks for this text to try the next free name.
    let exists_error = || format!("{CREATE_EXISTS_PREFIX}{}", dest_path.display());

    if path_entry_exists(&dest_path) {
        return operation_failed(exists_error());
    }

    let result = if is_directory {
        fs::create_dir(&dest_path)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest_path)
            .map(|_| ())
    }
    .map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            exists_error()
        } else {
            error.to_string()
        }
    });

    match result {
        Ok(()) => operation_succeeded(),
        Err(error) => operation_failed(error),
    }
}

/// What an undo step remembers about a path, to notice later changes on disk.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathFingerprint {
    pub is_dir: bool,
    pub entries: u64,
    pub size: u64,
    pub modified_ms: Option<u64>,
    /// Covers the name, kind, size and time of every entry; 53 bits so JavaScript keeps it exact.
    pub digest: u64,
    /// Tells an item apart from another one put in its place with the same size and time.
    /// A move between drives changes it, so it is kept out of the digest. Also 53 bits.
    pub identity: Option<u64>,
    /// False when part of a folder could not be read; such a fingerprint never counts as unchanged.
    pub complete: bool,
}

fn entry_digest(relative: &Path, metadata: &fs::Metadata) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    relative.hash(&mut hasher);
    (metadata.is_dir(), metadata.file_type().is_symlink()).hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    // A folder's own time changes with every item made and removed in it, also by undone
    // steps; its contents are covered by the entries below it.
    if !metadata.is_dir() {
        metadata.modified().ok().hash(&mut hasher);
    }
    hasher.finish()
}

fn path_identity(path: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};

    #[cfg(unix)]
    let stamp = fs::symlink_metadata(path).ok().map(stamp_of);
    #[cfg(windows)]
    let stamp = source_stamp(path).ok();
    stamp.map(|stamp| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        stamp.identity.hash(&mut hasher);
        hasher.finish() & ((1 << 53) - 1)
    })
}

/// A file: its identity, size and time. A folder: its identity and its whole tree (names, kinds,
/// sizes and file times), because editing a file inside does not change the folder's own time.
fn path_fingerprint(path: &Path) -> Option<PathFingerprint> {
    let metadata = fs::symlink_metadata(path).ok()?;
    let mut fingerprint = PathFingerprint {
        is_dir: metadata.is_dir(),
        entries: 0,
        size: if metadata.is_dir() { 0 } else { metadata.len() },
        modified_ms: if metadata.is_dir() {
            None
        } else {
            metadata.modified().ok().and_then(system_time_to_unix_ms)
        },
        digest: entry_digest(Path::new(""), &metadata),
        identity: path_identity(path),
        complete: true,
    };
    let mut pending = if metadata.is_dir() {
        vec![PathBuf::new()]
    } else {
        Vec::new()
    };
    while let Some(relative) = pending.pop() {
        let Ok(entries) = fs::read_dir(path.join(&relative)) else {
            fingerprint.complete = false;
            continue;
        };
        for entry in entries {
            let Ok((child, child_metadata)) = entry.and_then(|child| {
                let child_metadata = child.metadata()?;
                Ok((child, child_metadata))
            }) else {
                fingerprint.complete = false;
                continue;
            };
            let child_relative = relative.join(child.file_name());
            fingerprint.entries += 1;
            if child_metadata.is_dir() {
                pending.push(child_relative.clone());
            } else {
                fingerprint.size += child_metadata.len();
            }
            // A sum, so the order of the listing does not matter.
            fingerprint.digest = fingerprint
                .digest
                .wrapping_add(entry_digest(&child_relative, &child_metadata));
        }
    }
    fingerprint.digest &= (1 << 53) - 1;
    Some(fingerprint)
}

/// One entry per path: its fingerprint, or `None` when nothing is there or it cannot be read.
#[tauri::command]
pub async fn get_path_fingerprints(paths: Vec<String>) -> Vec<Option<PathFingerprint>> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|path| path_fingerprint(Path::new(path)))
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// One entry per path: the identity of the item there, or `None` when nothing is there.
/// Cheaper than a fingerprint, as it does not walk a folder.
#[tauri::command]
pub async fn get_path_identities(paths: Vec<String>) -> Vec<Option<u64>> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|path| path_identity(Path::new(path)))
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    fn move_items(
        source_paths: Vec<String>,
        destination_path: String,
        conflict_resolution: Option<String>,
        per_path_resolutions: Option<Vec<PathResolution>>,
    ) -> FileOperationResult {
        move_items_impl(
            source_paths,
            destination_path,
            conflict_resolution,
            per_path_resolutions,
            None,
        )
        .0
    }

    fn write_file(path: &Path, contents: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }

        File::create(path).unwrap().write_all(contents).unwrap();
    }

    pub(crate) fn set_modified(path: &Path, time: SystemTime) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    fn read_file(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap()
    }

    #[test]
    fn copy_delete_fallback_rejects_destination_inside_source_directory() {
        let temp = tempdir().unwrap();
        let source_folder = temp.path().join("source");
        let nested_destination = source_folder.join("nested").join("source");
        fs::create_dir_all(&source_folder).unwrap();

        let error = std::io::Error::from_raw_os_error(if cfg!(windows) { 17 } else { 18 });

        assert!(!should_fallback_to_copy_delete(
            &error,
            &source_folder,
            &nested_destination
        ));
    }

    #[cfg(unix)]
    #[test]
    fn copy_delete_fallback_rejects_destination_symlinked_inside_source_directory() {
        use std::os::unix::fs::symlink;

        let temp = tempdir().unwrap();
        let source_folder = temp.path().join("source");
        let inner_folder = source_folder.join("inner");
        let destination_link = temp.path().join("destination-link");
        fs::create_dir_all(&inner_folder).unwrap();
        symlink(&inner_folder, &destination_link).unwrap();

        let error = std::io::Error::from_raw_os_error(if cfg!(windows) { 17 } else { 18 });

        assert!(!should_fallback_to_copy_delete(
            &error,
            &source_folder,
            &destination_link.join("source")
        ));
    }

    #[test]
    fn copy_delete_fallback_allows_non_descendant_destination() {
        let temp = tempdir().unwrap();
        let source_folder = temp.path().join("source");
        let destination = temp.path().join("destination").join("source");
        fs::create_dir_all(&source_folder).unwrap();

        let error = std::io::Error::from_raw_os_error(if cfg!(windows) { 17 } else { 18 });

        assert!(should_fallback_to_copy_delete(
            &error,
            &source_folder,
            &destination
        ));
    }

    #[test]
    fn copying_a_folder_copies_small_large_and_nested_files() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("project");
        let target = temp.path().join("target");
        fs::create_dir_all(source.join("a").join("b")).unwrap();
        fs::create_dir(source.join("empty")).unwrap();
        fs::create_dir(&target).unwrap();
        let count = SMALL_FILE_GROUP + 44;
        let folders = ["", "a", "a/b"];
        for index in 0..count {
            let folder = source.join(folders[index % 3]);
            fs::write(folder.join(format!("{index}.txt")), index.to_string()).unwrap();
        }
        let large = vec![7; SMALL_FILE_BYTES as usize + 1];
        fs::write(source.join("a").join("large.bin"), &large).unwrap();
        let progress = Arc::new(JobProgress::default());

        let (result, cancelled) = {
            let _scope = ProgressScope::enter(progress.clone());
            copy_items_impl(
                vec![source.to_string_lossy().into_owned()],
                target.to_string_lossy().into_owned(),
                None,
                None,
                None,
            )
        };

        assert!(result.success && !cancelled, "{:?}", result.error);
        assert_eq!(result.copied_count, Some(1));
        assert_eq!(
            progress.items_done.load(Ordering::Relaxed),
            count as u64 + 1
        );
        assert_eq!(progress.biggest_file.lock().unwrap().1, "large.bin");
        let copy = target.join("project");
        assert!(copy.join("empty").is_dir());
        assert_eq!(fs::read(copy.join("a").join("large.bin")).unwrap(), large);
        for index in 0..count {
            let folder = copy.join(folders[index % 3]);
            let copied = fs::read_to_string(folder.join(format!("{index}.txt"))).unwrap();
            assert_eq!(copied, index.to_string());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_file_does_not_stop_the_copy_of_a_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempdir().unwrap();
        let source = temp.path().join("project");
        let target = temp.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        for index in 0..20 {
            fs::write(source.join(format!("{index}.txt")), "x").unwrap();
        }
        let _locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(source.join("7.txt"))
            .unwrap();

        let (result, _) = copy_items_impl(
            vec![source.to_string_lossy().into_owned()],
            target.to_string_lossy().into_owned(),
            None,
            None,
            None,
        );

        assert!(!result.success);
        let error = result.error.unwrap();
        assert!(error.contains("7.txt") && !error.contains("items failed"));
        assert_eq!(fs::read_dir(target.join("project")).unwrap().count(), 19);
    }

    #[test]
    fn the_last_failed_entry_of_a_tree_is_reported() {
        let temp = tempdir().unwrap();
        let threads = disk_threads(COPY_THREADS).unwrap();
        let mut tree = TreeCopy::new(Some(&threads));
        tree.count(3, Err("third".to_string())).unwrap();
        tree.small_files = (0..3)
            .map(|place| {
                let name = format!("missing{place}");
                (place, temp.path().join(&name), temp.path().join("copy"))
            })
            .collect();

        assert_eq!(tree.copy_small_files(), Ok(()));
        assert_eq!(tree.failed, 4);
        assert_eq!(tree.last_error, Some((3, "third".to_string())));
    }

    #[test]
    fn a_tree_is_copied_without_threads_too() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("project");
        fs::create_dir_all(source.join("sub")).unwrap();
        for name in ["a.txt", "sub/b.txt", "c.txt"] {
            fs::write(source.join(name), name).unwrap();
        }
        let copy = temp.path().join("copy");
        let mut tree = TreeCopy::new(None);

        assert_eq!(tree.copy(&source, &copy), Ok(()));
        assert_eq!(tree.failed, 0);
        for name in ["a.txt", "sub/b.txt", "c.txt"] {
            assert_eq!(fs::read_to_string(copy.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn a_cancelled_copy_of_small_files_stops() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("project");
        fs::create_dir(&source).unwrap();
        for index in 0..20 {
            fs::write(source.join(format!("{index}.txt")), "x").unwrap();
        }
        let _scope = CancelScope::enter(Some(&Arc::new(AtomicBool::new(true))));
        let threads = disk_threads(COPY_THREADS).unwrap();
        let mut tree = TreeCopy::new(Some(&threads));
        tree.small_files = (0..20)
            .map(|index| (index, format!("{index}.txt")))
            .map(|(index, name)| (index, source.join(&name), temp.path().join(&name)))
            .collect();

        assert_eq!(tree.copy_small_files(), Err(CANCELLED_MESSAGE.to_string()));
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn threads_that_wait_together_count_one_pause() {
        let progress = JobProgress::default();
        progress.paused.store(true, Ordering::Relaxed);
        let started = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| wait_while_paused(&progress));
            }
            while progress.waiting.lock().unwrap().0 < 4 {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(400));
            progress.paused.store(false, Ordering::Relaxed);
        });
        let paused = progress.paused_ms.load(Ordering::Relaxed);
        let elapsed = started.elapsed().as_millis() as u64;
        assert!((400..=elapsed).contains(&paused), "{paused} of {elapsed}");
    }

    #[cfg(unix)]
    #[test]
    fn a_conflict_shows_the_size_and_time_of_files_and_of_what_links_point_to() {
        let temp = tempdir().unwrap();
        let (source, dest) = (temp.path().join("source/a"), temp.path().join("dest/a"));
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(temp.path().join("target"), b"twelve bytes").unwrap();
        for name in ["file", "link"] {
            fs::write(source.join(name), b"new").unwrap();
        }
        fs::write(dest.join("file"), b"older").unwrap();
        std::os::unix::fs::symlink(temp.path().join("target"), dest.join("link")).unwrap();

        let mut conflicts = check_conflicts_sync(
            vec![source.to_string_lossy().into_owned()],
            temp.path().join("dest").to_string_lossy().into_owned(),
        );
        conflicts.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));

        assert_eq!(conflicts.len(), 2);
        for (conflict, size) in conflicts.iter().zip([5, 12]) {
            assert_eq!(conflict.source_size, Some(3));
            assert_eq!(conflict.destination_size, Some(size));
            let modified = fs::metadata(&conflict.destination_path).unwrap().modified();
            assert_eq!(
                conflict.destination_modified_ms,
                system_time_to_unix_ms(modified.unwrap())
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_network_folders_of_the_desktop_are_listed_to_look_up_a_few_items() {
        let share = crate::dir_reader::linux_gvfs_root().join("smb-share:server=nas,share=a");
        assert!(is_listing_faster(&share, 11));
        assert!(!is_listing_faster(&share, 10));
        assert!(!is_listing_faster(Path::new("/tmp"), 5000));
    }

    #[test]
    fn check_conflicts_nested_files() {
        let temp = tempdir().unwrap();
        let dest = temp.path().join("dest");
        fs::create_dir_all(&dest).unwrap();
        let src_folder = temp.path().join("src");
        fs::create_dir_all(src_folder.join("sub")).unwrap();
        fs::create_dir_all(dest.join("src").join("sub")).unwrap();
        let a = src_folder.join("sub").join("a.txt");
        let b = dest.join("src").join("sub").join("a.txt");
        File::create(&a).unwrap().write_all(b"x").unwrap();
        File::create(&b).unwrap().write_all(b"y").unwrap();

        let conflicts = check_conflicts_sync(
            vec![src_folder.to_string_lossy().to_string()],
            dest.to_string_lossy().to_string(),
        );
        assert_eq!(conflicts.len(), 1);
        assert!(conflicts[0].relative_path.contains("a.txt"));
    }

    #[test]
    fn copy_items_merges_directory_and_preserves_unique_destination_entries() {
        let temp = tempdir().unwrap();
        let src_root = temp.path().join("source");
        let dest_root = temp.path().join("destination");
        let source_folder = src_root.join("project");
        let destination_folder = dest_root.join("project");
        let destination_conflict = destination_folder.join("common.txt");

        write_file(&source_folder.join("common.txt"), b"source");
        write_file(&source_folder.join("only-source.txt"), b"only-source");
        write_file(&destination_conflict, b"destination");
        write_file(
            &destination_folder.join("only-destination.txt"),
            b"only-destination",
        );

        let result = copy_items_blocking(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            Some(vec![PathResolution {
                destination_path: destination_conflict.to_string_lossy().to_string(),
                resolution: "replace".to_string(),
            }]),
        );

        assert!(result.success);
        assert_eq!(result.copied_count, Some(1));
        assert_eq!(result.skipped_count, Some(0));
        assert_eq!(read_file(&destination_folder.join("common.txt")), b"source");
        assert_eq!(
            read_file(&destination_folder.join("only-destination.txt")),
            b"only-destination"
        );
        assert_eq!(
            read_file(&destination_folder.join("only-source.txt")),
            b"only-source"
        );
        assert!(source_folder.exists());
    }

    #[test]
    fn copy_items_merges_directory_and_keeps_both_conflicting_files() {
        let temp = tempdir().unwrap();
        let src_root = temp.path().join("source");
        let dest_root = temp.path().join("destination");
        let source_folder = src_root.join("project");
        let destination_folder = dest_root.join("project");
        let destination_conflict = destination_folder.join("common.txt");

        write_file(&source_folder.join("common.txt"), b"source");
        write_file(&destination_conflict, b"destination");

        let result = copy_items_blocking(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            Some(vec![PathResolution {
                destination_path: destination_conflict.to_string_lossy().to_string(),
                resolution: "auto-rename".to_string(),
            }]),
        );

        assert!(result.success);
        assert_eq!(
            read_file(&destination_folder.join("common.txt")),
            b"destination"
        );
        assert_eq!(
            read_file(&destination_folder.join("common (2).txt")),
            b"source"
        );
        assert!(source_folder.exists());
    }

    #[test]
    fn move_items_merges_directory_and_leaves_skipped_conflicts_in_source() {
        let temp = tempdir().unwrap();
        let src_root = temp.path().join("source");
        let dest_root = temp.path().join("destination");
        let source_folder = src_root.join("project");
        let destination_folder = dest_root.join("project");
        let destination_conflict = destination_folder.join("common.txt");

        write_file(&source_folder.join("common.txt"), b"source");
        write_file(&source_folder.join("only-source.txt"), b"only-source");
        write_file(&destination_conflict, b"destination");
        write_file(
            &destination_folder.join("only-destination.txt"),
            b"only-destination",
        );

        let result = move_items(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            Some(vec![PathResolution {
                destination_path: destination_conflict.to_string_lossy().to_string(),
                resolution: "skip".to_string(),
            }]),
        );

        assert!(result.success);
        assert_eq!(result.copied_count, Some(1));
        assert_eq!(result.skipped_count, Some(1));
        assert_eq!(
            read_file(&destination_folder.join("common.txt")),
            b"destination"
        );
        assert_eq!(
            read_file(&destination_folder.join("only-destination.txt")),
            b"only-destination"
        );
        assert_eq!(
            read_file(&destination_folder.join("only-source.txt")),
            b"only-source"
        );
        assert_eq!(read_file(&source_folder.join("common.txt")), b"source");
        assert!(!source_folder.join("only-source.txt").exists());
    }

    fn nested_same_name_file(temp: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let parent = temp.join("A");
        let containing_folder = parent.join("x");
        let source_file = containing_folder.join("x");
        write_file(&source_file, b"source");
        (parent, containing_folder, source_file)
    }

    #[test]
    fn check_conflicts_flags_replace_that_would_remove_the_source() {
        let temp = tempdir().unwrap();
        let (parent, containing_folder, source_file) = nested_same_name_file(temp.path());

        let conflicts = check_conflicts_sync(
            vec![source_file.to_string_lossy().to_string()],
            parent.to_string_lossy().to_string(),
        );

        assert_eq!(conflicts.len(), 1);
        assert!(conflicts[0].replace_removes_source);
        assert_eq!(
            normalize_path(&conflicts[0].destination_path),
            normalize_path(&containing_folder.to_string_lossy())
        );
    }

    #[test]
    fn check_conflicts_allows_replace_of_an_unrelated_item() {
        let temp = tempdir().unwrap();
        let source_file = temp.path().join("source").join("a.txt");
        let destination = temp.path().join("destination");
        write_file(&source_file, b"source");
        write_file(&destination.join("a.txt"), b"destination");

        let conflicts = check_conflicts_sync(
            vec![source_file.to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
        );

        assert_eq!(conflicts.len(), 1);
        assert!(!conflicts[0].replace_removes_source);
    }

    #[test]
    fn move_merge_reports_where_each_item_really_went() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        for folder in ["keep", "skip"] {
            fs::create_dir_all(source.join(folder)).unwrap();
            fs::create_dir_all(target.join(folder)).unwrap();
            fs::write(source.join(folder).join("a.txt"), b"new").unwrap();
            fs::write(target.join(folder).join("a.txt"), b"old").unwrap();
        }
        let resolution = |folder: &str, value: &str| PathResolution {
            destination_path: target
                .join(folder)
                .join("a.txt")
                .to_string_lossy()
                .to_string(),
            resolution: value.to_string(),
        };

        let result = move_items(
            vec![
                source.join("keep").to_string_lossy().to_string(),
                source.join("skip").to_string_lossy().to_string(),
            ],
            target.to_string_lossy().to_string(),
            None,
            Some(vec![
                resolution("keep", "auto-rename"),
                resolution("skip", "skip"),
            ]),
        );

        let moved: Vec<(String, String)> = result
            .moved_paths
            .into_iter()
            .map(|pair| (pair.from, pair.to))
            .collect();
        let path_text = |path: PathBuf| normalize_path(&path.to_string_lossy());
        assert_eq!(
            moved,
            vec![
                (
                    path_text(source.join("keep").join("a.txt")),
                    path_text(target.join("keep").join("a (2).txt"))
                ),
                (
                    path_text(source.join("keep")),
                    path_text(target.join("keep"))
                ),
            ]
        );
        assert!(source.join("skip").join("a.txt").exists());
    }

    #[test]
    fn move_merge_replace_refuses_to_delete_the_folder_holding_the_source() {
        let temp = tempdir().unwrap();
        let (parent, containing_folder, source_file) = nested_same_name_file(temp.path());

        let result = move_items(
            vec![source_file.to_string_lossy().to_string()],
            parent.to_string_lossy().to_string(),
            None,
            Some(vec![PathResolution {
                destination_path: containing_folder.to_string_lossy().to_string(),
                resolution: "replace".to_string(),
            }]),
        );

        assert!(!result.success);
        assert_eq!(read_file(&source_file), b"source");
    }

    #[test]
    fn copy_merge_replace_refuses_to_delete_the_folder_holding_the_source() {
        let temp = tempdir().unwrap();
        let (parent, containing_folder, source_file) = nested_same_name_file(temp.path());

        let result = copy_items_blocking(
            vec![source_file.to_string_lossy().to_string()],
            parent.to_string_lossy().to_string(),
            None,
            Some(vec![PathResolution {
                destination_path: containing_folder.to_string_lossy().to_string(),
                resolution: "replace".to_string(),
            }]),
        );

        assert!(!result.success);
        assert_eq!(read_file(&source_file), b"source");
    }

    #[test]
    fn legacy_replace_refuses_to_delete_the_folder_holding_the_source() {
        let temp = tempdir().unwrap();
        let (parent, _, source_file) = nested_same_name_file(temp.path());

        let move_result = move_items(
            vec![source_file.to_string_lossy().to_string()],
            parent.to_string_lossy().to_string(),
            Some("replace".to_string()),
            None,
        );
        let copy_result = copy_items_blocking(
            vec![source_file.to_string_lossy().to_string()],
            parent.to_string_lossy().to_string(),
            Some("replace".to_string()),
            None,
        );

        assert!(!move_result.success);
        assert!(!copy_result.success);
        assert_eq!(read_file(&source_file), b"source");
    }

    /// Without the right to make links, Windows gets a junction, which needs none.
    fn symlink_dir(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        assert!(
            std::os::windows::fs::symlink_dir(target, link).is_ok()
                || std::process::Command::new("cmd")
                    .arg("/C")
                    .arg("mklink")
                    .arg("/J")
                    .arg(link)
                    .arg(target)
                    .output()
                    .is_ok_and(|output| output.status.success())
        );
    }

    fn empty_merge() -> Option<Vec<PathResolution>> {
        Some(Vec::new())
    }

    #[test]
    fn move_merge_moves_a_linked_folder_as_a_link() {
        let temp = tempdir().unwrap();
        let outside = temp.path().join("outside");
        let source_folder = temp.path().join("source").join("project");
        let dest_root = temp.path().join("destination");
        write_file(&outside.join("secret.txt"), b"outside");
        write_file(&source_folder.join("own.txt"), b"own");
        write_file(
            &dest_root.join("project").join("link").join("existing.txt"),
            b"existing",
        );

        symlink_dir(&outside, &source_folder.join("link"));

        let result = move_items(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            empty_merge(),
        );

        assert!(result.success, "{:?}", result.error);
        assert_eq!(read_file(&outside.join("secret.txt")), b"outside");
        assert!(!dest_root
            .join("project")
            .join("link")
            .join("secret.txt")
            .exists());
        assert_eq!(
            read_file(&dest_root.join("project").join("own.txt")),
            b"own"
        );
    }

    #[test]
    fn copy_merge_copies_a_looping_link_as_a_link() {
        let temp = tempdir().unwrap();
        let source_folder = temp.path().join("source").join("project");
        let dest_root = temp.path().join("destination");
        write_file(&source_folder.join("own.txt"), b"own");
        write_file(&dest_root.join("project").join("existing.txt"), b"existing");

        symlink_dir(&source_folder, &source_folder.join("loop"));

        let result = copy_items_blocking(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            empty_merge(),
        );

        assert!(result.success, "{:?}", result.error);
        let copied_link = dest_root.join("project").join("loop");
        assert!(fs::symlink_metadata(&copied_link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            read_file(&dest_root.join("project").join("own.txt")),
            b"own"
        );
    }

    #[test]
    fn copy_items_keeps_a_linked_folder_as_a_link() {
        let temp = tempdir().unwrap();
        let outside = temp.path().join("outside");
        let source_folder = temp.path().join("source").join("project");
        let dest_root = temp.path().join("destination");
        write_file(&outside.join("a.txt"), b"outside");
        fs::create_dir_all(&source_folder).unwrap();
        fs::create_dir_all(&dest_root).unwrap();

        symlink_dir(&outside, &source_folder.join("link"));

        let result = copy_items_blocking(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            None,
        );

        assert!(result.success, "{:?}", result.error);
        let copied_link = dest_root.join("project").join("link");
        assert!(fs::symlink_metadata(&copied_link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(read_file(&copied_link.join("a.txt")), b"outside");
    }

    #[test]
    fn rename_item_rejects_names_that_leave_the_folder() {
        let temp = tempdir().unwrap();
        let folder = temp.path().join("folder");
        let source = folder.join("a.txt");
        write_file(&source, b"a");
        fs::create_dir_all(folder.join("sub")).unwrap();

        for new_name in ["../a.txt", "sub/a.txt", "sub\\a.txt", "..", "."] {
            let result =
                rename_item_blocking(source.to_string_lossy().to_string(), new_name.to_string());
            assert!(!result.success, "{new_name} should be rejected");
        }

        assert_eq!(read_file(&source), b"a");
    }

    #[cfg(windows)]
    #[test]
    fn rename_item_rejects_a_drive_relative_name() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"a");

        let result =
            rename_item_blocking(source.to_string_lossy().to_string(), "C:a.txt".to_string());

        assert!(!result.success);
        assert_eq!(read_file(&source), b"a");
    }

    #[test]
    fn cancelled_file_copy_leaves_no_partial_file() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("big.bin");
        let dest = temp.path().join("copy.bin");
        write_file(&source, &vec![7u8; 4 * 1024 * 1024]);
        let cancel = Arc::new(AtomicBool::new(true));

        let error = copy_file_cancellable(&source, &dest, &cancel).unwrap_err();

        assert!(is_cancelled_io_error(&error));
        assert!(!path_entry_exists(&dest));
    }

    #[test]
    fn uncancelled_file_copy_copies_the_whole_file() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("big.bin");
        let dest = temp.path().join("copy.bin");
        let contents: Vec<u8> = (0..3 * 1024 * 1024)
            .map(|index| (index % 251) as u8)
            .collect();
        write_file(&source, &contents);
        let cancel = Arc::new(AtomicBool::new(false));

        let copied_bytes = copy_file_cancellable(&source, &dest, &cancel).unwrap();

        assert_eq!(copied_bytes.bytes, contents.len() as u64);
        assert_eq!(read_file(&dest), contents);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_to_another_file_system_keeps_content_time_and_permissions() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let temp = tempdir().unwrap();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let volume = |path: &Path| fs::metadata(path).unwrap().dev();
        if volume(temp.path()) == volume(other.path()) {
            return;
        }
        // Empty, one block, an exact end of a block, and more than one block.
        for length in [0, 100, 1024 * 1024, 2 * 1024 * 1024 + 7] {
            let source = temp.path().join(format!("{length}.bin"));
            let dest = other.path().join(format!("{length}.bin"));
            let contents: Vec<u8> = (0..length).map(|index| (index % 251) as u8).collect();
            write_file(&source, &contents);
            fs::set_permissions(&source, fs::Permissions::from_mode(0o640)).unwrap();
            let copied = copy_file_cancellable(&source, &dest, &Arc::default()).unwrap();

            assert_eq!(copied.bytes, length as u64);
            assert_eq!(read_file(&dest), contents);
            let (from, to) = (fs::metadata(&source).unwrap(), fs::metadata(&dest).unwrap());
            assert_eq!(from.modified().unwrap(), to.modified().unwrap());
            assert_eq!(from.mode(), to.mode());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn files_without_a_known_size_are_copied_to_another_file_system() {
        // The size of these is 0, but they have content.
        let temp = tempdir().unwrap();
        let dest = temp.path().join("version");
        copy_file_cancellable(Path::new("/proc/version"), &dest, &Arc::default()).unwrap();
        assert_eq!(read_file(&dest), fs::read("/proc/version").unwrap());
    }

    #[test]
    fn cancelled_merge_reports_cancel_and_copies_nothing() {
        let temp = tempdir().unwrap();
        let source_folder = temp.path().join("source").join("project");
        let dest_root = temp.path().join("destination");
        for index in 0..20 {
            write_file(&source_folder.join(format!("{index}.txt")), b"source");
        }
        write_file(&dest_root.join("project").join("existing.txt"), b"existing");
        let cancel = Arc::new(AtomicBool::new(true));

        let (result, cancelled) = copy_items_impl(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
            None,
            empty_merge(),
            Some(&cancel),
        );

        assert!(cancelled);
        assert!(!result.success);
        assert!(!dest_root.join("project").join("0.txt").exists());
    }

    #[test]
    fn merge_cancelled_partway_stops_copying() {
        let temp = tempdir().unwrap();
        let source_folder = temp.path().join("source").join("project");
        let dest_root = temp.path().join("destination");
        for index in 0..20 {
            write_file(&source_folder.join(format!("{index}.txt")), b"source");
        }
        write_file(&dest_root.join("project").join("existing.txt"), b"existing");
        let cancel = Arc::new(AtomicBool::new(false));
        let _cancel_scope = CancelScope::enter(Some(&cancel));
        let mut tally = MergeTally::default();
        let resolutions = HashMap::new();
        cancel.store(true, Ordering::Relaxed);

        let result = copy_merge_children(
            &source_folder,
            &dest_root.join("project"),
            &resolutions,
            &mut tally,
        );

        assert_eq!(result, Err(CANCELLED_MESSAGE.to_string()));
        assert_eq!(fs::read_dir(dest_root.join("project")).unwrap().count(), 1);
    }

    fn broken_folder_link(temp: &Path) -> PathBuf {
        let target = temp.join("gone");
        let link = temp.join("source").join("broken");
        fs::create_dir_all(&target).unwrap();
        fs::create_dir_all(link.parent().unwrap()).unwrap();

        symlink_dir(&target, &link);
        fs::remove_dir(&target).unwrap();
        link
    }

    fn is_symlink(path: &Path) -> bool {
        fs::symlink_metadata(path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
    }

    #[test]
    fn delete_items_removes_a_broken_link() {
        let temp = tempdir().unwrap();
        let link = broken_folder_link(temp.path());

        let result = delete_items_blocking(vec![link.to_string_lossy().to_string()], false);

        assert!(result.success, "{:?}", result.error);
        assert!(!path_entry_exists(&link));
    }

    #[cfg(unix)]
    #[test]
    fn delete_items_keeps_backslash_in_unix_file_name() {
        let temp = tempdir().unwrap();
        let backslash_file = temp.path().join("back\\slash.txt");
        let nested_folder = temp.path().join("back");
        let nested_file = nested_folder.join("slash.txt");
        fs::write(&backslash_file, b"target").unwrap();
        fs::create_dir_all(&nested_folder).unwrap();
        fs::write(&nested_file, b"keep").unwrap();

        let result =
            delete_items_blocking(vec![backslash_file.to_string_lossy().to_string()], false);

        assert!(result.success, "{:?}", result.error);
        assert!(!path_entry_exists(&backslash_file));
        assert_eq!(fs::read(&nested_file).unwrap(), b"keep");
    }

    #[test]
    fn copy_and_move_items_transfer_a_broken_link() {
        let temp = tempdir().unwrap();
        let link = broken_folder_link(temp.path());
        let copy_destination = temp.path().join("copied");
        let move_destination = temp.path().join("moved");
        fs::create_dir_all(&copy_destination).unwrap();
        fs::create_dir_all(&move_destination).unwrap();

        let copy_result = copy_items_blocking(
            vec![link.to_string_lossy().to_string()],
            copy_destination.to_string_lossy().to_string(),
            None,
            None,
        );
        let move_result = move_items(
            vec![link.to_string_lossy().to_string()],
            move_destination.to_string_lossy().to_string(),
            None,
            None,
        );

        assert!(copy_result.success, "{:?}", copy_result.error);
        assert!(move_result.success, "{:?}", move_result.error);
        assert!(is_symlink(&copy_destination.join("broken")));
        assert!(is_symlink(&move_destination.join("broken")));
        assert!(!path_entry_exists(&link));
    }

    #[test]
    fn rename_item_renames_a_broken_link() {
        let temp = tempdir().unwrap();
        let link = broken_folder_link(temp.path());

        let result =
            rename_item_blocking(link.to_string_lossy().to_string(), "renamed".to_string());

        assert!(result.success, "{:?}", result.error);
        assert!(is_symlink(&link.parent().unwrap().join("renamed")));
    }

    #[test]
    fn check_conflicts_does_not_descend_into_a_linked_folder() {
        let temp = tempdir().unwrap();
        let outside = temp.path().join("outside");
        let source_folder = temp.path().join("source").join("project");
        let dest_root = temp.path().join("destination");
        write_file(&outside.join("a.txt"), b"outside");
        write_file(
            &dest_root.join("project").join("link").join("a.txt"),
            b"existing",
        );
        fs::create_dir_all(&source_folder).unwrap();

        symlink_dir(&outside, &source_folder.join("link"));

        let conflicts = check_conflicts_sync(
            vec![source_folder.to_string_lossy().to_string()],
            dest_root.to_string_lossy().to_string(),
        );

        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].relative_path, "project/link");
        assert!(conflicts[0].destination_is_dir);
        assert!(!conflicts[0].source_is_dir);
    }

    fn os(value: &str) -> OsString {
        OsString::from(value)
    }

    fn listed_names(directory: &Path) -> Vec<OsString> {
        let mut names: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        names.sort();
        names
    }

    fn assert_no_temporary_rename_files(directory: &Path) {
        let leftovers: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".vela-rename-")
            })
            .map(|entry| entry.file_name())
            .collect();

        assert!(
            leftovers.is_empty(),
            "temporary rename files left behind: {leftovers:?}"
        );
    }

    #[test]
    fn classify_rename_conflict_allows_case_only_source_when_folding() {
        let names = vec![os("file.txt"), os("other.txt")];

        assert_eq!(
            classify_rename_conflict(&names, &os("file.txt"), &os("File.txt"), true),
            RenameConflict::CaseOnlySource
        );
    }

    #[test]
    fn classify_rename_conflict_rejects_another_entry_ignoring_case() {
        let names = vec![os("file.txt"), os("Other.txt")];

        assert_eq!(
            classify_rename_conflict(&names, &os("file.txt"), &os("other.txt"), true),
            RenameConflict::OtherEntry
        );
    }

    #[test]
    fn case_only_listing_treats_a_single_stored_name_as_the_same_file() {
        let notes = vec![os("notes.txt")];
        let uber = vec![os("Über")];

        assert!(listing_shows_same_file(
            Some(&notes),
            &os("notes.txt"),
            &os("Notes.txt")
        ));
        assert!(listing_shows_same_file(
            Some(&uber),
            &os("Über"),
            &os("über")
        ));
        assert!(names_equal_case_insensitive(&os("Über"), &os("über")));
    }

    #[test]
    fn case_only_listing_allows_the_stored_name_when_it_is_already_the_target_case() {
        let names = vec![os("Notes.txt")];

        assert!(listing_shows_same_file(
            Some(&names),
            &os("notes.txt"),
            &os("Notes.txt")
        ));
    }

    #[test]
    fn case_only_listing_rejects_a_separate_exact_name() {
        let names = vec![os("file.txt"), os("File.txt")];

        assert!(!listing_shows_same_file(
            Some(&names),
            &os("file.txt"),
            &os("File.txt")
        ));
        // Names that differ in more than their case are never the same file.
        let temp = tempdir().unwrap();
        assert!(!case_only_destination_is_same_file(
            &temp.path().join("notes.txt"),
            &temp.path().join("other.txt")
        ));
    }

    #[test]
    fn case_only_listing_refuses_when_the_directory_cannot_be_read() {
        assert!(!listing_shows_same_file(
            None,
            &os("notes.txt"),
            &os("Notes.txt")
        ));
    }

    #[test]
    fn classify_rename_conflict_keeps_case_sensitive_entries_distinct() {
        let names = vec![os("file.txt"), os("File.txt")];

        assert_eq!(
            classify_rename_conflict(&names, &os("file.txt"), &os("File.txt"), false),
            RenameConflict::OtherEntry
        );
        assert_eq!(
            classify_rename_conflict(&names, &os("file.txt"), &os("FILE.txt"), false),
            RenameConflict::None
        );
    }

    #[test]
    fn classify_rename_conflict_does_not_treat_the_same_name_as_case_only() {
        let names = vec![os("file.txt")];

        assert_eq!(
            classify_rename_conflict(&names, &os("file.txt"), &os("file.txt"), true),
            RenameConflict::None
        );
    }

    #[test]
    fn case_only_rename_needs_intermediate_when_direct_rename_misses_the_new_case() {
        let new_name = OsStr::new("File.txt");

        assert!(case_only_rename_needs_intermediate(
            false,
            &ObservedName::Found(os("file.txt")),
            new_name,
        ));
        assert!(case_only_rename_needs_intermediate(
            true,
            &ObservedName::Found(os("file.txt")),
            new_name,
        ));
        assert!(!case_only_rename_needs_intermediate(
            true,
            &ObservedName::Found(os("File.txt")),
            new_name,
        ));
        assert!(!case_only_rename_needs_intermediate(
            true,
            &ObservedName::Unreadable,
            new_name,
        ));
        assert!(!case_only_rename_needs_intermediate(
            true,
            &ObservedName::Missing,
            new_name,
        ));
        assert!(!case_only_rename_needs_intermediate(
            false,
            &ObservedName::Found(os("File.txt")),
            new_name,
        ));
    }

    #[cfg(windows)]
    #[test]
    fn only_long_paths_get_the_prefix_for_long_paths() {
        let wide = |path: &str| {
            let wide = wide_path(Path::new(path));
            String::from_utf16(wide.strip_suffix(&[0]).unwrap()).unwrap()
        };
        let long = "x".repeat(300);

        for short in ["C:/a/b.txt", r"\\server\share\a.txt", "a.txt"] {
            assert_eq!(wide(short), short);
        }
        assert_eq!(
            wide(&format!("C:/a/./b/../{long}/ä.txt")),
            format!(r"\\?\C:\a\{long}\ä.txt")
        );
        assert_eq!(
            wide(&format!("//server/share/{long}/b.txt")),
            format!(r"\\?\UNC\server\share\{long}\b.txt")
        );
        for prefixed in [
            format!(r"\\?\C:\{long}\b.txt"),
            format!(r"\\?\UNC\server\share\{long}\b.txt"),
        ] {
            assert_eq!(wide(&prefixed), prefixed);
        }
    }

    #[test]
    fn items_with_long_paths_are_copied_moved_renamed_and_deleted() {
        let temp = tempdir().unwrap();
        let text = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let deep = (0..8).fold(PathBuf::from("project"), |path, level| {
            path.join(format!("folder {level} {}", "ä".repeat(40)))
        });
        let (source, target) = (temp.path().join("source"), temp.path().join("target"));
        fs::create_dir(&target).unwrap();
        write_file(&source.join(&deep).join("small.txt"), b"small");
        write_file(&source.join(&deep).join("large.bin"), &[7; 1_100_000]);
        fs::create_dir(source.join(&deep).join("empty")).unwrap();
        assert!(source.join(&deep).as_os_str().len() > 300);
        let check = |folder: &Path| {
            assert_eq!(read_file(&folder.join("small.txt")), b"small");
            assert_eq!(read_file(&folder.join("large.bin")), [7; 1_100_000]);
            assert!(folder.join("empty").is_dir());
        };

        // A folder that holds long paths
        let project = text(&source.join("project"));
        let copied = copy_items_impl(vec![project], text(&target), None, None, None).0;
        assert!(copied.success, "{:?}", copied.error);
        check(&target.join(&deep));

        // The long paths themselves: into the same folder, over an existing file and by a move
        let folder = target.join(&deep);
        let small = text(&folder.join("small.txt"));
        let copied = copy_items_impl(
            vec![small.clone()],
            text(&folder.join("empty")),
            None,
            None,
            None,
        )
        .0;
        assert!(copied.success, "{:?}", copied.error);
        write_file(&folder.join("small.txt"), b"newer");
        let replaced = copy_items_impl(
            vec![small.clone()],
            text(&folder.join("empty")),
            Some("replace".to_string()),
            None,
            None,
        )
        .0;
        assert!(replaced.success, "{:?}", replaced.error);
        assert_eq!(read_file(&folder.join("empty").join("small.txt")), b"newer");
        let moved = move_items(
            vec![text(&folder.join("large.bin"))],
            text(&folder.join("empty")),
            None,
            None,
        );
        assert!(moved.success, "{:?}", moved.error);
        assert!(folder.join("empty").join("large.bin").is_file());
        assert!(!folder.join("large.bin").exists());

        // A move to another drive copies first and removes the source afterwards
        let staged = temp.path().join("other drive");
        let mut parts = CopiedForMove::default();
        copy_for_move(&source.join("project"), &staged, &mut parts).unwrap();
        check(&staged.join(deep.strip_prefix("project").unwrap()));
        assert_eq!(parts.files.len(), 2);

        #[cfg(windows)]
        rename_case_in_place(Path::new(&small), &folder.join("SMALL.txt")).unwrap();
        let renamed = rename_item_blocking(small.clone(), "Small.txt".to_string());
        assert!(renamed.success, "{:?}", renamed.error);
        let renamed = rename_item_blocking(
            text(&folder.join("Small.txt")),
            "another name.txt".to_string(),
        );
        assert!(renamed.success, "{:?}", renamed.error);
        assert_eq!(
            listed_names(&folder),
            vec![os("another name.txt"), os("empty")]
        );
        assert_no_temporary_rename_files(&folder);

        let deleted = delete_items_blocking(
            vec![
                text(&folder.join("another name.txt")),
                text(&target.join("project")),
            ],
            false,
        );
        assert!(deleted.success, "{:?}", deleted.error);
        assert!(!target.join("project").exists());
        check(&source.join(&deep));
    }

    #[test]
    fn rename_item_changes_only_letter_case() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("an example name.txt");
        write_file(&source, b"hello");

        let result = rename_item_blocking(
            source.to_string_lossy().to_string(),
            "An Example Name.txt".to_string(),
        );

        assert!(result.success, "{:?}", result.error);
        let dest = temp.path().join("An Example Name.txt");
        assert_eq!(read_file(&dest), b"hello");
        assert_eq!(listed_names(temp.path()), vec![os("An Example Name.txt")]);
        assert_no_temporary_rename_files(temp.path());
    }

    #[test]
    fn rename_item_changes_directory_letter_case_and_keeps_children() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("notes");
        write_file(&source.join("inside.txt"), b"inside");

        let result =
            rename_item_blocking(source.to_string_lossy().to_string(), "Notes".to_string());

        assert!(result.success, "{:?}", result.error);
        assert_eq!(
            read_file(&temp.path().join("Notes").join("inside.txt")),
            b"inside"
        );
        assert_eq!(listed_names(temp.path()), vec![os("Notes")]);
        assert_no_temporary_rename_files(temp.path());
    }

    #[test]
    fn rename_item_rejects_a_different_existing_name() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        write_file(&source, b"source");
        write_file(&temp.path().join("other.txt"), b"other");

        let result = rename_item_blocking(
            source.to_string_lossy().to_string(),
            "other.txt".to_string(),
        );

        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("A file or folder with the name 'other.txt' already exists")
        );
        assert_eq!(result.copied_count, None);
        assert_eq!(result.skipped_count, None);
        assert!(result.moved_paths.is_empty());
        assert_eq!(read_file(&source), b"source");
        assert_eq!(read_file(&temp.path().join("other.txt")), b"other");
    }

    #[test]
    fn rename_item_rejects_the_exact_same_name() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        write_file(&source, b"same");

        let result =
            rename_item_blocking(source.to_string_lossy().to_string(), "file.txt".to_string());

        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("A file or folder with the name 'file.txt' already exists")
        );
        assert_eq!(read_file(&source), b"same");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rename_item_rejects_a_different_case_entry_on_a_case_sensitive_volume() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        let dest = temp.path().join("File.txt");
        write_file(&source, b"lower");
        write_file(&dest, b"upper");

        let result =
            rename_item_blocking(source.to_string_lossy().to_string(), "File.txt".to_string());

        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("A file or folder with the name 'File.txt' already exists")
        );
        assert_eq!(read_file(&source), b"lower");
        assert_eq!(read_file(&dest), b"upper");
    }

    #[test]
    fn rename_through_temporary_restores_the_source_when_the_second_rename_fails() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        let blocked = temp.path().join("blocked");
        write_file(&source, b"data");
        write_file(&blocked.join("child.txt"), b"child");

        let error = rename_through_temporary(&source, &blocked, &source).unwrap_err();

        assert!(!error
            .message
            .contains("Failed to restore the original name"));
        assert_eq!(read_file(&source), b"data");
        assert_eq!(read_file(&blocked.join("child.txt")), b"child");
        assert_no_temporary_rename_files(temp.path());
    }

    #[test]
    fn rename_through_temporary_reports_when_rollback_fails() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        let blocked = temp.path().join("blocked");
        let restore = temp.path().join("restore");
        write_file(&source, b"data");
        write_file(&blocked.join("child.txt"), b"child");
        write_file(&restore.join("child.txt"), b"restore");

        let error = rename_through_temporary(&source, &blocked, &restore).unwrap_err();
        let stranded = error.stranded_at.expect("temporary path");

        assert!(error
            .message
            .contains("Failed to restore the original name"));
        assert!(error.message.contains(&stranded.display().to_string()));
        assert_eq!(read_file(&stranded), b"data");
        assert_eq!(read_file(&blocked.join("child.txt")), b"child");
        assert_eq!(read_file(&restore.join("child.txt")), b"restore");
        assert!(!source.exists());
    }

    #[test]
    fn direct_rename_that_keeps_the_old_case_uses_the_temporary_name() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        let dest = temp.path().join("File.txt");
        write_file(&source, b"data");

        let result = finish_case_only_rename(
            true,
            &source,
            &dest,
            &source,
            ObservedName::Found(os("file.txt")),
            OsStr::new("File.txt"),
        );

        assert!(result.success, "{:?}", result.error);
        assert_eq!(read_file(&dest), b"data");
        assert_eq!(listed_names(temp.path()), vec![os("File.txt")]);
        assert_no_temporary_rename_files(temp.path());
    }

    #[test]
    fn direct_rename_with_an_unreadable_listing_does_not_use_a_temporary_name() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("file.txt");
        let dest = temp.path().join("File.txt");
        write_file(&source, b"data");

        let result = finish_case_only_rename(
            true,
            &source,
            &dest,
            &source,
            ObservedName::Unreadable,
            OsStr::new("File.txt"),
        );

        assert!(result.success, "{:?}", result.error);
        assert!(result.moved_paths.is_empty());
        assert_eq!(read_file(&source), b"data");
        assert_eq!(listed_names(temp.path()), vec![os("file.txt")]);
        assert_no_temporary_rename_files(temp.path());
    }

    #[cfg(unix)]
    #[test]
    fn rename_exclusive_does_not_replace_an_existing_file() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source.txt");
        let dest = temp.path().join("dest.txt");
        write_file(&source, b"source");
        write_file(&dest, b"dest");

        let error = rename_exclusive(&source, &dest).unwrap_err();

        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(read_file(&source), b"source");
        assert_eq!(read_file(&dest), b"dest");
    }

    #[cfg(unix)]
    #[test]
    fn rename_case_only_refuses_to_replace_a_different_file() {
        let temp = tempdir().unwrap();
        let volume_is_case_sensitive = crate::dir_reader::path_volume_is_case_sensitive(
            temp.path().to_string_lossy().into_owned(),
        )
        .unwrap();
        if !volume_is_case_sensitive {
            return;
        }
        let source = temp.path().join("file.txt");
        let dest = temp.path().join("File.txt");
        write_file(&source, b"lower");
        write_file(&dest, b"upper");

        let result = rename_case_only(&source, &dest, "File.txt");

        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("A file or folder with the name 'File.txt' already exists")
        );
        assert_eq!(read_file(&source), b"lower");
        assert_eq!(read_file(&dest), b"upper");
        assert_no_temporary_rename_files(temp.path());
    }

    #[test]
    fn keep_both_names_the_copy_like_windows() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let destination = temp.path().join("destination");
        write_file(&source.join("report.txt"), b"new");
        write_file(&destination.join("report.txt"), b"old");
        write_file(&destination.join("report (2).txt"), b"older");

        let result = copy_items_blocking(
            vec![source.join("report.txt").to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
            Some("auto-rename".to_string()),
            None,
        );

        assert!(result.success);
        assert_eq!(read_file(&destination.join("report (3).txt")), b"new");
        assert_eq!(
            result.moved_paths[0].to,
            normalize_path(&destination.join("report (3).txt").to_string_lossy())
        );
    }

    #[test]
    fn merge_copy_reports_new_and_kept_both_files_only() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        for name in ["keep.txt", "replace.txt", "new.txt"] {
            write_file(&source.join(name), b"new");
        }
        for name in ["keep.txt", "replace.txt"] {
            write_file(&target.join(name), b"old");
        }
        let resolution = |name: &str, value: &str| PathResolution {
            destination_path: target.join(name).to_string_lossy().to_string(),
            resolution: value.to_string(),
        };

        let result = copy_items_blocking(
            ["keep.txt", "replace.txt", "new.txt"]
                .iter()
                .map(|name| source.join(name).to_string_lossy().to_string())
                .collect(),
            target.to_string_lossy().to_string(),
            None,
            Some(vec![
                resolution("keep.txt", "auto-rename"),
                resolution("replace.txt", "replace"),
            ]),
        );

        assert!(result.success);
        assert_eq!(result.copied_count, Some(3));
        assert_eq!(read_file(&target.join("keep (2).txt")), b"new");
        assert_eq!(read_file(&target.join("replace.txt")), b"new");
        let reported: Vec<String> = result.moved_paths.into_iter().map(|pair| pair.to).collect();
        let path_text = |path: PathBuf| normalize_path(&path.to_string_lossy());
        assert_eq!(
            reported,
            vec![
                path_text(target.join("keep (2).txt")),
                path_text(target.join("new.txt"))
            ]
        );
    }

    #[test]
    fn copy_keeps_the_modified_time() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("old.txt");
        write_file(&source, b"content");
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        set_modified(&source, modified);
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));

        let (result, _) = copy_items_impl(
            vec![source.to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
            None,
            None,
            Some(&cancel),
        );

        assert!(result.success);
        assert_eq!(
            fs::metadata(destination.join("old.txt"))
                .unwrap()
                .modified()
                .unwrap(),
            modified
        );
    }

    #[test]
    fn paused_copy_waits_until_resumed() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"content");
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();
        let progress = Arc::new(JobProgress::default());
        progress.paused.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));

        let worker_progress = progress.clone();
        let worker_source = source.to_string_lossy().to_string();
        let worker_destination = destination.to_string_lossy().to_string();
        let worker = std::thread::spawn(move || {
            let _scope = ProgressScope::enter(worker_progress);
            copy_items_impl(
                vec![worker_source],
                worker_destination,
                None,
                None,
                Some(&cancel),
            )
        });

        std::thread::sleep(Duration::from_millis(300));
        assert!(!destination.join("a.txt").exists());
        progress.paused.store(false, Ordering::Relaxed);

        let (result, cancelled) = worker.join().unwrap();
        assert!(result.success && !cancelled);
        assert_eq!(read_file(&destination.join("a.txt")), b"content");
    }

    fn scoped_job<T: Send + 'static>(
        progress: Arc<JobProgress>,
        cancel: Arc<AtomicBool>,
        work: impl FnOnce(&Arc<AtomicBool>) -> T + Send + 'static,
    ) -> std::thread::JoinHandle<T> {
        std::thread::spawn(move || {
            let _scope = ProgressScope::enter(progress);
            work(&cancel)
        })
    }

    #[test]
    fn a_target_that_is_edited_during_the_transfer_is_not_replaced() {
        for is_move in [false, true] {
            let temp = tempdir().unwrap();
            let source = temp.path().join("source").join("a.txt");
            write_file(&source, b"new");
            let destination = temp.path().join("destination");
            let target = destination.join("a.txt");
            write_file(&target, b"old");
            set_modified(
                &target,
                SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000),
            );
            let progress = Arc::new(JobProgress::default());
            progress.paused.store(true, Ordering::Relaxed);
            let sources = vec![source.to_string_lossy().to_string()];
            let folder = destination.to_string_lossy().to_string();
            let worker = scoped_job(progress.clone(), Arc::default(), move |cancel| {
                let transfer = if is_move {
                    move_items_impl
                } else {
                    copy_items_impl
                };
                transfer(sources, folder, Some("replace".into()), None, Some(cancel))
            });

            std::thread::sleep(Duration::from_millis(300));
            write_file(&target, b"edited");
            progress.paused.store(false, Ordering::Relaxed);
            let (result, _) = worker.join().unwrap();

            assert!(!result.success, "move: {is_move}");
            assert!(result.error.unwrap().contains("it changed meanwhile"));
            assert_eq!(read_file(&target), b"edited");
            assert_eq!(read_file(&source), b"new");
            assert_eq!(listed_names(&destination), [os("a.txt")]);
        }
    }

    #[test]
    fn cancel_during_pause_stops_a_move_before_the_rename() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"content");
        let destination = temp.path().join("destination");
        fs::create_dir(&destination).unwrap();
        let progress = Arc::new(JobProgress::default());
        progress.paused.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let (worker_source, worker_destination) = (
            source.to_string_lossy().to_string(),
            destination.to_string_lossy().to_string(),
        );
        let worker = scoped_job(progress, cancel.clone(), move |cancel| {
            move_items_impl(
                vec![worker_source],
                worker_destination,
                None,
                None,
                Some(cancel),
            )
        });

        std::thread::sleep(Duration::from_millis(300));
        cancel.store(true, Ordering::Relaxed);
        let (_, cancelled) = worker.join().unwrap();

        assert!(cancelled);
        assert_eq!(read_file(&source), b"content");
        assert!(!destination.join("a.txt").exists());
    }

    #[test]
    fn a_move_never_replaces_an_existing_item() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        let dest = temp.path().join("b.txt");
        write_file(&source, b"new");
        write_file(&dest, b"old");

        assert!(move_entry(&source, &dest, &mut Moves::default()).is_err());
        let mut copied = CopiedForMove::default();
        assert!(copy_for_move(&source, &dest, &mut copied).is_err());
        assert!(copied.files.is_empty());
        assert_eq!(read_file(&dest), b"old");
        assert_eq!(read_file(&source), b"new");
    }

    #[test]
    fn a_copied_move_keeps_a_taken_target_and_deletes_sources_last() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        write_file(&source.join("a.txt"), b"a");
        write_file(&source.join("sub").join("b.txt"), b"b");
        let taken = temp.path().join("taken");
        write_file(&taken.join("a.txt"), b"other");

        let mut refused = CopiedForMove::default();
        assert!(copy_for_move(&source, &taken, &mut refused).is_err());
        assert!(refused.files.is_empty() && refused.folders.is_empty());
        assert_eq!(read_file(&taken.join("a.txt")), b"other");

        let target = temp.path().join("moved");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();
        assert_eq!(read_file(&source.join("a.txt")), b"a");
        delete_moved_sources(&copied, &source, &target, &mut Vec::new()).unwrap();
        assert!(!source.exists());
        assert_eq!(read_file(&target.join("sub").join("b.txt")), b"b");
    }

    #[test]
    fn a_copied_move_keeps_a_source_that_changed_or_was_swapped() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        let changed = source.join("changed.txt");
        let swapped = source.join("swapped.txt");
        let unchanged = source.join("unchanged.txt");
        let lost = source.join("lost.txt");
        for file in [&changed, &swapped, &unchanged, &lost] {
            write_file(file, b"one");
        }
        let target = temp.path().join("moved");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();

        write_file(&changed, b"two!");
        let modified = fs::metadata(&swapped).unwrap().modified().unwrap();
        // Keep the old file alive, so the new one cannot reuse its inode.
        fs::rename(&swapped, temp.path().join("old-swapped.txt")).unwrap();
        write_file(&swapped, b"one");
        set_modified(&swapped, modified);
        // A copy that is gone from the target keeps its source.
        fs::remove_file(target.join("lost.txt")).unwrap();

        // A failed move still reports the file it did move, and keeps the source folder.
        let mut moves = Moves::default();
        finish_move(StagedMove::Copied(copied), &source, &target, &mut moves);
        moves.finish();
        assert_eq!(moves.errors.len(), 1);
        assert_eq!(read_file(&changed), b"two!");
        assert_eq!(read_file(&swapped), b"one");
        assert_eq!(read_file(&lost), b"one");
        assert!(!unchanged.exists());
        assert_eq!(
            moves.paths,
            [moved_path_pair(&unchanged, &target.join("unchanged.txt"))]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn nothing_is_copied_or_deleted_when_the_server_does_not_answer() {
        use crate::utils::SERVERS_AWAY;

        let temp = tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let source = root.join("folder");
        let file = source.join("a.txt");
        write_file(&file, b"a");
        let target = root.join("moved");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();

        // Only the source: the copy is in place, so its own check stops the delete.
        SERVERS_AWAY.lock().unwrap().push(source.clone());
        assert_eq!(copy_stamp(&target.join("a.txt")).unwrap().size, 1);
        assert!(source_stamp(&file).is_err());
        let mut moved = Vec::new();
        let error = delete_moved_sources(&copied, &source, &target, &mut moved).unwrap_err();
        assert!(
            error.contains("it cannot be checked, so it was kept"),
            "{error}"
        );
        assert!(moved.is_empty());
        assert_eq!(read_file(&file), b"a");

        let again = root.join("again");
        assert!(copy_for_move(&source, &again, &mut CopiedForMove::default()).is_err());
        assert!(!again.join("a.txt").exists());
        assert!(copy_leaf(&file, &root.join("copy")).is_err());
        assert!(!root.join("copy").exists());

        SERVERS_AWAY.lock().unwrap().push(target.join("a.txt"));
        assert!(copy_stamp(&target.join("a.txt")).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_target_is_not_replaced_when_the_server_does_not_answer_for_the_copy() {
        use std::os::unix::fs::MetadataExt;

        let temp = tempdir().unwrap();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
            return;
        };
        let volume = |path: &Path| fs::metadata(path).unwrap().dev();
        if volume(temp.path()) == volume(other.path()) {
            return;
        }
        let source = temp.path().join("a.txt");
        let dest = other.path().join("a.txt");
        write_file(&source, b"new");
        write_file(&dest, b"old");
        let mut moves = Moves::default();

        let away = other.path().to_path_buf();
        crate::utils::SERVERS_AWAY
            .lock()
            .unwrap()
            .push(away.clone());
        assert!(move_replacing(&source, &dest, &mut moves).is_err());
        assert_eq!(read_file(&source), b"new");
        assert_eq!(read_file(&dest), b"old");
        assert_eq!(listed_names(other.path()), [os("a.txt")]);
        assert!(moves.paths.is_empty());

        let mut servers = crate::utils::SERVERS_AWAY.lock().unwrap();
        servers.retain(|folder| *folder != away);
        drop(servers);
        move_replacing(&source, &dest, &mut moves).unwrap();
        moves.finish();
        assert_eq!(read_file(&dest), b"new");
        assert!(!source.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_with_another_size_than_the_source_is_not_moved() {
        // The system reports no size for this file, but it has content.
        let temp = tempdir().unwrap();
        let target = temp.path().join("version");
        let error = copy_for_move(
            Path::new("/proc/version"),
            &target,
            &mut CopiedForMove::default(),
        )
        .unwrap_err();
        assert!(error.contains("was not copied completely"), "{error}");
    }

    #[test]
    fn a_source_that_turned_into_a_folder_is_not_deleted() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"a");
        let target = temp.path().join("moved.txt");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();

        BEFORE_DELETE.set(Some(|path| {
            fs::remove_file(path).unwrap();
            write_file(&path.join("someone.txt"), b"theirs");
        }));
        assert!(delete_moved_sources(&copied, &source, &target, &mut Vec::new()).is_err());

        assert_eq!(read_file(&source.join("someone.txt")), b"theirs");
        assert_eq!(read_file(&target), b"a");
    }

    #[test]
    fn a_source_stays_when_its_copy_was_edited_or_swapped() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        for name in ["edited.txt", "folder.txt", "same.txt"] {
            write_file(&source.join(name), b"one");
            set_modified(
                &source.join(name),
                SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000),
            );
        }
        let target = temp.path().join("moved");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();

        // The same size, so only the time tells.
        write_file(&target.join("edited.txt"), b"two");
        fs::remove_file(target.join("folder.txt")).unwrap();
        fs::create_dir(target.join("folder.txt")).unwrap();

        let mut moved = Vec::new();
        assert!(delete_moved_sources(&copied, &source, &target, &mut moved).is_err());
        assert_eq!(read_file(&source.join("edited.txt")), b"one");
        assert_eq!(read_file(&source.join("folder.txt")), b"one");
        assert_eq!(read_file(&target.join("edited.txt")), b"two");
        assert!(!source.join("same.txt").exists());
        assert_eq!(moved.len(), 1);
    }

    /// Two folders on different drives, None where a test may use only one.
    #[cfg(target_os = "linux")]
    fn two_drives() -> Option<(tempfile::TempDir, tempfile::TempDir)> {
        use std::os::unix::fs::MetadataExt;

        let temp = tempdir().unwrap();
        let other = tempfile::tempdir_in("/dev/shm").ok()?;
        let volume = |path: &Path| fs::metadata(path).unwrap().dev();
        (volume(temp.path()) != volume(other.path())).then_some((temp, other))
    }

    #[cfg(target_os = "linux")]
    fn move_all(sources: &[PathBuf], dest: &Path, merge: bool) -> FileOperationResult {
        let sources = sources
            .iter()
            .map(|path| path.to_string_lossy().to_string())
            .collect();
        let dest = dest.to_string_lossy().to_string();
        move_items_impl(sources, dest, None, merge.then(Vec::new), None).0
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sources_stay_when_the_drive_reports_a_write_error() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let sources: Vec<_> = ["a.txt", "b.txt"].map(|name| temp.path().join(name)).into();
        for source in &sources {
            write_file(source, b"text");
        }

        SYNC_ERROR.set(Some(libc::EIO));
        let result = move_all(&sources, other.path(), false);
        assert!(!result.success);
        assert_eq!(result.copied_count, Some(0));
        assert!(result.moved_paths.is_empty());
        let error = result.error.unwrap();
        assert!(
            error.contains("the drive did not confirm its copy"),
            "{error}"
        );
        for source in &sources {
            assert_eq!(read_file(source), b"text");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_that_fails_on_close_is_not_a_copy() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let source = temp.path().join("a.txt");
        write_file(&source, b"text");
        let copy = other.path().join("a.txt");

        CLOSE_ERROR.set(Some(libc::ENOSPC));
        assert!(copy_leaf(&source, &copy).is_err());
        assert!(!copy.exists());

        CLOSE_ERROR.set(Some(libc::ENOSPC));
        assert!(!move_all(&[source.clone()], other.path(), false).success);
        assert_eq!(read_file(&source), b"text");
        assert!(!copy.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn items_that_wait_for_the_drive_together_are_all_moved_and_reported() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let file = temp.path().join("a.txt");
        let folder = temp.path().join("folder");
        write_file(&file, b"a");
        write_file(&folder.join("sub").join("b.txt"), b"b");
        let result = move_all(&[file.clone(), folder.clone()], other.path(), false);
        assert!(result.success, "{:?}", result.error);
        assert_eq!(result.copied_count, Some(2));
        let pairs = [&file, &folder]
            .map(|path| moved_path_pair(path, &other.path().join(path.file_name().unwrap())));
        assert_eq!(result.moved_paths, pairs);
        assert!(!file.exists() && !folder.exists());

        // A merge removes the source folders once the files in them are gone.
        write_file(&folder.join("sub").join("c.txt"), b"c");
        write_file(&folder.join("d.txt"), b"d");
        write_file(&file, b"again");
        let late = temp.path().join("late.txt");
        write_file(&late, b"late");
        let result = move_all(&[folder.clone(), late.clone()], other.path(), true);
        assert!(result.success, "{:?}", result.error);
        assert_eq!(result.copied_count, Some(2));
        assert!(!folder.exists() && !late.exists());
        let folder_pair = moved_path_pair(&folder, &other.path().join("folder"));
        assert!(result.moved_paths.contains(&folder_pair));
        for (path, text) in [("sub/b.txt", b"b"), ("sub/c.txt", b"c"), ("d.txt", b"d")] {
            assert_eq!(read_file(&other.path().join("folder").join(path)), text);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_cancelled_move_leaves_what_someone_else_put_into_the_copy() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let source = temp.path().join("folder");
        for index in 0..3000 {
            write_file(&source.join(format!("{index}.txt")), b"mine");
        }
        let copy = other.path().join("folder");
        let cancel = Arc::new(AtomicBool::new(false));
        let someone = std::thread::spawn({
            let (copy, cancel) = (copy.clone(), cancel.clone());
            move || {
                while fs::read_dir(copy.parent().unwrap()).unwrap().count() == 0 {
                    std::thread::yield_now();
                }
                write_file(&copy.join("theirs").join("note.txt"), b"theirs");
                cancel.store(true, Ordering::Relaxed);
            }
        });

        let (result, cancelled) = move_items_impl(
            vec![source.to_string_lossy().to_string()],
            other.path().to_string_lossy().to_string(),
            None,
            None,
            Some(&cancel),
        );
        someone.join().unwrap();

        assert!(cancelled);
        assert!(result.moved_paths.is_empty());
        assert_eq!(fs::read_dir(&source).unwrap().count(), 3000);
        assert_eq!(read_file(&copy.join("theirs").join("note.txt")), b"theirs");
        // Only what this move made is gone.
        assert_eq!(listed_names(&copy), [os("theirs")]);
        assert_eq!(listed_names(other.path()), [os("folder")]);
    }

    #[test]
    fn taking_a_copy_back_leaves_what_it_did_not_make() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        write_file(&source.join("a.txt"), b"a");
        write_file(&source.join("sub").join("b.txt"), b"b");
        let copy = temp.path().join("copy");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &copy, &mut copied).unwrap();
        write_file(&copy.join("sub").join("theirs.txt"), b"theirs");
        write_file(&copy.join("a.txt"), b"edited");

        let kept = copied.remove_copies(&copy).unwrap_err();
        assert!(kept.contains("was not removed"), "{kept}");
        assert_eq!(read_file(&copy.join("sub").join("theirs.txt")), b"theirs");
        assert_eq!(read_file(&copy.join("a.txt")), b"edited");
        assert!(!copy.join("sub").join("b.txt").exists());
        assert_eq!(read_file(&source.join("a.txt")), b"a");
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_that_became_a_link_to_the_source_does_not_cost_the_source() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        write_file(&source.join("a.txt"), b"a");
        let copy = temp.path().join("copy");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &copy, &mut copied).unwrap();
        fs::remove_dir_all(&copy).unwrap();
        std::os::unix::fs::symlink(&source, &copy).unwrap();

        assert!(delete_moved_sources(&copied, &source, &copy, &mut Vec::new()).is_err());
        assert!(copied.remove_copies(&copy).is_err());
        assert_eq!(read_file(&source.join("a.txt")), b"a");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_kept_when_its_target_folder_became_a_link_to_the_source_folder() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("from").join("a.txt");
        write_file(&source, b"a");
        let folder = temp.path().join("to");
        fs::create_dir(&folder).unwrap();
        let copy = folder.join("a.txt");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &copy, &mut copied).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        std::os::unix::fs::symlink(source.parent().unwrap(), &folder).unwrap();

        assert!(delete_moved_sources(&copied, &source, &copy, &mut Vec::new()).is_err());
        assert!(copied.remove_copies(&copy).is_err());
        assert_eq!(read_file(&source), b"a");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_arrived_as_a_folder_is_taken_back_and_its_source_stays() {
        let temp = tempdir().unwrap();
        let content = temp.path().join("content");
        write_file(&content.join("a.txt"), b"a");
        let source = temp.path().join("folder");
        fs::create_dir(&source).unwrap();
        std::os::unix::fs::symlink(&content, source.join("link")).unwrap();
        // As on a FAT stick, which cannot hold a link.
        let copy = temp.path().join("copy");
        fs::create_dir(&copy).unwrap();
        copy_dir_recursive(&content, &copy.join("link")).unwrap();
        let copied = CopiedForMove {
            files: vec![CopiedFile {
                path: PathBuf::from("link"),
                source: source_stamp(&source.join("link")).unwrap(),
                copy: None,
                unconfirmed: None,
                number: None,
            }],
            folders: vec![PathBuf::new()],
            keeps_numbers: false,
        };

        assert!(delete_moved_sources(&copied, &source, &copy, &mut Vec::new()).is_err());
        assert!(path_entry_exists(&source.join("link")));
        copied.remove_copies(&copy).unwrap();
        assert!(!copy.exists());
        assert_eq!(read_file(&content.join("a.txt")), b"a");
    }

    /// The second of two files is edited while the first one is on its way.
    #[test]
    fn a_target_whose_turn_comes_later_is_not_replaced_after_an_edit() {
        for (is_move, by_path) in [(false, false), (false, true), (true, false), (true, true)] {
            let temp = tempdir().unwrap();
            let destination = temp.path().join("destination");
            let names = ["a.txt", "b.txt"];
            let mut sources = Vec::new();
            for name in names {
                let source = temp.path().join("source").join(name);
                write_file(&source, b"new");
                write_file(&destination.join(name), b"old");
                sources.push(source.to_string_lossy().to_string());
            }
            let resolutions = names.map(|name| PathResolution {
                destination_path: destination.join(name).to_string_lossy().to_string(),
                resolution: "replace".to_string(),
            });
            let progress = Arc::new(JobProgress::default());
            progress.paused.store(true, Ordering::Relaxed);
            let folder = destination.to_string_lossy().to_string();
            let worker = scoped_job(progress.clone(), Arc::default(), move |cancel| {
                let transfer = if is_move {
                    move_items_impl
                } else {
                    copy_items_impl
                };
                let (all, each) = if by_path {
                    (None, Some(Vec::from(resolutions)))
                } else {
                    (Some("replace".to_string()), None)
                };
                transfer(sources, folder, all, each, Some(cancel)).0
            });
            std::thread::sleep(Duration::from_millis(300));
            write_file(&destination.join("b.txt"), b"edited");
            progress.paused.store(false, Ordering::Relaxed);
            let result = worker.join().unwrap();

            assert!(!result.success, "move {is_move}, by path {by_path}");
            assert_eq!(read_file(&destination.join("a.txt")), b"new");
            assert_eq!(read_file(&destination.join("b.txt")), b"edited");
            assert_eq!(read_file(&temp.path().join("source").join("b.txt")), b"new");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_source_stays_when_another_file_with_the_same_size_and_time_took_the_place() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let source = temp.path().join("a.txt");
        write_file(&source, b"one");
        let mut moves = Moves::default();
        let dest = other.path().join("a.txt");
        move_entry(&source, &dest, &mut moves).unwrap();
        let modified = fs::metadata(&dest).unwrap().modified().unwrap();
        fs::rename(&dest, other.path().join("away.txt")).unwrap();
        write_file(&dest, b"two");
        set_modified(&dest, modified);

        moves.finish();
        assert_eq!(moves.errors.len(), 1);
        assert_eq!(read_file(&source), b"one");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_cancel_during_a_pause_ends_the_job_and_tells_what_failed() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let first = temp.path().join("a.txt");
        write_file(&first, b"a");
        // Large enough that the pause comes while it is copied.
        let second = temp.path().join("b.bin");
        write_file(&second, &vec![7; 96 * 1024 * 1024]);
        let progress = Arc::new(JobProgress::default());
        let cancel = Arc::new(AtomicBool::new(false));
        let sources = [&first, &second].map(|path| path.to_string_lossy().to_string());
        let folder = other.path().to_string_lossy().to_string();
        let worker = scoped_job(progress.clone(), cancel.clone(), move |cancel| {
            SYNC_ERROR.set(Some(libc::EIO));
            move_items_impl(sources.to_vec(), folder, None, None, Some(cancel))
        });
        while !other.path().join("a.txt").exists() {
            std::thread::yield_now();
        }
        progress.paused.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(150));
        cancel.store(true, Ordering::Relaxed);
        for _ in 0..100 {
            if worker.is_finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(worker.is_finished(), "still waits for the end of the pause");

        let (result, cancelled) = worker.join().unwrap();
        assert!(cancelled);
        let error = result.error.unwrap();
        assert!(
            error.contains("the drive did not confirm its copy"),
            "{error}"
        );
        assert_eq!(read_file(&first), b"a");
        assert!(second.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_partial_copy_that_cannot_be_removed_is_told() {
        use std::os::unix::fs::PermissionsExt;

        let Some((temp, other)) = two_drives() else {
            return;
        };
        let source = temp.path().join("a.bin");
        write_file(&source, &vec![7; 96 * 1024 * 1024]);
        let target = other.path().join("target");
        fs::create_dir(&target).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let sources = vec![source.to_string_lossy().to_string()];
        let folder = target.to_string_lossy().to_string();
        let worker = scoped_job(Arc::default(), cancel.clone(), move |cancel| {
            move_items_impl(sources, folder, None, None, Some(cancel)).0
        });
        while fs::read_dir(&target).unwrap().count() == 0 && !worker.is_finished() {
            std::thread::yield_now();
        }
        // The folder takes no changes any more, like a drive that went read-only.
        fs::set_permissions(&target, fs::Permissions::from_mode(0o500)).unwrap();
        cancel.store(true, Ordering::Relaxed);
        let result = worker.join().unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();

        assert!(source.exists());
        // Root may still change the folder.
        if fs::read_dir(&target).unwrap().count() > 0 {
            assert!(result.error.unwrap().contains("was not removed"));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_source_stays_when_a_file_of_the_same_size_took_the_place_during_the_copy() {
        const SIZE: usize = 96 * 1024 * 1024;
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let source = temp.path().join("a.bin");
        write_file(&source, &vec![7; SIZE]);
        let sources = vec![source.to_string_lossy().to_string()];
        let folder = other.path().to_string_lossy().to_string();
        let progress = Arc::new(JobProgress::default());
        let worker = scoped_job(progress.clone(), Arc::default(), move |cancel| {
            move_items_impl(sources, folder, None, None, Some(cancel)).0
        });
        let temporary = loop {
            if let Some(entry) = fs::read_dir(other.path()).unwrap().next() {
                // The copy waits after its next part.
                progress.paused.store(true, Ordering::Relaxed);
                break entry.unwrap().path();
            }
            assert!(!worker.is_finished());
        };
        fs::remove_file(&temporary).unwrap();
        let foreign = fs::File::create(&temporary).unwrap();
        foreign.set_len(SIZE as u64).unwrap();
        // It came before the end of the copy, or the test shows nothing.
        let in_time = !worker.is_finished();
        progress.paused.store(false, Ordering::Relaxed);
        let result = worker.join().unwrap();
        assert!(in_time);
        assert!(!result.success);
        assert_eq!(fs::metadata(&source).unwrap().len(), SIZE as u64);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_wait_for_a_drive_never_uses_a_file_of_another_one() {
        use std::os::unix::fs::MetadataExt;

        let Some((temp, other)) = two_drives() else {
            return;
        };
        let (here, there) = (temp.path().join("a.txt"), other.path().join("b.txt"));
        write_file(&here, b"a");
        write_file(&there, b"b");
        // The folder of the second drive could not be opened.
        let drives = WrittenDrives {
            drives: vec![(fs::metadata(&there).unwrap().dev(), None)],
            patience: None,
        };
        assert!(drives.sync(&[here.clone()]).is_err());
        assert!(drives.sync(&[here, there]).is_ok());
    }

    #[test]
    fn a_failed_move_never_removes_a_folder_that_was_there() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"a");
        let foreign = temp.path().join("copy");
        write_file(&foreign.join("precious.txt"), b"precious");
        assert!(copy_for_move(&source, &foreign, &mut CopiedForMove::default()).is_err());
        assert_eq!(read_file(&foreign.join("precious.txt")), b"precious");
        assert_eq!(read_file(&source), b"a");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_target_that_could_not_be_checked_at_the_start_is_not_replaced() {
        use crate::utils::SERVERS_AWAY;

        let temp = tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let (source, dest) = (root.join("a.txt"), root.join("folder").join("a.txt"));
        write_file(&source, b"new");
        write_file(&dest, b"old");
        SERVERS_AWAY.lock().unwrap().push(dest.clone());
        note_agreed_targets([dest.clone()]);
        SERVERS_AWAY.lock().unwrap().retain(|path| *path != dest);
        write_file(&dest, b"edited");
        assert!(copy_replacing(&source, &dest, &mut Vec::new()).is_err());
        assert_eq!(read_file(&dest), b"edited");
    }

    #[test]
    fn a_cancel_during_the_deletes_gives_one_message() {
        let temp = tempdir().unwrap();
        let mut moves = Moves::default();
        for index in 0..5 {
            let source = temp.path().join(format!("{index}.txt"));
            write_file(&source, b"a");
            let dest = temp.path().join(format!("moved-{index}.txt"));
            let mut copied = CopiedForMove::default();
            copy_for_move(&source, &dest, &mut copied).unwrap();
            finish_move(StagedMove::Copied(copied), &source, &dest, &mut moves);
        }
        let _scope = CancelScope::enter(Some(&Arc::new(AtomicBool::new(true))));
        moves.finish();
        assert_eq!(moves.warnings.len(), 1);
        assert!(
            moves.warnings[0].contains("0.txt and 4 more"),
            "{}",
            moves.warnings[0]
        );
        assert!(temp.path().join("4.txt").exists());
    }

    #[test]
    fn source_folders_come_back_when_one_of_them_cannot_go() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        write_file(&source.join("sub").join("a.txt"), b"a");
        let target = temp.path().join("moved");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();
        write_file(&source.join("late.txt"), b"late");

        let mut moved = Vec::new();
        assert!(delete_moved_sources(&copied, &source, &target, &mut moved).is_err());
        // An undo moves the file back into its folder.
        assert_eq!(moved.len(), 1);
        assert!(source.join("sub").is_dir());
        assert_eq!(read_file(&source.join("late.txt")), b"late");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_cancelled_copy_does_not_remove_another_file_with_its_name() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"mine");
        let dest = temp.path().join("b.txt");
        let file = File::create(&dest).unwrap();
        fs::rename(&dest, temp.path().join("moved-away.txt")).unwrap();
        write_file(&dest, b"theirs");
        remove_partial_copy(file_identity(&file), &dest);
        assert_eq!(read_file(&dest), b"theirs");

        let own = temp.path().join("c.txt");
        let file = File::create(&own).unwrap();
        remove_partial_copy(file_identity(&file), &own);
        assert!(!own.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_is_not_visible_before_it_is_complete() {
        let Some((temp, other)) = two_drives() else {
            return;
        };
        let source = temp.path().join("a.bin");
        write_file(&source, &vec![7; 48 * 1024 * 1024]);
        let progress = Arc::new(JobProgress::default());
        let (sources, folder) = (
            vec![source.to_string_lossy().to_string()],
            other.path().to_string_lossy().to_string(),
        );
        let worker = scoped_job(progress.clone(), Arc::default(), move |cancel| {
            move_items_impl(sources, folder, None, None, Some(cancel)).0
        });
        while fs::read_dir(other.path()).unwrap().count() == 0 && !worker.is_finished() {
            std::thread::yield_now();
        }
        progress.paused.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));
        // Another program saves under the name that the move is going to use.
        let target = other.path().join("a.bin");
        let was_complete = target.exists();
        if !was_complete {
            write_file(&target, b"theirs");
        }
        progress.paused.store(false, Ordering::Relaxed);
        let result = worker.join().unwrap();
        if was_complete {
            return;
        }

        assert!(!result.success);
        assert_eq!(read_file(&target), b"theirs");
        assert_eq!(fs::metadata(&source).unwrap().len(), 48 * 1024 * 1024);
        assert_eq!(listed_names(other.path()), [os("a.bin")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_copied_move_deletes_every_name_of_a_hard_linked_file() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("folder");
        write_file(&source.join("a.txt"), b"a");
        fs::hard_link(source.join("a.txt"), source.join("b.txt")).unwrap();
        let target = temp.path().join("moved");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &target, &mut copied).unwrap();

        delete_moved_sources(&copied, &source, &target, &mut Vec::new()).unwrap();

        assert!(!source.exists());
        assert_eq!(read_file(&target.join("b.txt")), b"a");
    }

    #[test]
    fn a_merge_that_fails_reports_the_items_it_moved() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source").join("folder");
        let target = temp.path().join("target");
        for index in 0..8 {
            write_file(&source.join(format!("a{index}.txt")), b"a");
        }
        write_file(&source.join("bad"), b"file");
        write_file(&target.join("folder").join("bad").join("keep.txt"), b"keep");
        let resolutions = vec![PathResolution {
            destination_path: target
                .join("folder")
                .join("bad")
                .to_string_lossy()
                .to_string(),
            resolution: "replace".to_string(),
        }];

        let (result, _) = move_items_impl(
            vec![source.to_string_lossy().to_string()],
            target.to_string_lossy().to_string(),
            None,
            Some(resolutions),
            None,
        );

        assert!(!result.success);
        for index in 0..8 {
            let name = format!("a{index}.txt");
            let from = normalize_path(&source.join(&name).to_string_lossy());
            let reported = result.moved_paths.iter().any(|pair| pair.from == from);
            assert_eq!(reported, !source.join(&name).exists(), "{name}");
        }
        assert_eq!(
            read_file(&target.join("folder").join("bad").join("keep.txt")),
            b"keep"
        );
    }

    #[test]
    fn a_cancel_stops_before_any_source_is_deleted() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"a");
        let mut copied = CopiedForMove::default();
        copy_for_move(&source, &temp.path().join("b.txt"), &mut copied).unwrap();

        let cancel = Arc::new(AtomicBool::new(true));
        let _scope = CancelScope::enter(Some(&cancel));
        assert_eq!(
            delete_moved_sources(
                &copied,
                &source,
                &temp.path().join("b.txt"),
                &mut Vec::new()
            ),
            Err(CANCELLED_MESSAGE.to_string())
        );
        assert_eq!(read_file(&source), b"a");
    }

    #[test]
    fn a_folder_replace_keeps_the_old_folder_until_the_new_one_is_in_place() {
        let temp = tempdir().unwrap();
        let dest = temp.path().join("folder");
        write_file(&dest.join("old.txt"), b"old");
        let temporary = temp.path().join("staged");
        write_file(&temporary.join("new.txt"), b"new");

        assert_eq!(publish_replacement(&temporary, &dest, true, None), Ok(None));

        assert_eq!(read_file(&dest.join("new.txt")), b"new");
        assert!(!dest.join("old.txt").exists());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_replace_refuses_a_destination_that_changed_its_kind() {
        let temp = tempdir().unwrap();
        let dest = temp.path().join("item");
        write_file(&dest.join("keep.txt"), b"keep");
        let temporary = temp.path().join("staged");
        write_file(&temporary, b"file");

        assert!(publish_replacement(&temporary, &dest, false, None).is_err());
        assert_eq!(read_file(&dest.join("keep.txt")), b"keep");
        assert_eq!(read_file(&temporary), b"file");
    }

    #[cfg(unix)]
    #[test]
    fn a_replace_whose_old_folder_stays_is_done_with_a_warning() {
        use std::os::unix::fs::PermissionsExt;

        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let temp = tempdir().unwrap();
        let source = temp.path().join("source").join("folder");
        write_file(&source.join("new.txt"), b"new");
        let destination = temp.path().join("destination");
        let locked = destination.join("folder").join("locked");
        write_file(&locked.join("old.txt"), b"old");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();

        let (result, _) = move_items_impl(
            vec![source.to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
            Some("replace".to_string()),
            None,
            None,
        );

        let left_over: Vec<_> = fs::read_dir(&destination)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.file_name() != Some(OsStr::new("folder")))
            .collect();
        for path in &left_over {
            let _ = fs::set_permissions(path.join("locked"), fs::Permissions::from_mode(0o755));
        }
        assert!(result.success);
        assert!(result.error.unwrap().contains("could not be removed"));
        assert_eq!(
            result.moved_paths,
            [moved_path_pair(&source, &destination.join("folder"))]
        );
        assert_eq!(
            read_file(&destination.join("folder").join("new.txt")),
            b"new"
        );
        assert!(!source.exists());
        assert_eq!(left_over.len(), 1);
    }

    #[test]
    fn a_cancel_stops_a_tree_of_empty_folders() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("tree");
        fs::create_dir_all(source.join("a").join("b")).unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        let _scope = CancelScope::enter(Some(&cancel));

        assert_eq!(
            copy_dir_recursive(&source, &temp.path().join("copy")),
            Err(CANCELLED_MESSAGE.to_string())
        );
        assert!(!temp.path().join("copy").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_system_without_hard_links_falls_back_to_a_checked_rename() {
        for code in [libc::EPERM, libc::ENOSYS, libc::EOPNOTSUPP, libc::EXDEV] {
            assert!(hard_links_unsupported(&std::io::Error::from_raw_os_error(
                code
            )));
        }
        assert!(!hard_links_unsupported(&std::io::Error::from_raw_os_error(
            libc::EEXIST
        )));
    }

    #[test]
    fn a_staged_move_goes_back_to_its_source() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("a.txt");
        write_file(&source, b"a");
        let temporary = temp.path().join("staged");

        let staged = stage_move(&source, &temporary, &mut Moves::default()).unwrap();
        unstage_move(staged, &source, &temporary, false).unwrap();

        assert_eq!(read_file(&source), b"a");
        assert!(!temporary.exists());
    }

    #[test]
    fn failed_verification_job_counts_the_remaining_sources_as_skipped() {
        let temp = tempdir().unwrap();
        let next = temp.path().join("next");
        write_file(&next, b"keep");
        let _scope = ProgressScope::enter(Arc::new(JobProgress {
            verification: Some(Default::default()),
            ..JobProgress::default()
        }));
        let (result, cancelled) = copy_items_impl(
            vec![
                temp.path().join("missing").to_string_lossy().into_owned(),
                next.to_string_lossy().into_owned(),
            ],
            temp.path().to_string_lossy().into_owned(),
            None,
            None,
            None,
        );
        assert!(!cancelled && !result.success);
        assert!(result
            .error
            .unwrap()
            .starts_with("Source path does not exist"));
        assert_eq!(result.skipped_count, Some(1));
        assert_eq!(result.copied_count, Some(0));
    }

    #[test]
    fn cancelled_replace_keeps_the_old_file() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source").join("report.txt");
        write_file(&source, b"new");
        let destination = temp.path().join("destination");
        write_file(&destination.join("report.txt"), b"old");
        let progress = Arc::new(JobProgress::default());
        progress.paused.store(true, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let (worker_source, worker_destination) = (
            source.to_string_lossy().to_string(),
            destination.to_string_lossy().to_string(),
        );
        let worker = scoped_job(progress, cancel.clone(), move |cancel| {
            copy_items_impl(
                vec![worker_source],
                worker_destination,
                Some("replace".to_string()),
                None,
                Some(cancel),
            )
        });

        std::thread::sleep(Duration::from_millis(300));
        cancel.store(true, Ordering::Relaxed);
        let (_, cancelled) = worker.join().unwrap();

        assert!(cancelled);
        assert_eq!(read_file(&destination.join("report.txt")), b"old");
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }

    #[test]
    fn replace_swaps_in_the_finished_copy() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source").join("report.txt");
        write_file(&source, b"new");
        let destination = temp.path().join("destination");
        write_file(&destination.join("report.txt"), b"old");

        let result = copy_items_blocking(
            vec![source.to_string_lossy().to_string()],
            destination.to_string_lossy().to_string(),
            Some("replace".to_string()),
            None,
        );

        assert!(result.success);
        assert_eq!(read_file(&destination.join("report.txt")), b"new");
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }

    #[test]
    fn a_file_and_a_folder_never_replace_each_other() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("source");
        write_file(&source.join("item"), b"file");
        fs::create_dir_all(source.join("folder")).unwrap();
        let target = temp.path().join("target");
        write_file(&target.join("item").join("keep.txt"), b"keep");
        write_file(&target.join("folder"), b"keep");
        let replace = |name: &str| PathResolution {
            destination_path: target.join(name).to_string_lossy().to_string(),
            resolution: "replace".to_string(),
        };

        for move_items_too in [false, true] {
            let sources = ["item", "folder"]
                .iter()
                .map(|name| source.join(name).to_string_lossy().to_string())
                .collect();
            let resolutions = Some(vec![replace("item"), replace("folder")]);
            let destination = target.to_string_lossy().to_string();
            let result = if move_items_too {
                move_items(sources, destination, None, resolutions)
            } else {
                copy_items_blocking(sources, destination, None, resolutions)
            };

            assert!(!result.success);
            assert_eq!(read_file(&target.join("item").join("keep.txt")), b"keep");
            assert_eq!(read_file(&target.join("folder")), b"keep");
            assert_eq!(read_file(&source.join("item")), b"file");
        }
    }

    #[test]
    fn folder_fingerprint_notices_an_edit_inside() {
        let temp = tempdir().unwrap();
        let folder = temp.path().join("folder");
        let file = folder.join("sub").join("a.txt");
        write_file(&file, b"one");
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        set_modified(&file, time);
        let before = path_fingerprint(&folder).unwrap();
        assert_eq!((before.entries, before.size), (2, 3));

        write_file(&file, b"two");
        set_modified(&file, time + Duration::from_secs(100));

        assert_ne!(path_fingerprint(&folder), Some(before));
    }

    #[cfg(unix)]
    #[test]
    fn folder_fingerprint_notices_a_rename_and_an_unreadable_part() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempdir().unwrap();
        let folder = temp.path().join("folder");
        write_file(&folder.join("a.txt"), b"one");
        let before = path_fingerprint(&folder).unwrap();
        assert!(before.complete);

        fs::rename(folder.join("a.txt"), folder.join("b.txt")).unwrap();
        let renamed = path_fingerprint(&folder).unwrap();
        assert_ne!(renamed.digest, before.digest);

        let locked = folder.join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable = path_fingerprint(&folder).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!unreadable.complete);
    }

    #[test]
    fn create_item_marks_a_taken_name() {
        let temp = tempdir().unwrap();
        let directory = temp.path().to_string_lossy().to_string();
        write_file(&temp.path().join("New file"), b"");

        let taken = create_item_blocking(directory.clone(), "New file".into(), false);
        let invalid = create_item_blocking(directory, "a/b".into(), false);

        assert!(taken.error.unwrap().starts_with(CREATE_EXISTS_PREFIX));
        assert!(!invalid.error.unwrap().starts_with(CREATE_EXISTS_PREFIX));
    }

    #[test]
    fn windows_names_reject_devices_and_trailing_dots() {
        for name in [
            "CON", "nul.txt", "Com1", "LPT9.log", "name.", "name ", "a:b", "a|b",
        ] {
            assert!(!is_allowed_windows_name(name), "{name}");
        }
        for name in ["CONSOLE", "com10", "report.txt", ".hidden", "LPT"] {
            assert!(is_allowed_windows_name(name), "{name}");
        }
    }

    #[test]
    fn fingerprints_report_missing_paths_and_changes() {
        let temp = tempdir().unwrap();
        let file = temp.path().join("a.txt");
        write_file(&file, b"one");
        let before = path_fingerprint(&file).unwrap();

        assert!(!before.is_dir);
        assert_eq!(before.size, 3);
        assert_eq!(path_fingerprint(&temp.path().join("missing")), None);

        write_file(&file, b"three");
        assert_ne!(path_fingerprint(&file), Some(before));
    }

    #[test]
    fn a_folder_fingerprint_follows_its_contents_not_its_own_time() {
        let temp = tempdir().unwrap();
        let folder = temp.path().join("folder");
        write_file(&folder.join("kept.txt"), b"kept");
        let before = path_fingerprint(&folder).unwrap();

        let child = folder.join("new.txt");
        write_file(&child, b"new");
        assert_ne!(path_fingerprint(&folder).as_ref(), Some(&before));
        fs::remove_file(&child).unwrap();
        assert_eq!(path_fingerprint(&folder), Some(before));
    }

    #[test]
    fn a_fingerprint_notices_another_file_with_the_same_size_and_time() {
        let temp = tempdir().unwrap();
        let file = temp.path().join("a.txt");
        let other = temp.path().join("b.txt");
        write_file(&file, b"one");
        write_file(&other, b"one");
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        set_modified(&other, modified);
        let before = path_fingerprint(&file).unwrap();

        fs::rename(&other, &file).unwrap();

        assert_ne!(path_fingerprint(&file), Some(before));
    }

    #[test]
    fn a_copy_with_the_same_time_differs_only_in_identity() {
        let temp = tempdir().unwrap();
        let original = temp.path().join("one").join("a.txt");
        let copy = temp.path().join("two").join("a.txt");
        write_file(&original, b"one");
        write_file(&copy, b"one");
        let modified = fs::metadata(&original).unwrap().modified().unwrap();
        set_modified(&copy, modified);

        let original = path_fingerprint(&original).unwrap();
        let copy = path_fingerprint(&copy).unwrap();

        assert!(original.identity.is_some());
        assert_eq!(
            original.identity,
            path_identity(&temp.path().join("one").join("a.txt"))
        );
        assert_ne!(original.identity, copy.identity);
        assert_eq!(
            PathFingerprint {
                identity: None,
                ..original
            },
            PathFingerprint {
                identity: None,
                ..copy
            }
        );
    }

    #[test]
    fn replace_out_of_a_comparison_checks_the_target_again_before_the_swap() {
        let temp = tempdir().unwrap();
        let (source, target) = (temp.path().join("source"), temp.path().join("target"));
        write_file(&source.join("a"), b"new");
        write_file(&target.join("a"), b"old");
        let compared =
            crate::folder_compare_copy::ComparedGroup::snapshot(&source, &target, "", &["a"]);
        let _scope = ProgressScope::enter(Arc::new(JobProgress {
            compared: Some(compared),
            ..JobProgress::default()
        }));
        // As if it changed while the new copy was written next to it.
        write_file(&target.join("a"), b"changed");

        let error = copy_replacing(&source.join("a"), &target.join("a"), &mut Vec::new());

        assert!(error.unwrap_err().contains("Compare again"));
        assert_eq!(read_file(&target.join("a")), b"changed");
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    }
}
