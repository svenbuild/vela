// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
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
}
