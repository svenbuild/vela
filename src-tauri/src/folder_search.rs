// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! Live search below a folder: parallel low-priority workers per search, results sent in
//! batches, cancel and pause at any entry. Works the same on local folders, network shares and
//! inside archives.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::ipc::Channel;

use crate::dir_reader::{read_basic_entry, serialize_entries, DirEntry};
use crate::tree_walk::{walk_tree_parallel, walker_threads};

const BATCH_INTERVAL: Duration = Duration::from_millis(100);
const BATCH_SIZE: usize = 500;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSearchBatch {
    #[serde(serialize_with = "serialize_entries")]
    pub entries: Vec<DirEntry>,
    /// Entries looked at so far.
    pub scanned: u64,
    pub done: bool,
}

#[derive(Default)]
pub(crate) struct Search {
    cancelled: AtomicBool,
    paused: AtomicBool,
    lock: Mutex<()>,
    wake: Condvar,
}

impl Search {
    fn cancel(&self) {
        let _guard = self.lock.lock();
        self.cancelled.store(true, Ordering::SeqCst);
        self.wake.notify_all();
    }

    fn set_paused(&self, paused: bool) {
        let _guard = self.lock.lock();
        self.paused.store(paused, Ordering::SeqCst);
        self.wake.notify_all();
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    fn wait_while_paused(&self) {
        if !self.is_paused() {
            return;
        }
        let Ok(mut guard) = self.lock.lock() else {
            return;
        };
        while self.paused.load(Ordering::SeqCst) && !self.cancelled.load(Ordering::SeqCst) {
            let Ok(next) = self.wake.wait(guard) else {
                return;
            };
            guard = next;
        }
    }
}

static SEARCHES: LazyLock<Mutex<HashMap<String, Arc<Search>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// What the workers count without a lock, since most entries do not match.
struct Progress {
    started: Instant,
    scanned: AtomicU64,
    /// When the last batch went out, in ms since `started`.
    last_sent: AtomicU64,
}

impl Progress {
    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn is_batch_due(&self) -> bool {
        let waited = self
            .elapsed_ms()
            .saturating_sub(self.last_sent.load(Ordering::Relaxed));
        waited >= BATCH_INTERVAL.as_millis() as u64
    }
}

/// Collects matches and sends them every `BATCH_INTERVAL` or `BATCH_SIZE` entries, also without
/// matches, so the frontend sees progress on long stretches without results.
struct Batcher<'a, F: FnMut(FolderSearchBatch) -> bool> {
    search: &'a Search,
    progress: &'a Progress,
    send: F,
    entries: Vec<DirEntry>,
    /// Whether a match went out already; the first one is sent at once.
    sent_entries: bool,
}

impl<F: FnMut(FolderSearchBatch) -> bool> Batcher<'_, F> {
    /// Takes a match and sends what is due; on pause everything found so far goes out.
    fn add(&mut self, entry: Option<DirEntry>) {
        self.entries.extend(entry);
        if self.entries.len() >= BATCH_SIZE
            || (self.entries.len() == 1 && !self.sent_entries)
            || self.progress.is_batch_due()
            || self.search.is_paused()
        {
            self.flush(false);
        }
    }

    fn flush(&mut self, done: bool) {
        self.progress
            .last_sent
            .store(self.progress.elapsed_ms(), Ordering::Relaxed);
        self.sent_entries |= !self.entries.is_empty();
        let batch = FolderSearchBatch {
            entries: std::mem::take(&mut self.entries),
            scanned: self.progress.scanned.load(Ordering::SeqCst),
            done,
        };
        if !(self.send)(batch) {
            self.search.cancel();
        }
    }
}

/// Counts one entry and reads its details only when the name matches. The lock is taken only
/// when there is something to send, and released before a pause, so a paused worker never
/// blocks the others or a cancel.
fn add_entry<F: FnMut(FolderSearchBatch) -> bool>(
    batcher: &Mutex<Batcher<'_, F>>,
    search: &Search,
    progress: &Progress,
    query: Option<&str>,
    name: &str,
    entry: impl FnOnce() -> Option<DirEntry>,
) {
    let matches = query.is_none_or(|query| name.to_lowercase().contains(query));
    let matched = if matches { entry() } else { None };
    progress.scanned.fetch_add(1, Ordering::SeqCst);
    if matched.is_some() || progress.is_batch_due() || search.is_paused() {
        let Ok(mut locked) = batcher.lock() else {
            return;
        };
        locked.add(matched);
    }
    search.wait_while_paused();
}

/// Walks everything below `root` that `keep` lets through and sends the entries whose name
/// contains `query` (all entries without a query). `item_counts` adds the item count of each
/// folder found (for an `items:` filter). Inside an archive the archive's own index
/// is walked; archives met on the way are matched by name only, never opened.
pub(crate) fn run_search(
    root: &str,
    query: Option<&str>,
    item_counts: bool,
    keep: impl Fn(&Path) -> bool + Sync,
    search: &Search,
    send: impl FnMut(FolderSearchBatch) -> bool + Send,
) {
    let query = query.map(str::to_lowercase);
    let query = query.as_deref();
    let progress = Progress {
        started: Instant::now(),
        scanned: AtomicU64::new(0),
        last_sent: AtomicU64::new(0),
    };
    let batcher = Mutex::new(Batcher {
        search,
        progress: &progress,
        send,
        entries: Vec::new(),
        sent_entries: false,
    });
    let in_archive = crate::archive::browse::walk_folder(root, &search.cancelled, |entry| {
        let name = entry.name.clone();
        add_entry(&batcher, search, &progress, query, &name, || Some(entry));
    })
    .unwrap_or(false);

    if !in_archive {
        walk_tree_parallel(
            Path::new(root),
            walker_threads(),
            &search.cancelled,
            keep,
            |path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                add_entry(&batcher, search, &progress, query, &name, || {
                    read_basic_entry(path, item_counts)
                });
            },
        );
    }

    if !search.cancelled.load(Ordering::SeqCst) {
        if let Ok(mut batcher) = batcher.lock() {
            batcher.flush(true);
        }
    }
}

fn with_search(search_id: &str, action: impl FnOnce(&Search)) {
    if let Some(search) = SEARCHES
        .lock()
        .ok()
        .and_then(|searches| searches.get(search_id).cloned())
    {
        action(&search);
    }
}

/// Adds a search under `search_id` and cancels the one it replaces, so a pane never runs two.
fn register(search_id: &str) -> Arc<Search> {
    let search = Arc::new(Search::default());
    if let Ok(mut searches) = SEARCHES.lock() {
        if let Some(previous) = searches.insert(search_id.to_string(), search.clone()) {
            previous.cancel();
        }
    }
    search
}

/// The root of "This PC": the system drive, `/` on Linux and usually `C:/` on Windows.
fn this_pc_root() -> String {
    if cfg!(windows) {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        format!("{drive}/")
    } else {
        "/".to_string()
    }
}

/// Folders "This PC" never enters: the Linux pseudo file systems and the network, FUSE and
/// automount points below the root. Windows network drives have their own letters.
fn this_pc_skipped_paths() -> Vec<PathBuf> {
    let mut skipped = crate::dir_reader::this_pc_skipped_mount_points();
    if cfg!(target_os = "linux") {
        skipped.extend(["/proc", "/sys", "/dev", "/run"].map(PathBuf::from));
    }
    skipped
}

/// Searches everything below `root` whose name contains `query` (ignoring case); with no
/// `query`, every entry is sent so the frontend can apply a column filter. With `this_pc`, the
/// whole system drive is searched instead of `root`. Returns at once.
#[tauri::command]
pub fn start_folder_search(
    search_id: String,
    root: String,
    query: Option<String>,
    item_counts: bool,
    this_pc: Option<bool>,
    on_batch: Channel<FolderSearchBatch>,
) {
    let search = register(&search_id);
    std::thread::spawn(move || {
        let this_pc = this_pc.unwrap_or(false);
        let skipped = if this_pc { this_pc_skipped_paths() } else { Vec::new() };
        let root = if this_pc { this_pc_root() } else { root };
        run_search(
            &root,
            query.as_deref(),
            item_counts,
            |path| !skipped.iter().any(|skipped_path| skipped_path == path),
            &search,
            |batch| on_batch.send(batch).is_ok(),
        );
        if let Ok(mut searches) = SEARCHES.lock() {
            if searches
                .get(&search_id)
                .is_some_and(|current| Arc::ptr_eq(current, &search))
            {
                searches.remove(&search_id);
            }
        }
    });
}

#[tauri::command]
pub fn cancel_folder_search(search_id: String) {
    let search = SEARCHES
        .lock()
        .ok()
        .and_then(|mut searches| searches.remove(&search_id));
    if let Some(search) = search {
        search.cancel();
    }
}

/// Pauses the walker after its next entry (used at the result limit) or lets it go on.
#[tauri::command]
pub fn set_folder_search_paused(search_id: String, paused: bool) {
    with_search(&search_id, |search| search.set_paused(paused));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;
    use tempfile::TempDir;

    fn names(batches: &[FolderSearchBatch]) -> Vec<String> {
        let mut names: Vec<String> = batches
            .iter()
            .flat_map(|batch| batch.entries.iter().map(|entry| entry.name.clone()))
            .collect();
        names.sort();
        names
    }

    fn search_with(root: &Path, query: Option<&str>, item_counts: bool) -> Vec<FolderSearchBatch> {
        let mut batches = Vec::new();
        run_search(
            &root.to_string_lossy(),
            query,
            item_counts,
            |_| true,
            &Search::default(),
            |batch| {
                batches.push(batch);
                true
            },
        );
        batches
    }

    fn search_all(root: &Path, query: Option<&str>) -> Vec<FolderSearchBatch> {
        search_with(root, query, false)
    }

    #[test]
    fn item_counts_only_when_asked() {
        let temp = TempDir::new().unwrap();
        fs::create_dir(temp.path().join("reports")).unwrap();
        fs::write(temp.path().join("reports").join("a.txt"), "").unwrap();
        fs::write(temp.path().join("reports").join("b.txt"), "").unwrap();
        let folder_count = |batches: &[FolderSearchBatch]| {
            batches
                .iter()
                .flat_map(|batch| &batch.entries)
                .find(|entry| entry.name == "reports")
                .unwrap()
                .item_count
        };

        assert_eq!(
            folder_count(&search_with(temp.path(), Some("reports"), true)),
            Some(2)
        );
        assert_eq!(
            folder_count(&search_with(temp.path(), Some("reports"), false)),
            None
        );
    }

    #[test]
    fn finds_a_file_20_levels_deep() {
        let temp = TempDir::new().unwrap();
        let mut deep = temp.path().to_path_buf();
        for level in 0..20 {
            deep = deep.join(format!("level{level}"));
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("Deep-Report.txt"), "").unwrap();
        fs::write(temp.path().join("other.txt"), "").unwrap();

        let batches = search_all(temp.path(), Some("report"));

        assert_eq!(names(&batches), ["Deep-Report.txt"]);
        let last = batches.last().unwrap();
        assert!(last.done);
        assert_eq!(last.scanned, 22);
    }

    #[test]
    fn includes_hidden_and_build_folders() {
        let temp = TempDir::new().unwrap();
        for folder in [".git", "node_modules/pkg", "target"] {
            fs::create_dir_all(temp.path().join(folder)).unwrap();
            fs::write(temp.path().join(folder).join("report.md"), "").unwrap();
        }
        fs::write(temp.path().join(".report"), "").unwrap();

        let batches = search_all(temp.path(), Some("REPORT"));

        assert_eq!(
            names(&batches),
            [".report", "report.md", "report.md", "report.md"]
        );
    }

    #[test]
    fn without_query_sends_every_entry() {
        let temp = TempDir::new().unwrap();
        fs::create_dir(temp.path().join("a")).unwrap();
        fs::write(temp.path().join("a").join("b.txt"), "").unwrap();

        assert_eq!(names(&search_all(temp.path(), None)), ["a", "b.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn shows_links_but_never_opens_them() {
        let temp = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("report-outside.txt"), "").unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("report-link")).unwrap();
        std::os::unix::fs::symlink(temp.path(), temp.path().join("loop")).unwrap();

        let batches = search_all(temp.path(), Some("report"));

        assert_eq!(names(&batches), ["report-link"]);
    }

    #[test]
    fn searches_inside_an_archive() {
        let temp = TempDir::new().unwrap();
        let archive = temp.path().join("docs.zip");
        crate::archive::browse::tests::write_zip(
            &archive,
            &[("2024/q3/report.pdf", b"x"), ("notes.txt", b"y")],
        );

        let batches = search_all(&archive, Some("report"));

        assert_eq!(names(&batches), ["report.pdf"]);
        assert!(batches.last().unwrap().done);
    }

    #[test]
    fn a_cancelled_search_reads_nothing_and_sends_no_done() {
        let temp = TempDir::new().unwrap();
        fs::write(temp.path().join("report.txt"), "").unwrap();
        let search = Search::default();
        search.cancel();
        let mut batches = Vec::new();

        run_search(
            &temp.path().to_string_lossy(),
            None,
            false,
            |_| true,
            &search,
            |batch| {
                batches.push(batch);
                true
            },
        );

        assert!(batches.is_empty());
    }

    #[test]
    fn pause_holds_the_walker_until_resumed() {
        let temp = TempDir::new().unwrap();
        for index in 0..20 {
            fs::write(temp.path().join(format!("file{index}")), "").unwrap();
        }
        let search = Arc::new(Search::default());
        search.set_paused(true);
        let (sender, receiver) = mpsc::channel();
        let root = temp.path().to_string_lossy().to_string();
        let walker = {
            let search = search.clone();
            std::thread::spawn(move || {
                run_search(
                    &root,
                    None,
                    false,
                    |_| true,
                    &search,
                    |batch| sender.send(batch).is_ok(),
                );
            })
        };

        // Paused after the first entry: it is sent, then nothing more comes.
        let first = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first.scanned, 1);
        assert!(receiver.recv_timeout(Duration::from_millis(300)).is_err());

        search.set_paused(false);
        walker.join().unwrap();
        let rest: Vec<FolderSearchBatch> = receiver.try_iter().collect();
        assert!(rest.last().unwrap().done);
        assert_eq!(rest.last().unwrap().scanned, 20);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_pc_is_the_root_without_pseudo_file_systems() {
        assert_eq!(this_pc_root(), "/");
        let skipped = this_pc_skipped_paths();
        for path in ["/proc", "/sys", "/dev", "/run"] {
            assert!(skipped.contains(&PathBuf::from(path)), "{path}");
        }
    }

    #[test]
    fn a_new_search_with_the_same_id_cancels_the_old_one() {
        let old = register("pane-test");
        let new = register("pane-test");
        assert!(old.cancelled.load(Ordering::SeqCst));
        assert!(!new.cancelled.load(Ordering::SeqCst));

        cancel_folder_search("pane-test".to_string());

        assert!(new.cancelled.load(Ordering::SeqCst));
        assert!(!SEARCHES.lock().unwrap().contains_key("pane-test"));
    }
}
