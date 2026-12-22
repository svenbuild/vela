// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! Compares two folders by relative path: which names are on one side only, which files are
//! newer, different or the same. Read-only, nothing is created, changed or deleted. Results
//! are sent in batches and the compare can be cancelled at any entry, also in the middle of a
//! large file. Links (symlinks, junctions) are compared by their target and never opened.
//!
//! The contract for the frontend is documented in `src/modules/folder-compare/api.ts`.

use std::cmp::Ordering as TimeOrder;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::Serialize;
use tauri::ipc::Channel;

use crate::utils::{disk_threads, metadata_modified_time_unix_ms, normalize_path};

const BATCH_INTERVAL: Duration = Duration::from_millis(100);
const BATCH_SIZE: usize = 1000;
/// Bytes read from each file per step of a content compare; a cancel is seen between steps.
const CONTENT_CHUNK: u64 = 1024 * 1024;
/// Modified times this close count as the same: FAT drives store them in 2 second steps.
const SAME_TIME_MS: u64 = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CompareStatus {
    LeftOnly,
    RightOnly,
    LeftNewer,
    RightNewer,
    Different,
    Equal,
    Conflict,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareSide {
    pub path: String,
    pub is_dir: bool,
    pub is_link: bool,
    pub size: u64,
    pub modified_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareEntry {
    pub relative_path: String,
    pub left: Option<CompareSide>,
    pub right: Option<CompareSide>,
    pub status: CompareStatus,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCompareBatch {
    pub entries: Vec<CompareEntry>,
    /// Entries compared so far.
    pub files: u64,
    pub done: bool,
    /// Set on the last batch when a root could not be read.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CompareOptions {
    pub recursive: bool,
    pub by_content: bool,
    /// Also match names that differ only in case.
    pub ignore_case: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Folder,
    File,
    Link,
    /// Sockets, pipes, devices and entries whose details could not be read.
    Other,
}

/// One name in a folder, read without following a link.
struct Item {
    name: String,
    path: PathBuf,
    kind: Kind,
    side: CompareSide,
    error: Option<String>,
}

impl Item {
    fn new(path: PathBuf, metadata: io::Result<Metadata>) -> Self {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (kind, size, modified_ms, error) = match metadata {
            Ok(metadata) => {
                let file_type = metadata.file_type();
                let kind = if crate::folder_compare_copy::is_link(&metadata) {
                    Kind::Link
                } else if file_type.is_dir() {
                    Kind::Folder
                } else if file_type.is_file() {
                    Kind::File
                } else {
                    Kind::Other
                };
                let size = if kind == Kind::File {
                    metadata.len()
                } else {
                    0
                };
                let modified_ms =
                    Some(metadata_modified_time_unix_ms(&metadata)).filter(|ms| *ms != 0);
                let error = (kind == Kind::Other).then(|| "Unsupported file type".to_string());
                (kind, size, modified_ms, error)
            }
            Err(error) => (Kind::Other, 0, None, Some(error.to_string())),
        };
        Item {
            side: CompareSide {
                path: normalize_path(&path.to_string_lossy()),
                is_dir: kind == Kind::Folder,
                is_link: kind == Kind::Link,
                size,
                modified_ms,
            },
            name,
            path,
            kind,
            error,
        }
    }
}

/// A missing side is an empty listing. Only roots have no parent entry.
struct FolderPair {
    left: Option<PathBuf>,
    right: Option<PathBuf>,
    entry: Option<CompareEntry>,
}

fn read_folder(folder: Option<&Path>, cancelled: &AtomicBool) -> Result<Vec<Item>, String> {
    let Some(folder) = folder else {
        return Ok(Vec::new());
    };
    let read = || -> io::Result<Vec<Item>> {
        if crate::folder_compare_copy::is_link(&fs::symlink_metadata(folder)?) {
            return Err(io::Error::other("Cannot compare through a directory link"));
        }
        fs::read_dir(folder)?
            .take_while(|_| !cancelled.load(Ordering::Relaxed))
            .map(|entry| {
                let entry = entry?;
                let name = entry.file_name();
                if name.to_str().is_none_or(|value| value.contains('\\')) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "A filename cannot be represented safely",
                    ));
                }
                Ok(Item::new(entry.path(), entry.metadata()))
            })
            .collect()
    };
    read().map_err(|error| format!("{}: {error}", normalize_path(&folder.to_string_lossy())))
}

/// Matches the names of two folders, sorted by name. The same spelling goes first; with
/// `ignore_case`, what is left is matched by lowercase name.
fn pair_items(
    left: Vec<Item>,
    right: Vec<Item>,
    ignore_case: bool,
) -> Vec<(Option<Item>, Option<Item>)> {
    let key = |item: &Item| {
        if ignore_case {
            item.name.to_lowercase()
        } else {
            item.name.clone()
        }
    };
    let mut groups: BTreeMap<String, (Vec<Item>, Vec<Item>)> = BTreeMap::new();
    for item in left {
        groups.entry(key(&item)).or_default().0.push(item);
    }
    for item in right {
        groups.entry(key(&item)).or_default().1.push(item);
    }

    let mut pairs = Vec::new();
    for (lefts, mut rights) in groups.into_values() {
        let mut unmatched = Vec::new();
        for left in lefts {
            match rights
                .iter()
                .position(|right| right.path.file_name() == left.path.file_name())
            {
                Some(index) => pairs.push((Some(left), Some(rights.remove(index)))),
                None => unmatched.push(left),
            }
        }
        let mut rights = rights.into_iter();
        for left in unmatched {
            let right = if ignore_case { rights.next() } else { None };
            pairs.push((Some(left), right));
        }
        pairs.extend(rights.map(|right| (None, Some(right))));
    }
    pairs
}

/// `same_content` is what reading both sides found; none when they were not read, then size
/// and time decide.
fn classify(left: &CompareSide, right: &CompareSide, same_content: Option<bool>) -> CompareStatus {
    let time_order = match (left.modified_ms, right.modified_ms) {
        (Some(left), Some(right)) if left.abs_diff(right) <= SAME_TIME_MS => Some(TimeOrder::Equal),
        (Some(left), Some(right)) => Some(left.cmp(&right)),
        _ => None,
    };
    let same =
        same_content.unwrap_or(left.size == right.size && time_order == Some(TimeOrder::Equal));
    match time_order {
        _ if same => CompareStatus::Equal,
        Some(TimeOrder::Greater) => CompareStatus::LeftNewer,
        Some(TimeOrder::Less) => CompareStatus::RightNewer,
        _ => CompareStatus::Different,
    }
}

/// Reads both files in steps and stops at the first difference. A cancelled compare returns
/// early with a result that must not be used.
fn same_content(left: &Path, right: &Path, cancelled: &AtomicBool) -> io::Result<bool> {
    let (mut left, mut right) = (File::open(left)?, File::open(right)?);
    let (mut left_bytes, mut right_bytes) = (Vec::new(), Vec::new());
    let read_chunk = |file: &mut File, bytes: &mut Vec<u8>| {
        bytes.clear();
        file.by_ref().take(CONTENT_CHUNK).read_to_end(bytes)
    };
    while !cancelled.load(Ordering::SeqCst) {
        let read = read_chunk(&mut left, &mut left_bytes)?;
        read_chunk(&mut right, &mut right_bytes)?;
        if left_bytes != right_bytes {
            return Ok(false);
        }
        if read == 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Files up to this size are read several at a time. Larger ones are read one after the other,
/// as a hard disk is much slower when it has to jump between them.
const SMALL_FILE_BYTES: u64 = 256 * 1024;
const COMPARE_THREADS: usize = 8;
/// How many names go to the threads at once; results are passed on after each group.
const COMPARE_GROUP: usize = 128;

/// The results of the pairs that a content compare of small files decides, by position.
fn compare_small_files(
    pairs: &[(Option<Item>, Option<Item>)],
    threads: &rayon::ThreadPool,
    cancelled: &AtomicBool,
) -> Vec<Option<Result<CompareStatus, String>>> {
    let is_small = |item: &Item| item.kind == Kind::File && item.side.size <= SMALL_FILE_BYTES;
    threads.install(|| {
        pairs
            .par_iter()
            .map(|pair| match pair {
                (Some(left), Some(right)) if is_small(left) && is_small(right) => {
                    Some(compare_items(left, right, true, cancelled))
                }
                _ => None,
            })
            .collect()
    })
}

/// Compares two entries with the same name that are not both folders.
fn compare_items(
    left: &Item,
    right: &Item,
    by_content: bool,
    cancelled: &AtomicBool,
) -> Result<CompareStatus, String> {
    if let Some(error) = left.error.as_ref().or(right.error.as_ref()) {
        return Err(error.clone());
    }
    if left.kind != right.kind {
        return Ok(CompareStatus::Conflict);
    }
    let same_content = || -> io::Result<Option<bool>> {
        Ok(match left.kind {
            Kind::Link => Some(fs::read_link(&left.path)? == fs::read_link(&right.path)?),
            Kind::File if by_content => Some(
                left.side.size == right.side.size
                    && same_content(&left.path, &right.path, cancelled)?,
            ),
            _ => None,
        })
    };
    let same_content = same_content().map_err(|error| error.to_string())?;
    Ok(classify(&left.side, &right.side, same_content))
}

/// Walks both trees together, folder by folder, and passes one entry per name to `emit`.
/// Fails only when a root cannot be read; every other problem becomes an `Error` entry.
fn compare_folders(
    left_root: &Path,
    right_root: &Path,
    options: CompareOptions,
    cancelled: &AtomicBool,
    emit: &mut impl FnMut(CompareEntry),
) -> Result<(), String> {
    let threads = options
        .by_content
        .then(|| disk_threads(COMPARE_THREADS))
        .transpose()?;
    let mut pending = vec![FolderPair {
        left: Some(left_root.to_path_buf()),
        right: Some(right_root.to_path_buf()),
        entry: None,
    }];

    while let Some(pair) = pending.pop() {
        if cancelled.load(Ordering::SeqCst) {
            return Ok(());
        }
        let prefix = pair
            .entry
            .as_ref()
            .map(|entry| format!("{}/", entry.relative_path))
            .unwrap_or_default();
        // A folder whose listing failed is not compared at all: a partial listing would show
        // files of the other side as missing.
        let listing = read_folder(pair.left.as_deref(), cancelled)
            .and_then(|left| Ok((left, read_folder(pair.right.as_deref(), cancelled)?)));
        let (left_items, right_items) = match (listing, pair.entry) {
            (Ok((left, right)), Some(entry))
                if left.is_empty()
                    && right.is_empty()
                    && (entry.left.is_none() || entry.right.is_none()) =>
            {
                emit(entry);
                continue;
            }
            (Ok(items), _) => items,
            (Err(error), Some(entry)) => {
                emit(CompareEntry {
                    status: CompareStatus::Error,
                    error: Some(error),
                    ..entry
                });
                continue;
            }
            (Err(error), None) => return Err(error),
        };

        let mut subfolders = Vec::new();
        let pairs = pair_items(left_items, right_items, options.ignore_case);
        let mut small_files = Vec::new();
        for (position, (left, right)) in pairs.iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return Ok(());
            }
            if let Some(threads) = &threads {
                if position % COMPARE_GROUP == 0 {
                    let group = &pairs[position..pairs.len().min(position + COMPARE_GROUP)];
                    small_files = compare_small_files(group, threads, cancelled);
                }
            }
            let (left, right) = (left.as_ref(), right.as_ref());
            let name = left.or(right).map_or("", |item| item.name.as_str());
            let entry = |status, error| CompareEntry {
                relative_path: format!("{prefix}{name}"),
                left: left.map(|item| item.side.clone()),
                right: right.map(|item| item.side.clone()),
                status,
                error,
            };
            match (left, right) {
                (Some(left), Some(right))
                    if left.kind == Kind::Folder && right.kind == Kind::Folder =>
                {
                    if options.recursive {
                        subfolders.push(FolderPair {
                            left: Some(left.path.clone()),
                            right: Some(right.path.clone()),
                            entry: Some(entry(CompareStatus::Error, None)),
                        });
                    }
                }
                (Some(left), Some(right)) => {
                    let result = small_files
                        .get_mut(position % COMPARE_GROUP)
                        .and_then(Option::take)
                        .unwrap_or_else(|| {
                            compare_items(left, right, options.by_content, cancelled)
                        });
                    if cancelled.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    match result {
                        Ok(status) => emit(entry(status, None)),
                        Err(error) => emit(entry(CompareStatus::Error, Some(error))),
                    }
                }
                (Some(item), None) | (None, Some(item)) => {
                    let status = if left.is_some() {
                        CompareStatus::LeftOnly
                    } else {
                        CompareStatus::RightOnly
                    };
                    if let Some(error) = &item.error {
                        emit(entry(CompareStatus::Error, Some(error.clone())));
                    } else if options.recursive && item.kind == Kind::Folder {
                        // Only offer the individual descendants or a truly empty folder for copying.
                        subfolders.push(FolderPair {
                            left: left.map(|item| item.path.clone()),
                            right: right.map(|item| item.path.clone()),
                            entry: Some(entry(status, None)),
                        });
                    } else {
                        emit(entry(status, None));
                    }
                }
                (None, None) => unreachable!(),
            }
        }
        // Reversed, so the subfolders come off the stack in name order.
        pending.extend(subfolders.into_iter().rev());
    }
    Ok(())
}

/// Compares the two roots and sends the entries every `BATCH_INTERVAL` or `BATCH_SIZE`
/// entries; the last batch has `done` set. A cancelled compare sends no last batch.
pub(crate) fn run_compare(
    left_root: &Path,
    right_root: &Path,
    options: CompareOptions,
    cancelled: &AtomicBool,
    mut send: impl FnMut(FolderCompareBatch) -> bool,
) {
    let mut entries = Vec::new();
    let mut files = 0;
    let mut last_sent = Instant::now();
    let result = compare_folders(left_root, right_root, options, cancelled, &mut |entry| {
        files += 1;
        entries.push(entry);
        if entries.len() >= BATCH_SIZE || last_sent.elapsed() >= BATCH_INTERVAL {
            last_sent = Instant::now();
            let batch = FolderCompareBatch {
                entries: std::mem::take(&mut entries),
                files,
                done: false,
                error: None,
            };
            if !send(batch) {
                cancelled.store(true, Ordering::SeqCst);
            }
        }
    });

    if !cancelled.load(Ordering::SeqCst) {
        send(FolderCompareBatch {
            entries,
            files,
            done: true,
            error: result.err(),
        });
    }
}

static COMPARES: LazyLock<Mutex<HashMap<String, Arc<AtomicBool>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Compares `left_root` and `right_root` in the background and sends the entries to
/// `on_batch`. Returns at once.
#[tauri::command]
pub fn start_folder_compare(
    compare_id: String,
    left_root: String,
    right_root: String,
    recursive: bool,
    by_content: bool,
    on_batch: Channel<FolderCompareBatch>,
) {
    let cancelled = Arc::new(AtomicBool::new(false));
    if let Ok(mut compares) = COMPARES.lock() {
        compares.insert(compare_id.clone(), cancelled.clone());
    }
    std::thread::spawn(move || {
        let options = CompareOptions {
            recursive,
            by_content,
            ignore_case: cfg!(windows),
        };
        run_compare(
            Path::new(&left_root),
            Path::new(&right_root),
            options,
            &cancelled,
            |batch| on_batch.send(batch).is_ok(),
        );
        if let Ok(mut compares) = COMPARES.lock() {
            compares.remove(&compare_id);
        }
    });
}

#[tauri::command]
pub fn cancel_folder_compare(compare_id: String) {
    let cancelled = COMPARES
        .lock()
        .ok()
        .and_then(|mut compares| compares.remove(&compare_id));
    if let Some(cancelled) = cancelled {
        cancelled.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;
    use tempfile::TempDir;

    const RECURSIVE: CompareOptions = CompareOptions {
        recursive: true,
        by_content: false,
        ignore_case: false,
    };
    const BASE_TIME: u64 = 1_700_000_000;

    fn write(path: PathBuf, content: &[u8], seconds: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(BASE_TIME + seconds))
            .unwrap();
    }

    fn batches(left: &Path, right: &Path, options: CompareOptions) -> Vec<FolderCompareBatch> {
        let mut batches = Vec::new();
        run_compare(left, right, options, &AtomicBool::new(false), |batch| {
            batches.push(batch);
            true
        });
        batches
    }

    fn compare(left: &TempDir, right: &TempDir, options: CompareOptions) -> Vec<CompareEntry> {
        let batches = batches(left.path(), right.path(), options);
        let last = batches.last().unwrap();
        assert!(last.done);
        assert_eq!(last.error, None);
        batches
            .into_iter()
            .flat_map(|batch| batch.entries)
            .collect()
    }

    fn statuses(entries: &[CompareEntry]) -> Vec<(&str, CompareStatus)> {
        entries
            .iter()
            .map(|entry| (entry.relative_path.as_str(), entry.status))
            .collect()
    }

    fn two_folders() -> (TempDir, TempDir) {
        (TempDir::new().unwrap(), TempDir::new().unwrap())
    }

    #[test]
    fn classifies_files_by_size_and_time() {
        let (left, right) = two_folders();
        write(left.path().join("fat.txt"), b"same", 10);
        write(right.path().join("fat.txt"), b"same", 12);
        write(left.path().join("newer-left.txt"), b"new", 50);
        write(right.path().join("newer-left.txt"), b"old", 10);
        write(left.path().join("newer-right.txt"), b"old", 10);
        write(right.path().join("newer-right.txt"), b"newer", 50);
        write(left.path().join("only-left.txt"), b"", 10);
        write(right.path().join("only-right.txt"), b"", 10);
        write(left.path().join("same.txt"), b"same", 10);
        write(right.path().join("same.txt"), b"same", 10);
        write(left.path().join("size.txt"), b"short", 10);
        write(right.path().join("size.txt"), b"longer", 10);

        let entries = compare(&left, &right, RECURSIVE);

        assert_eq!(
            statuses(&entries),
            [
                ("fat.txt", CompareStatus::Equal),
                ("newer-left.txt", CompareStatus::LeftNewer),
                ("newer-right.txt", CompareStatus::RightNewer),
                ("only-left.txt", CompareStatus::LeftOnly),
                ("only-right.txt", CompareStatus::RightOnly),
                ("same.txt", CompareStatus::Equal),
                ("size.txt", CompareStatus::Different),
            ]
        );
        let size = entries.last().unwrap();
        let (left_side, right_side) = (size.left.as_ref().unwrap(), size.right.as_ref().unwrap());
        assert_eq!((left_side.size, right_side.size), (5, 6));
        assert_eq!(left_side.modified_ms, Some((BASE_TIME + 10) * 1000));
        assert!(left_side.path.ends_with("/size.txt"));
        assert!(!left_side.path.contains('\\'));
        assert!(entries[3].right.is_none());
        assert!(entries[4].left.is_none());
    }

    #[test]
    fn content_decides_when_asked() {
        let (left, right) = two_folders();
        let mut large = vec![7; CONTENT_CHUNK as usize + 10];
        write(left.path().join("large-same.bin"), &large, 10);
        write(right.path().join("large-same.bin"), &large, 10);
        write(left.path().join("large-tail.bin"), &large, 10);
        *large.last_mut().unwrap() = 8;
        write(right.path().join("large-tail.bin"), &large, 10);
        write(left.path().join("same-bytes.txt"), b"same", 50);
        write(right.path().join("same-bytes.txt"), b"same", 10);
        write(left.path().join("same-size.txt"), b"left", 10);
        write(right.path().join("same-size.txt"), b"rite", 10);
        write(left.path().join("touched.txt"), b"left", 10);
        write(right.path().join("touched.txt"), b"rite", 50);

        let by_time = compare(&left, &right, RECURSIVE);
        let by_content = compare(
            &left,
            &right,
            CompareOptions {
                by_content: true,
                ..RECURSIVE
            },
        );

        assert_eq!(
            statuses(&by_time),
            [
                ("large-same.bin", CompareStatus::Equal),
                ("large-tail.bin", CompareStatus::Equal),
                ("same-bytes.txt", CompareStatus::LeftNewer),
                ("same-size.txt", CompareStatus::Equal),
                ("touched.txt", CompareStatus::RightNewer),
            ]
        );
        assert_eq!(
            statuses(&by_content),
            [
                ("large-same.bin", CompareStatus::Equal),
                ("large-tail.bin", CompareStatus::Different),
                ("same-bytes.txt", CompareStatus::Equal),
                ("same-size.txt", CompareStatus::Different),
                ("touched.txt", CompareStatus::RightNewer),
            ]
        );
    }

    #[test]
    fn many_files_keep_their_order_and_own_result_in_a_content_compare() {
        let (left, right) = two_folders();
        let count = COMPARE_GROUP * 2 + 10;
        for index in 0..count {
            let name = format!("{index:04}.txt");
            // One file is too large for the threads
            let length = if index == 5 {
                SMALL_FILE_BYTES as usize + 1
            } else {
                10
            };
            let mut content = vec![b'x'; length];
            write(left.path().join(&name), &content, 10);
            if index % 5 == 0 {
                content[length - 1] = b'y';
            }
            write(right.path().join(&name), &content, 10);
        }
        write(left.path().join("0007 folder").join("inside.txt"), b"", 10);
        let options = CompareOptions {
            by_content: true,
            ..RECURSIVE
        };

        let entries = compare(&left, &right, options);

        let files: Vec<_> = entries
            .iter()
            .filter(|entry| entry.right.is_some())
            .map(|entry| (entry.relative_path.clone(), entry.status))
            .collect();
        let expected: Vec<_> = (0..count)
            .map(|index| {
                let status = if index % 5 == 0 {
                    CompareStatus::Different
                } else {
                    CompareStatus::Equal
                };
                (format!("{index:04}.txt"), status)
            })
            .collect();
        assert_eq!(files, expected);
        assert_eq!(entries.len(), count + 1);
    }

    #[test]
    fn subfolders_are_compared_only_when_recursive() {
        let (left, right) = two_folders();
        write(left.path().join("deep/x/y/z.txt"), b"z", 10);
        write(right.path().join("deep/x/y/z.txt"), b"z", 10);
        write(left.path().join("gone/inside.txt"), b"", 10);
        write(left.path().join("sub/a.txt"), b"", 10);
        fs::create_dir(right.path().join("sub")).unwrap();

        let flat = compare(
            &left,
            &right,
            CompareOptions {
                recursive: false,
                ..RECURSIVE
            },
        );
        let recursive = compare(&left, &right, RECURSIVE);

        assert_eq!(statuses(&flat), [("gone", CompareStatus::LeftOnly)]);
        assert_eq!(
            statuses(&recursive),
            [
                ("deep/x/y/z.txt", CompareStatus::Equal),
                ("gone/inside.txt", CompareStatus::LeftOnly),
                ("sub/a.txt", CompareStatus::LeftOnly),
            ]
        );
        assert!(flat[0].left.as_ref().unwrap().is_dir);
    }

    #[test]
    fn lists_one_sided_files_and_empty_directories_in_both_directions() {
        let (left, right) = two_folders();
        fs::create_dir_all(right.path().join("new/empty")).unwrap();
        write(right.path().join("new/deep/file.txt"), b"file", 10);
        let rows = compare(&left, &right, RECURSIVE);
        assert_eq!(rows.len(), 2);
        assert!(rows
            .iter()
            .all(|row| row.status == CompareStatus::RightOnly && row.left.is_none()));
        assert!(rows
            .iter()
            .any(|row| row.relative_path == "new/empty" && row.right.as_ref().unwrap().is_dir));
        assert!(rows
            .iter()
            .any(|row| row.relative_path == "new/deep/file.txt"));
    }

    #[test]
    fn a_file_against_a_folder_is_a_conflict() {
        let (left, right) = two_folders();
        write(left.path().join("thing"), b"file", 10);
        write(right.path().join("thing/inside.txt"), b"", 10);

        let entries = compare(&left, &right, RECURSIVE);

        assert_eq!(statuses(&entries), [("thing", CompareStatus::Conflict)]);
        assert!(!entries[0].left.as_ref().unwrap().is_dir);
        assert!(entries[0].right.as_ref().unwrap().is_dir);
    }

    #[test]
    fn names_differing_in_case_match_only_when_case_is_ignored() {
        let (left, right) = two_folders();
        write(left.path().join("Docs/Readme.TXT"), b"same", 10);
        write(right.path().join("docs/readme.txt"), b"same", 10);

        let exact = compare(&left, &right, RECURSIVE);
        let ignoring_case = compare(
            &left,
            &right,
            CompareOptions {
                ignore_case: true,
                ..RECURSIVE
            },
        );

        assert_eq!(
            statuses(&exact),
            [
                ("Docs/Readme.TXT", CompareStatus::LeftOnly),
                ("docs/readme.txt", CompareStatus::RightOnly),
            ]
        );
        assert_eq!(
            statuses(&ignoring_case),
            [("Docs/Readme.TXT", CompareStatus::Equal)]
        );
        let right_side = ignoring_case[0].right.as_ref().unwrap();
        assert!(right_side.path.ends_with("/docs/readme.txt"));
    }

    #[test]
    fn the_same_spelling_is_matched_before_another_case() {
        let item = |path: &str| Item::new(PathBuf::from(path), Err(io::Error::other("unread")));
        let names = |item: &Option<Item>| item.as_ref().map(|item| item.name.clone());

        let pairs = pair_items(
            vec![item("left/A"), item("left/a"), item("left/b")],
            vec![item("right/a"), item("right/C")],
            true,
        );

        let pairs: Vec<_> = pairs
            .iter()
            .map(|(left, right)| (names(left), names(right)))
            .collect();
        assert_eq!(
            pairs,
            [
                (Some("a".to_string()), Some("a".to_string())),
                (Some("A".to_string()), None),
                (Some("b".to_string()), None),
                (None, Some("C".to_string())),
            ]
        );
    }

    #[test]
    fn an_entry_that_cannot_be_read_is_an_error() {
        let (left, right) = two_folders();
        write(left.path().join("a.txt"), b"", 10);
        let readable = read_folder(Some(left.path()), &AtomicBool::new(false))
            .unwrap()
            .remove(0);
        let unreadable = Item::new(
            right.path().join("a.txt"),
            Err(io::Error::other("no access")),
        );

        let result = compare_items(&readable, &unreadable, false, &AtomicBool::new(false));

        assert_eq!(result, Err("no access".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_compared_by_target_and_never_opened() {
        let (left, right) = two_folders();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("outside.txt"), "").unwrap();
        for root in [left.path(), right.path()] {
            std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
            std::os::unix::fs::symlink(root, root.join("loop")).unwrap();
        }
        fs::create_dir(left.path().join("mixed")).unwrap();
        std::os::unix::fs::symlink(outside.path(), right.path().join("mixed")).unwrap();

        let entries = compare(&left, &right, RECURSIVE);

        assert_eq!(entries.len(), 3);
        assert_eq!(statuses(&entries)[0], ("link", CompareStatus::Equal));
        assert_eq!(entries[1].relative_path, "loop");
        assert_ne!(entries[1].status, CompareStatus::Equal);
        assert_eq!(statuses(&entries)[2], ("mixed", CompareStatus::Conflict));
        let link = entries[0].left.as_ref().unwrap();
        assert!(link.is_link && !link.is_dir);
    }

    #[test]
    fn a_cancelled_compare_sends_nothing() {
        let (left, right) = two_folders();
        write(left.path().join("a.txt"), b"", 10);
        let mut batches = Vec::new();

        run_compare(
            left.path(),
            right.path(),
            RECURSIVE,
            &AtomicBool::new(true),
            |batch| {
                batches.push(batch);
                true
            },
        );

        assert!(batches.is_empty());
    }

    #[test]
    fn a_missing_root_ends_with_an_error() {
        let (left, right) = two_folders();
        let missing = right.path().join("missing");

        let batches = batches(left.path(), &missing, RECURSIVE);

        assert_eq!(batches.len(), 1);
        assert!(batches[0].done);
        assert!(batches[0].error.as_ref().unwrap().contains("/missing: "));
    }

    #[test]
    fn many_entries_are_sent_in_batches() {
        let (left, right) = two_folders();
        let count = BATCH_SIZE * 2 + 500;
        for index in 0..count {
            fs::write(left.path().join(format!("file{index}")), "").unwrap();
        }

        let batches = batches(left.path(), right.path(), RECURSIVE);

        assert!(batches.len() >= 3);
        assert!(batches
            .iter()
            .all(|batch| batch.entries.len() <= BATCH_SIZE));
        let last = batches.last().unwrap();
        assert!(last.done);
        assert_eq!(last.files, count as u64);
        let sent: usize = batches.iter().map(|batch| batch.entries.len()).sum();
        assert_eq!(sent, count);
    }
}
