// SPDX-License-Identifier: GPL-3.0-or-later

//! Saving, changing an archive and extracting in a Windows network folder. The PC reaches its own
//! drive as `\\localhost\C$`, which needs an administrator account.

use std::fs;
use std::path::{Path, PathBuf};

use crate::archive::compress::create_archive_from_sources_with_sink;
use crate::archive::extract::tests::{list_files, owned};
use crate::archive::extract::{
    extract_archive_to_directory_with_options, ExtractOptions, RootFolder,
};
use crate::archive::format::ArchiveFormat;
use crate::archive::jobs::ProgressSink;
use crate::archive::rewrite;
use crate::file_io::{read_text_preview, save_text_file, SaveTextFileOutcome};

/// A new folder and its network path; `None` when this PC does not share its drives.
fn share() -> Option<(tempfile::TempDir, PathBuf)> {
    let temp = tempfile::tempdir().unwrap();
    let local = dunce::canonicalize(temp.path()).unwrap();
    let local = local.to_string_lossy();
    let (drive, folder) = local.split_once(':').unwrap();
    let share = PathBuf::from(format!(r"\\localhost\{drive}${folder}"));
    if let Err(error) = fs::read_dir(&share) {
        eprintln!("SKIPPED: {} cannot be opened: {error}", share.display());
        return None;
    }
    eprintln!("Testing in {}", share.display());
    Some((temp, share))
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn extract(archive: &Path, folder: &Path) {
    let options = ExtractOptions {
        password: None,
        encoding: None,
        root_folder: RootFolder::Keep,
        conflict_resolutions: None,
        sink: None,
    };
    extract_archive_to_directory_with_options(archive, folder, options).unwrap();
}

#[test]
fn a_text_file_is_saved_in_a_network_folder() {
    let Some((_temp, share)) = share() else {
        return;
    };
    let path = share.join("note.txt");
    fs::write(&path, b"old").unwrap();

    let outcome = tauri::async_runtime::block_on(async {
        let opened = read_text_preview(text(&path), 1024).await.unwrap();
        save_text_file(text(&path), b"new text".to_vec(), opened.content_hash).await
    });

    assert!(
        matches!(outcome, Ok(SaveTextFileOutcome::Saved { .. })),
        "{outcome:?}"
    );
    assert_eq!(list_files(&share), owned(&[("note.txt", "new text")]));
}

#[test]
fn a_zip_is_changed_and_extracted_in_a_network_folder() {
    let Some((temp, share)) = share() else {
        return;
    };
    let source = temp.path().join("docs");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("a.txt"), b"a").unwrap();
    fs::write(source.join("b.txt"), b"b").unwrap();
    let archive = share.join("docs.zip");
    let sources = [source.clone()];
    create_archive_from_sources_with_sink(&sources, &archive, ArchiveFormat::Zip, None).unwrap();
    let extra = share.join("extra.txt");
    fs::write(&extra, b"extra").unwrap();

    let (sink, _) = ProgressSink::for_test();
    let inside = |entry: &str| format!("{}/{entry}", text(&archive));
    rewrite::add(&text(&archive), &[text(&extra)], &sink).unwrap();
    rewrite::rename(&inside("docs/a.txt"), "c.txt", &sink).unwrap();
    let out = share.join("out");
    rewrite::move_out(&[inside("docs/b.txt")], &out, None, true, &sink).unwrap();
    assert_eq!(list_files(&out), owned(&[("b.txt", "b")]));

    let unpacked = share.join("unpacked");
    extract(&archive, &unpacked);
    assert_eq!(
        list_files(&unpacked),
        owned(&[
            ("docs", "<folder>"),
            ("docs/c.txt", "a"),
            ("extra.txt", "extra")
        ])
    );
    let left: Vec<_> = fs::read_dir(&share).unwrap().flatten().collect();
    assert_eq!(left.len(), 5, "{left:?}");
}
