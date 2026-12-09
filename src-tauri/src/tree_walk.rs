// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Visits everything below `root` up to `max_depth` levels deep, level by level, so entries
/// near `root` come first. A child goes through `keep` before it is opened, so a folder that
/// `keep` rejects (like a hung network mount) is never read. Links (symlinks, junctions) are
/// visited but never opened.
pub fn walk_tree(
    root: &Path,
    max_depth: usize,
    cancel_flag: &AtomicBool,
    mut keep: impl FnMut(&Path) -> bool,
    mut visit: impl FnMut(&Path),
) {
    let mut pending = VecDeque::from([(root.to_path_buf(), 1)]);
    while let Some((dir, depth)) = pending.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel_flag.load(Ordering::SeqCst) {
                return;
            }
            let path = entry.path();
            if !keep(&path) {
                continue;
            }
            if depth < max_depth && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push_back((path.clone(), depth + 1));
            }
            visit(&path);
        }
    }
}

/// Folders waiting to be read and how many workers are reading one right now.
struct WorkQueue {
    dirs: VecDeque<PathBuf>,
    busy: usize,
}

/// How many workers a parallel walk uses: the cores other programs leave free (Linux load
/// average), minus one for the rest of the PC, at most 8. Low priority does the rest: when
/// other programs get busy later, the workers yield to them.
pub fn walker_threads() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    let busy = sysinfo::System::load_average().one.round() as usize;
    cores.saturating_sub(1 + busy).clamp(1, 8)
}

/// Like `walk_tree` without a depth limit, but `threads` workers share one folder queue, so
/// slow disks and shares are read in parallel. Workers run at low CPU and IO priority, so the
/// rest of the PC stays smooth. `visit` may block (to pause the walk).
pub fn walk_tree_parallel(
    root: &Path,
    threads: usize,
    cancel_flag: &AtomicBool,
    keep: impl Fn(&Path) -> bool + Sync,
    visit: impl Fn(&Path) + Sync,
) {
    let queue = Mutex::new(WorkQueue {
        dirs: VecDeque::from([root.to_path_buf()]),
        busy: 0,
    });
    let work_ready = Condvar::new();

    let next_dir = || -> Option<PathBuf> {
        let mut state = queue.lock().ok()?;
        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                return None;
            }
            if let Some(dir) = state.dirs.pop_front() {
                state.busy += 1;
                return Some(dir);
            }
            if state.busy == 0 {
                return None;
            }
            // The timeout lets a waiting worker notice a cancel.
            state = work_ready
                .wait_timeout(state, Duration::from_millis(50))
                .ok()?
                .0;
        }
    };

    let worker = || {
        lower_thread_priority();
        while let Some(dir) = next_dir() {
            let mut children = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if cancel_flag.load(Ordering::SeqCst) {
                        break;
                    }
                    let path = entry.path();
                    if !keep(&path) {
                        continue;
                    }
                    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                        children.push(path.clone());
                    }
                    visit(&path);
                }
            }
            let Ok(mut state) = queue.lock() else {
                return;
            };
            state.dirs.extend(children);
            state.busy -= 1;
            work_ready.notify_all();
        }
    };

    std::thread::scope(|scope| {
        for _ in 1..threads.max(1) {
            scope.spawn(worker);
        }
        worker();
    });
}

/// Puts the calling thread at low priority: nice 10 and best-effort IO level 7 on Linux,
/// background mode on Windows. Only this thread changes.
fn lower_thread_priority() {
    #[cfg(target_os = "linux")]
    // SAFETY: plain syscalls on the calling thread's own id.
    unsafe {
        let thread_id = libc::gettid();
        libc::setpriority(libc::PRIO_PROCESS, thread_id as libc::id_t, 10);
        const IOPRIO_WHO_PROCESS: libc::c_int = 1;
        const IOPRIO_CLASS_BEST_EFFORT: libc::c_int = 2;
        libc::syscall(
            libc::SYS_ioprio_set,
            IOPRIO_WHO_PROCESS,
            thread_id,
            (IOPRIO_CLASS_BEST_EFFORT << 13) | 7,
        );
    }
    #[cfg(windows)]
    // SAFETY: changes only the calling thread, through its pseudo handle.
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn walk_tree_never_opens_rejected_folders() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        std::fs::create_dir_all(root.join("docs").join("deep").join("deeper")).unwrap();
        std::fs::create_dir_all(root.join("mnt").join("share")).unwrap();
        std::fs::write(root.join("docs").join("notes.txt"), "notes").unwrap();
        std::fs::write(root.join("mnt").join("share").join("remote.txt"), "remote").unwrap();
        let mount = root.join("mnt").join("share");

        let mut asked = Vec::new();
        let mut visited = Vec::new();
        walk_tree(
            root,
            3,
            &AtomicBool::new(false),
            |path| {
                asked.push(path.to_path_buf());
                path != mount
            },
            |path| visited.push(path.strip_prefix(root).unwrap().to_path_buf()),
        );
        visited.sort();

        assert!(asked
            .iter()
            .all(|path| !path.starts_with(&mount) || path == &mount));
        let expected: Vec<PathBuf> = [
            "docs",
            "docs/deep",
            "docs/deep/deeper",
            "docs/notes.txt",
            "mnt",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        assert_eq!(visited, expected);
    }

    #[test]
    fn walk_tree_stops_when_cancelled() {
        let temp = TempDir::new().unwrap();
        std::fs::write(temp.path().join("file.txt"), "").unwrap();
        let mut visited = 0;

        walk_tree(
            temp.path(),
            5,
            &AtomicBool::new(true),
            |_| true,
            |_| visited += 1,
        );

        assert_eq!(visited, 0);
    }

    #[test]
    fn walk_tree_parallel_visits_everything_once() {
        let temp = TempDir::new().unwrap();
        let root = temp.path();
        for branch in 0..10 {
            let deep = root.join(format!("b{branch}")).join("x").join("y");
            std::fs::create_dir_all(&deep).unwrap();
            std::fs::write(deep.join("file.txt"), "").unwrap();
        }
        let visited = Mutex::new(Vec::new());

        walk_tree_parallel(
            root,
            4,
            &AtomicBool::new(false),
            |_| true,
            |path| visited.lock().unwrap().push(path.to_path_buf()),
        );

        let mut visited = visited.into_inner().unwrap();
        let count = visited.len();
        visited.sort();
        visited.dedup();
        assert_eq!(count, 40);
        assert_eq!(visited.len(), 40);
    }

    #[test]
    fn walk_tree_parallel_never_opens_rejected_folders() {
        let temp = TempDir::new().unwrap();
        let mount = temp.path().join("mnt");
        std::fs::create_dir_all(mount.join("share")).unwrap();
        std::fs::write(temp.path().join("a.txt"), "").unwrap();
        let visited = Mutex::new(Vec::new());

        walk_tree_parallel(
            temp.path(),
            3,
            &AtomicBool::new(false),
            |path| path != mount,
            |path| visited.lock().unwrap().push(path.to_path_buf()),
        );

        assert_eq!(visited.into_inner().unwrap(), [temp.path().join("a.txt")]);
    }
}
