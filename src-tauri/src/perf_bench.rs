// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! One timed run of a backend operation, started by `scripts/perf/windows/compare.mjs`.
//! `VELA_BENCH_CASE` names the operation and `VELA_BENCH_DATA` the folder of `make-data.mjs`.
//! Each run also prints a digest of the result, made after the clock stops: the same digest before
//! and after a change means the same output.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use serde::Serialize;

use crate::dir_reader::DirEntry;
use crate::file_operations::{JobProgress, ProgressScope};

struct Timed {
    ms: f64,
    /// How much the operation worked on: bytes of the answer or items.
    count: usize,
    digest: String,
}

fn timed<T>(work: impl FnOnce() -> T) -> (f64, T) {
    let started = Instant::now();
    let result = work();
    (started.elapsed().as_secs_f64() * 1000.0, result)
}

fn digest(output: &impl Serialize) -> String {
    digest_bytes(&serde_json::to_vec(output).unwrap())
}

fn digest_bytes(output: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(output)[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn subfolders(root: &Path) -> Vec<String> {
    let mut paths: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .flatten()
        .map(|entry| text(&entry.path()))
        .collect();
    paths.sort();
    paths
}

/// The app reads folders all the time, so its thread pools are started before the clock.
fn warm_runtime(data: &Path) -> tokio::runtime::Runtime {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime
        .block_on(crate::dir_reader::read_dir(
            text(&data.join("flat-1k")),
            None,
        ))
        .unwrap();
    runtime
}

/// The first listing of a folder with its answer to the frontend. `check` adds the second look
/// that corrects sizes and times, which only the new version has.
fn list(data: &Path, folder: &str, check: bool) -> Timed {
    // The options the file browser sends when it sorts by name.
    let options = || {
        serde_json::from_value(serde_json::json!({
            "includeShortcutTargets": false,
            "includeHardLinkCounts": false,
            "includeItemCounts": false,
            "includeHiddenItemCounts": true,
            "fromDirectory": true,
        }))
        .unwrap()
    };
    let path = text(&data.join(folder));
    let runtime = warm_runtime(data);
    let (ms, (contents, response)) = timed(|| {
        let contents = runtime
            .block_on(crate::dir_reader::read_dir(path.clone(), Some(options())))
            .unwrap();
        let response = serde_json::to_string(&contents).unwrap();
        if check {
            runtime
                .block_on(crate::dir_reader::get_outdated_dir_entries(
                    path,
                    Some(options()),
                    None,
                ))
                .unwrap();
        }
        (contents, response)
    });
    // The frontend benchmark shows this answer.
    if let Ok(target) = std::env::var("VELA_BENCH_RESPONSE") {
        std::fs::write(target, &response).unwrap();
    }
    Timed {
        ms,
        count: response.len(),
        digest: digest(&contents.entries),
    }
}

fn count_items(data: &Path) -> Timed {
    let paths = subfolders(&data.join("subfolders"));
    let runtime = warm_runtime(data);
    let (ms, counts) = timed(|| {
        runtime
            .block_on(crate::dir_reader::get_dir_item_counts_batch(paths, None))
            .unwrap()
    });
    Timed {
        ms,
        count: counts.iter().map(|count| count.item_count as usize).sum(),
        digest: digest(&counts),
    }
}

fn search(data: &Path, query: Option<&str>) -> Timed {
    let mut found: Vec<DirEntry> = Vec::new();
    let mut bytes = 0;
    let (ms, ()) = timed(|| {
        crate::folder_search::run_search(
            &text(&data.join("tree")),
            query,
            false,
            |_| true,
            &Default::default(),
            |batch| {
                bytes += serde_json::to_string(&batch).unwrap().len();
                found.extend(batch.entries);
                true
            },
        )
    });
    // The workers find the entries in any order.
    found.sort_by(|left, right| left.path.cmp(&right.path));
    Timed {
        ms,
        count: bytes,
        digest: digest(&found),
    }
}

/// The "Preparing" phase of a copy job.
fn scan_for_copy(data: &Path) -> Timed {
    let progress = JobProgress::default();
    let sources = [text(&data.join("project"))];
    let (ms, ()) = timed(|| {
        crate::copy_move_job::scan_sources(
            "copy",
            &sources,
            &text(&std::env::temp_dir()),
            &AtomicBool::new(false),
            &progress,
        )
    });
    let items = progress.items_total.load(Ordering::Relaxed);
    Timed {
        ms,
        count: items as usize,
        digest: digest(&(items, progress.bytes_total.load(Ordering::Relaxed))),
    }
}

/// The check before a folder is pasted over an older copy of itself.
fn check_conflicts(data: &Path) -> Timed {
    let sources = vec![text(&data.join("project"))];
    let target = text(&data.join("merge-target"));
    let runtime = warm_runtime(data);
    let (ms, conflicts) = timed(|| {
        runtime
            .block_on(crate::file_operations::check_conflicts(sources, target))
            .unwrap()
    });
    Timed {
        ms,
        count: conflicts.len(),
        digest: digest(&conflicts),
    }
}

/// A copy of a folder with 2,900 small files, with the progress of a copy job.
fn copy(data: &Path) -> Timed {
    let target = tempfile::tempdir().unwrap();
    let sources = vec![text(&data.join("small-files"))];
    let target_path = text(target.path());
    let (ms, ()) = timed(|| {
        let _scope = ProgressScope::enter(Arc::new(JobProgress::default()));
        let (result, _) =
            crate::file_operations::copy_items_impl(sources, target_path, None, None, None);
        assert!(result.success);
    });
    let mut copied: Vec<(String, u64)> = walkdir::WalkDir::new(target.path())
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.path().strip_prefix(target.path()).unwrap();
            (text(name), entry.metadata().unwrap().len())
        })
        .collect();
    copied.sort();
    Timed {
        ms,
        count: copied.len(),
        digest: digest(&copied),
    }
}

fn compare_content(data: &Path) -> Timed {
    let options = crate::folder_compare::CompareOptions {
        recursive: true,
        by_content: true,
        ignore_case: true,
    };
    let mut entries = Vec::new();
    let (ms, ()) = timed(|| {
        crate::folder_compare::run_compare(
            &data.join("project"),
            &data.join("merge-target").join("project"),
            options,
            &AtomicBool::new(false),
            |batch| {
                entries.extend(batch.entries);
                true
            },
        )
    });
    Timed {
        ms,
        count: entries.len(),
        digest: digest(&entries),
    }
}

/// The pictures a folder view loads for its subfolders: three sizes each, 6 requests at a time.
fn folder_icons(data: &Path) -> Timed {
    let folders = subfolders(&data.join("subfolders"));
    let load = |folders: &[String]| -> Vec<Option<String>> {
        folders
            .iter()
            .flat_map(|folder| [18, 24, 48].map(|size| (folder, size)))
            .map(|(folder, size)| {
                crate::system_icons::system_icon(folder.clone(), true, None, Some(size)).unwrap()
            })
            .collect()
    };
    let (ms, icons) = timed(|| {
        std::thread::scope(|scope| {
            let loads: Vec<_> = folders
                .chunks(folders.len().div_ceil(6))
                .map(|part| scope.spawn(|| load(part)))
                .collect();
            loads
                .into_iter()
                .flat_map(|load| load.join().unwrap())
                .collect::<Vec<_>>()
        })
    });
    Timed {
        ms,
        count: icons.len(),
        digest: digest(&icons),
    }
}

fn zip(data: &Path) -> Timed {
    let target = tempfile::tempdir().unwrap();
    let (ms, archive) = timed(|| {
        crate::archive::compress::create_archive_from_sources_with_sink(
            &[data.join("documents")],
            &target.path().join("bench.zip"),
            crate::archive::format::ArchiveFormat::Zip,
            None,
        )
        .unwrap()
    });
    let bytes = std::fs::read(archive).unwrap();
    Timed {
        ms,
        count: bytes.len(),
        digest: digest_bytes(&bytes),
    }
}

#[test]
#[ignore = "a benchmark, see scripts/perf/windows/compare.mjs"]
fn run() {
    let case = std::env::var("VELA_BENCH_CASE").unwrap();
    let data = &PathBuf::from(std::env::var("VELA_BENCH_DATA").unwrap());
    let result = match case.as_str() {
        "list-100" => list(data, "flat-100", false),
        "list-900" => list(data, "flat-900", false),
        "list-1k" => list(data, "flat-1k", false),
        "list-10k" => list(data, "flat-10k", false),
        "list-100k" => list(data, "flat-100k", false),
        "list-checked-10k" => list(data, "flat-10k", true),
        "list-checked-100k" => list(data, "flat-100k", true),
        "item-counts" => count_items(data),
        "search-name" => search(data, Some("budget-draft")),
        "search-all" => search(data, None),
        "copy-scan" => scan_for_copy(data),
        "conflicts" => check_conflicts(data),
        "copy-small-files" => copy(data),
        "compare-content" => compare_content(data),
        "folder-icons" => folder_icons(data),
        "zip" => zip(data),
        _ => panic!("unknown case {case}"),
    };
    println!(
        "BENCH {}",
        serde_json::json!({
            "case": case,
            "ms": result.ms,
            "count": result.count,
            "digest": result.digest,
        })
    );
}
