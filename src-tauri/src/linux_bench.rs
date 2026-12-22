// SPDX-License-Identifier: GPL-3.0-or-later

//! Timed runs of Linux code paths. `scripts/perf/linux-bench.py` prepares the data, starts this
//! once per sample in a sandbox and compares two builds. Each run prints one JSON line with the
//! time and a digest of the result, so both builds must also return the same.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, Instant};

fn paths_in(folder: &str) -> Vec<String> {
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path().to_str().unwrap().to_string())
        .collect();
    paths.sort();
    paths
}

/// Times `action` and prints the time with a digest of what `result` makes of its output.
fn sample<T, R: Serialize>(action: impl FnOnce() -> T, result: impl FnOnce(T) -> R) {
    // The script counts the system calls between these two under strace.
    let _ = std::fs::metadata("/vela-bench-start");
    let start = Instant::now();
    let output = action();
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    let _ = std::fs::metadata("/vela-bench-end");
    let json = serde_json::to_string(&result(output)).unwrap();
    let digest: String = Sha256::digest(json.as_bytes())[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    println!(
        "\nBENCH {}",
        serde_json::json!({ "ms": ms, "digest": digest })
    );
}

/// Every entry below `folder` with its permissions and contents.
fn tree(folder: impl AsRef<Path>) -> Vec<(String, u32, Vec<u8>)> {
    use std::os::unix::fs::MetadataExt;

    walkdir::WalkDir::new(&folder)
        .sort_by_file_name()
        .into_iter()
        .map(|entry| {
            let entry = entry.unwrap();
            let path = entry.path().strip_prefix(&folder).unwrap();
            let is_file = entry.file_type().is_file();
            let contents = is_file.then(|| std::fs::read(entry.path()).unwrap());
            (
                path.to_str().unwrap().to_string(),
                entry.metadata().unwrap().mode(),
                contents.unwrap_or_default(),
            )
        })
        .collect()
}

/// The picture that the shared thumbnail cache gets for a file, drawn by an outside program.
fn draw_preview(path: &str) -> Vec<u8> {
    use crate::freedesktop_thumbnails::{thumbnail_from_system, Source};

    let source = Source::new(Path::new(path)).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let picture = thumbnail_from_system(cache.path(), &source, 256, true);
    std::fs::read(picture.unwrap()).unwrap()
}

fn is_unfinished(path: &String) -> bool {
    path.contains("/.new-")
}

fn trash_ids() -> Vec<String> {
    let entries = tauri::async_runtime::block_on(crate::system_integration::list_trash()).unwrap();
    let entries = serde_json::to_value(entries).unwrap();
    let ids = entries.as_array().unwrap().iter();
    ids.map(|entry| entry["id"].as_str().unwrap().to_string())
        .collect()
}

#[test]
#[ignore = "started by scripts/perf/linux-bench.py"]
fn run() {
    use tauri::async_runtime::block_on;

    let folder = std::env::var("VELA_BENCH_DATA").unwrap();
    let benchmark = std::env::var("VELA_BENCH").unwrap();
    // Some of these empty the trash or change files, so only in the sandbox of the script.
    assert!(benchmark.contains("preview") || std::env::var("HOME").unwrap() == "/bench/home");
    // Starts the threads of the runtime, which run in the app already.
    block_on(async {});
    match benchmark.as_str() {
        "item-counts" => {
            let paths = paths_in(&folder);
            let options = serde_json::from_str(r#"{"includeHidden":false}"#).unwrap();
            sample(
                || block_on(crate::dir_reader::get_dir_item_counts_batch(paths, options)),
                |counts| serde_json::to_value(counts.unwrap()).unwrap(),
            );
        }
        "read-dir" => sample(
            || {
                let contents = block_on(crate::dir_reader::read_dir(folder, None)).unwrap();
                let answer = serde_json::to_string(&contents).unwrap();
                (contents.entries, answer)
            },
            // The answer to the page may have another form in the other build.
            |(entries, _answer)| entries,
        ),
        // A right click on a file: its type, then the apps of a type not asked for before.
        "open-with" => sample(
            || {
                let key = block_on(crate::open_with::get_association_key(folder.clone()));
                (
                    key.unwrap(),
                    block_on(crate::open_with::get_associated_programs(folder)),
                )
            },
            |result| result,
        ),
        // The same again: the page only asks for the type, the apps are cached there.
        "file-type" => {
            let _ = block_on(crate::open_with::get_association_key(folder.clone()));
            sample(
                || block_on(crate::open_with::get_association_key(folder)).unwrap(),
                |key| key,
            );
        }
        "terminals" => sample(
            || block_on(crate::terminal::get_available_terminals()),
            |terminals| terminals,
        ),
        "trash-list" => sample(
            || block_on(crate::system_integration::list_trash()).unwrap(),
            |entries| entries,
        ),
        "trash-purge" => {
            let ids = trash_ids();
            sample(
                || crate::system_integration::purge_trash_ids(ids).unwrap(),
                |results| {
                    let results = serde_json::to_value(results).unwrap();
                    let done = results.as_array().unwrap().iter();
                    let done = done.filter(|result| result["status"] == "done").count();
                    (done, tree("/bench/home/.local/share/Trash"))
                },
            );
        }
        "trash-delete" => {
            let paths = paths_in(&folder);
            sample(
                || {
                    paths
                        .iter()
                        .map(|path| crate::utils::delete_path_to_trash(Path::new(path), path))
                        .collect::<Vec<_>>()
                },
                |results| (results, paths_in(&folder).len(), trash_ids().len()),
            );
        }
        "chmod-tree" => {
            let modes = serde_json::from_str(r#"{"files":384,"folders":448}"#).unwrap();
            sample(
                || {
                    let change = crate::system_integration::set_file_permissions;
                    block_on(change(folder, 0o700, Some(modes), None)).unwrap()
                },
                |failures| (failures, tree("/bench/data")),
            );
        }
        "copy-tree" => {
            let target = "/bench/home".to_string();
            let copy = crate::file_operations::copy_items_blocking;
            sample(
                || copy(vec![folder], target, None, None),
                |result| {
                    let copy = tree("/bench/home");
                    (result.success, result.error, result.copied_count, copy)
                },
            );
        }
        // The preview of the first file ever, and of a file after that.
        "first-preview" => {
            let paths = paths_in(&folder);
            sample(|| draw_preview(&paths[0]), |picture| picture);
        }
        "preview" => {
            let paths = paths_in(&folder);
            draw_preview(&paths[0]);
            // Whatever the first one left to the background is done.
            let homes = dirs::cache_dir().unwrap().join("vela/thumbnailer-homes");
            while homes.exists() && paths_in(homes.to_str().unwrap()).iter().any(is_unfinished) {
                std::thread::sleep(Duration::from_millis(20));
            }
            sample(|| draw_preview(&paths[1]), |picture| picture);
        }
        other => panic!("unknown benchmark {other}"),
    }
}
