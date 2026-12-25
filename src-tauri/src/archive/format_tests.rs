// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::browse::tests::write_zip;
use super::compress::create_archive_from_sources_with_sink;
use super::extract::{
    extract_archive_to_directory_with_options, list_extract_conflicts, EntrySelection,
    ExtractOptions, RootFolder,
};
use super::format::ArchiveFormat;
use super::jobs::{
    ProgressSink, ARCHIVE_ERROR_RAR_TOOL_MISSING, ARCHIVE_ERROR_WRONG_PASSWORD,
    ARCHIVE_JOB_CANCELLED,
};
use super::{encoding, rar_archive};

const CREATED_FORMATS: [ArchiveFormat; 7] = [
    ArchiveFormat::Zip,
    ArchiveFormat::Tar,
    ArchiveFormat::TarGz,
    ArchiveFormat::TarXz,
    ArchiveFormat::TarZst,
    ArchiveFormat::TarBz2,
    ArchiveFormat::SevenZip,
];

fn options<'a>(
    password: Option<&'a [u8]>,
    root_folder: RootFolder<'a>,
    sink: Option<&'a ProgressSink>,
) -> ExtractOptions<'a> {
    ExtractOptions {
        password,
        encoding: None,
        root_folder,
        conflict_resolutions: None,
        sink,
    }
}

fn compress(source: &Path, archive: &Path, format: ArchiveFormat) {
    create_archive_from_sources_with_sink(&[source.to_path_buf()], archive, format, None).unwrap();
}

fn extract(archive: &Path, dest_dir: &Path) -> Result<(), String> {
    extract_archive_to_directory_with_options(
        archive,
        dest_dir,
        options(None, RootFolder::Keep, None),
    )
}

/// A summer time on an even second, so every format (zip: local time in 2 s steps) holds it.
fn old_time() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000)
}

fn make_source_tree(root: &Path) -> PathBuf {
    let source = root.join("project");
    fs::create_dir_all(source.join("sub")).unwrap();
    fs::create_dir_all(source.join("empty")).unwrap();
    fs::write(source.join("a.txt"), b"alpha").unwrap();
    crate::file_operations::tests::set_modified(&source.join("a.txt"), old_time());
    fs::write(source.join("zero.txt"), b"").unwrap();
    let binary: Vec<u8> = (0..100_000u32).map(|value| (value % 251) as u8).collect();
    fs::write(source.join("sub").join("b.bin"), binary).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(source.join("run.sh"), b"#!/bin/sh").unwrap();
        fs::set_permissions(source.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("missing.txt", source.join("broken")).unwrap();
    }
    source
}

fn read_tree(directory: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = walkdir::WalkDir::new(directory)
        .min_depth(1)
        .into_iter()
        .flatten()
        .map(|entry| {
            let relative_path = entry.path().strip_prefix(directory).unwrap();
            // A link reads as its target, the way extraction writes it.
            let contents = if entry.file_type().is_dir() {
                b"<folder>".to_vec()
            } else if entry.file_type().is_symlink() {
                fs::read_link(entry.path())
                    .unwrap()
                    .to_string_lossy()
                    .as_bytes()
                    .to_vec()
            } else {
                fs::read(entry.path()).unwrap()
            };
            (relative_path.to_string_lossy().replace('\\', "/"), contents)
        })
        .collect();
    files.sort();
    files
}

#[test]
fn every_format_round_trips_and_is_detected_without_its_name() {
    let temp = tempfile::tempdir().unwrap();
    let source = make_source_tree(temp.path());

    for format in CREATED_FORMATS {
        let archive = temp.path().join(format!("out{}", format.suffix()));
        compress(&source, &archive, format);

        let renamed = temp.path().join(format!("renamed-{:?}.bin", format));
        fs::rename(&archive, &renamed).unwrap();
        assert_eq!(ArchiveFormat::detect(&renamed).unwrap(), format);

        let dest = temp.path().join(format!("extracted-{:?}", format));
        extract(&renamed, &dest).unwrap();
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 1, "{:?}", format);
        let names = |tree: Vec<(String, Vec<u8>)>| -> Vec<String> {
            tree.into_iter().map(|(name, _)| name).collect()
        };
        assert_eq!(
            names(read_tree(&dest.join("project"))),
            names(read_tree(&source)),
            "{:?}",
            format
        );
        assert!(
            read_tree(&dest.join("project")) == read_tree(&source),
            "{:?}",
            format
        );
        let modified = fs::metadata(dest.join("project").join("a.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(modified, old_time(), "{:?}", format);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let run_mode = fs::metadata(dest.join("project").join("run.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(run_mode & 0o777, 0o755, "{:?}", format);
            let link = fs::symlink_metadata(dest.join("project").join("broken")).unwrap();
            assert!(link.is_file(), "{:?}", format);
        }
    }
}

#[test]
fn named_folder_extraction_strips_the_shared_root_for_every_format() {
    let temp = tempfile::tempdir().unwrap();
    let source = make_source_tree(temp.path());

    for format in CREATED_FORMATS {
        let archive = temp.path().join(format!("out{}", format.suffix()));
        compress(&source, &archive, format);
        let dest = temp.path().join(format!("strip-{:?}", format));
        extract_archive_to_directory_with_options(
            &archive,
            &dest,
            options(None, RootFolder::Strip, None),
        )
        .unwrap();
        assert_eq!(
            fs::read(dest.join("a.txt")).unwrap(),
            b"alpha",
            "{:?}",
            format
        );

        let conflicts = list_extract_conflicts(
            &archive,
            &archive,
            &dest,
            None,
            None,
            RootFolder::Strip,
            &ProgressSink::for_test().0,
        )
        .unwrap();
        assert!(
            conflicts
                .iter()
                .any(|conflict| conflict.relative_path == "a.txt"),
            "{:?}",
            format
        );
    }
}

/// Writes a tar entry with a raw name, bypassing the checks of the tar crate.
fn append_raw_tar_entry(
    builder: &mut tar::Builder<impl Write>,
    name: &str,
    entry_type: tar::EntryType,
    link_name: Option<&str>,
    contents: &[u8],
) {
    let mut header = tar::Header::new_old();
    let name_field = &mut header.as_old_mut().name;
    name_field[..name.len()].copy_from_slice(name.as_bytes());
    if let Some(link_name) = link_name {
        let link_field = &mut header.as_old_mut().linkname;
        link_field[..link_name.len()].copy_from_slice(link_name.as_bytes());
    }
    header.set_entry_type(entry_type);
    header.set_mode(0o644);
    header.set_size(contents.len() as u64);
    header.set_cksum();
    builder.append(&header, contents).unwrap();
}

/// Name, type, link target and contents of a tar entry.
pub(super) type RawTarEntry<'a> = (&'a str, tar::EntryType, Option<&'a str>, &'a [u8]);

pub(super) fn write_raw_tar(path: &Path, entries: &[RawTarEntry<'_>]) {
    let mut builder = tar::Builder::new(fs::File::create(path).unwrap());
    for (name, entry_type, link_name, contents) in entries {
        append_raw_tar_entry(&mut builder, name, *entry_type, *link_name, contents);
    }
    builder.finish().unwrap();
}

#[test]
fn tar_with_parent_or_absolute_paths_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    for (index, evil_name) in ["../escape.txt", "safe/../../escape.txt", "/tmp/escape.txt"]
        .iter()
        .enumerate()
    {
        let tar_path = temp.path().join(format!("evil-{index}.tar"));
        write_raw_tar(
            &tar_path,
            &[
                ("fine.txt", tar::EntryType::Regular, None, b"ok"),
                (evil_name, tar::EntryType::Regular, None, b"x"),
            ],
        );
        let dest = temp.path().join(format!("dest-{index}"));

        assert!(extract(&tar_path, &dest).is_err(), "{evil_name}");
        assert!(!dest.exists(), "{evil_name}");
        assert!(!temp.path().join("escape.txt").exists());
    }
}

#[test]
fn tar_links_never_point_outside_the_destination() {
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("links.tar");
    write_raw_tar(
        &tar_path,
        &[
            ("a.txt", tar::EntryType::Regular, None, b"alpha"),
            ("hard.txt", tar::EntryType::Link, Some("a.txt"), b""),
            ("up", tar::EntryType::Symlink, Some("../../etc"), b""),
            ("up/passwd", tar::EntryType::Regular, None, b"x"),
        ],
    );
    let dest = temp.path().join("dest");

    // "up" is written as a regular file, so "up/passwd" cannot go through it.
    assert!(extract(&tar_path, &dest).is_err());

    write_raw_tar(
        &tar_path,
        &[
            ("a.txt", tar::EntryType::Regular, None, b"alpha"),
            ("hard.txt", tar::EntryType::Link, Some("a.txt"), b""),
            ("up", tar::EntryType::Symlink, Some("../../etc"), b""),
            ("bad", tar::EntryType::Link, Some("../outside.txt"), b""),
        ],
    );
    assert!(extract(&tar_path, &dest).is_err());

    write_raw_tar(
        &tar_path,
        &[
            ("a.txt", tar::EntryType::Regular, None, b"alpha"),
            ("hard.txt", tar::EntryType::Link, Some("a.txt"), b""),
            ("up", tar::EntryType::Symlink, Some("../../etc"), b""),
        ],
    );
    extract(&tar_path, &dest).unwrap();
    assert_eq!(fs::read(dest.join("hard.txt")).unwrap(), b"alpha");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let inode = |name: &str| fs::metadata(dest.join(name)).unwrap().ino();
        assert_eq!(inode("hard.txt"), inode("a.txt"), "a real hard link");
    }
    let link = fs::symlink_metadata(dest.join("up")).unwrap();
    assert!(link.is_file());
    assert_eq!(fs::read(dest.join("up")).unwrap(), b"../../etc");
}

#[test]
fn sevenz_with_parent_path_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("evil.7z");
    let mut writer = sevenz_rust2::ArchiveWriter::create(&archive).unwrap();
    writer
        .push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file("../escape.txt"),
            Some(b"x".as_slice()),
        )
        .unwrap();
    writer.finish().unwrap();

    let dest = temp.path().join("dest");
    assert!(extract(&archive, &dest).is_err());
    assert!(!dest.exists());
    assert!(!temp.path().join("escape.txt").exists());
}

#[test]
fn encrypted_sevenz_needs_the_right_password() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("secret.7z");
    let mut writer = sevenz_rust2::ArchiveWriter::create(&archive).unwrap();
    writer.set_content_methods(vec![
        sevenz_rust2::encoder_options::AesEncoderOptions::new("correct horse".into()).into(),
        sevenz_rust2::EncoderMethod::LZMA2.into(),
    ]);
    writer
        .push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file("secret.txt"),
            Some(b"hidden".as_slice()),
        )
        .unwrap();
    writer.finish().unwrap();

    let check = encoding::check_archive_path(&archive.to_string_lossy()).unwrap();
    assert!(check.encrypted);

    let wrong_dest = temp.path().join("wrong");
    let wrong = extract_archive_to_directory_with_options(
        &archive,
        &wrong_dest,
        options(Some(b"wrong"), RootFolder::Keep, None),
    );
    assert_eq!(wrong.unwrap_err(), ARCHIVE_ERROR_WRONG_PASSWORD);
    assert!(!wrong_dest.exists());

    let dest = temp.path().join("right");
    extract_archive_to_directory_with_options(
        &archive,
        &dest,
        options(Some(b"correct horse"), RootFolder::Keep, None),
    )
    .unwrap();
    assert_eq!(fs::read(dest.join("secret.txt")).unwrap(), b"hidden");
}

#[test]
fn cancelled_jobs_leave_nothing_behind() {
    let temp = tempfile::tempdir().unwrap();
    let source = make_source_tree(temp.path());
    let (sink, cancel) = ProgressSink::for_test();

    for format in CREATED_FORMATS {
        let archive = temp.path().join(format!("out{}", format.suffix()));
        compress(&source, &archive, format);

        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        let dest = temp.path().join(format!("cancelled-{:?}", format));
        let result = extract_archive_to_directory_with_options(
            &archive,
            &dest,
            options(None, RootFolder::Keep, Some(&sink)),
        );
        assert_eq!(result.unwrap_err(), ARCHIVE_JOB_CANCELLED, "{:?}", format);
        assert!(!dest.exists(), "{:?}", format);

        let cancelled_archive = temp.path().join(format!("cancelled{}", format.suffix()));
        let result = create_archive_from_sources_with_sink(
            std::slice::from_ref(&source),
            &cancelled_archive,
            format,
            Some(&sink),
        );
        assert_eq!(result.unwrap_err(), ARCHIVE_JOB_CANCELLED, "{:?}", format);
        assert!(!cancelled_archive.exists(), "{:?}", format);
        cancel.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

#[test]
fn rar_tool_output_goes_through_the_safe_writer() {
    // Any installed tool (bsdtar, unrar, 7z) also reads zip, so a zip stands in for a RAR file.
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("stand-in.zip");
    write_zip(&archive, &[("top/a.txt", b"alpha")]);

    let dest = temp.path().join("dest");
    match rar_archive::extract(&archive, &dest, options(None, RootFolder::Strip, None)) {
        Err(message) if message == ARCHIVE_ERROR_RAR_TOOL_MISSING => {}
        result => {
            result.unwrap();
            assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"alpha");
        }
    }
}

#[test]
fn real_rar_files_are_extracted_with_an_installed_tool() {
    let temp = tempfile::tempdir().unwrap();
    let fixtures = [
        (
            "rar.rar",
            include_bytes!("test-fixtures/rar.rar").as_slice(),
        ),
        (
            "rar5.rar",
            include_bytes!("test-fixtures/rar5_compressed.rar").as_slice(),
        ),
    ];
    for (name, bytes) in fixtures {
        fs::write(temp.path().join(name), bytes).unwrap();
        assert_eq!(
            ArchiveFormat::detect(&temp.path().join(name)).unwrap(),
            ArchiveFormat::Rar
        );
    }

    let dest = temp.path().join("rar4");
    match extract(&temp.path().join("rar.rar"), &dest) {
        Err(message) if message == ARCHIVE_ERROR_RAR_TOOL_MISSING => return,
        result => result.unwrap(),
    }
    assert_eq!(
        fs::read(dest.join("test.txt")).unwrap(),
        b"test text document\r\n"
    );
    assert_eq!(
        fs::read(dest.join("testdir").join("test.txt")).unwrap(),
        b"test text document\r\n"
    );
    assert!(dest.join("testemptydir").is_dir());
    let link = fs::symlink_metadata(dest.join("testlink")).unwrap();
    assert!(link.is_file());

    let dest = temp.path().join("rar5");
    extract(&temp.path().join("rar5.rar"), &dest).unwrap();
    assert_eq!(fs::read(dest.join("test.bin")).unwrap().len(), 1200);
}

#[test]
fn named_folder_must_be_a_plain_name_and_not_a_link() {
    use super::jobs::named_folder_destination;
    let temp = tempfile::tempdir().unwrap();

    // "...zip" would name the folder "..", "..zip" would name it ".".
    for name in ["...zip", "..zip"] {
        let archive = temp.path().join(name);
        fs::write(&archive, b"PK\x05\x06").unwrap();
        assert!(named_folder_destination(&archive).is_err(), "{name}");
    }

    let archive = temp.path().join("photos.zip");
    assert_eq!(
        named_folder_destination(&archive).unwrap(),
        dunce::canonicalize(temp.path()).unwrap().join("photos")
    );

    #[cfg(unix)]
    {
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, temp.path().join("photos")).unwrap();
        assert!(named_folder_destination(&archive).is_err());
    }
}

#[test]
fn plans_stop_on_cancel_and_on_limits() {
    use super::extract_output::{
        PlanBuilder, PlannedEntry, MAX_ARCHIVE_ENTRIES, MAX_EXPANDED_BYTES,
    };
    use super::jobs::{ARCHIVE_ERROR_TOO_LARGE, ARCHIVE_ERROR_TOO_MANY_ENTRIES};
    let entry = |size| PlannedEntry {
        relative_path: PathBuf::from("a"),
        is_dir: false,
        size,
        archive_index: 0,
        link_target: None,
        modified: None,
    };

    let mut huge = PlanBuilder::default();
    huge.push(entry(MAX_EXPANDED_BYTES), None).unwrap();
    assert_eq!(
        huge.push(entry(1), None).unwrap_err(),
        ARCHIVE_ERROR_TOO_LARGE
    );

    let mut full = PlanBuilder::default();
    for _ in 0..MAX_ARCHIVE_ENTRIES {
        full.push(entry(0), None).unwrap();
    }
    assert_eq!(
        full.push(entry(0), None).unwrap_err(),
        ARCHIVE_ERROR_TOO_MANY_ENTRIES
    );
    drop(full);

    let (sink, cancel) = ProgressSink::for_test();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        PlanBuilder::default()
            .push(entry(0), Some(&sink))
            .unwrap_err(),
        ARCHIVE_JOB_CANCELLED
    );

    // The conflict check of a compressed tar stops when cancelled.
    let temp = tempfile::tempdir().unwrap();
    let source = make_source_tree(temp.path());
    let archive = temp.path().join("big.tar.xz");
    compress(&source, &archive, ArchiveFormat::TarXz);
    let result = list_extract_conflicts(
        &archive,
        &archive,
        &temp.path().join("dest"),
        None,
        None,
        RootFolder::Keep,
        &sink,
    );
    assert_eq!(result.unwrap_err(), ARCHIVE_JOB_CANCELLED);
}

#[test]
fn tar_with_a_path_twice_keeps_the_later_entry() {
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("appended.tar");
    write_raw_tar(
        &tar_path,
        &[
            ("a.txt", tar::EntryType::Regular, None, b"one"),
            ("b.txt", tar::EntryType::Regular, None, b"bee"),
            ("a.txt", tar::EntryType::Regular, None, b"two"),
        ],
    );
    let dest = temp.path().join("dest");
    extract(&tar_path, &dest).unwrap();
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"two");
    assert_eq!(fs::read(dest.join("b.txt")).unwrap(), b"bee");
}

#[test]
fn tar_hard_link_to_a_skipped_file_still_gets_its_data() {
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("links.tar");
    write_raw_tar(
        &tar_path,
        &[
            ("a.txt", tar::EntryType::Regular, None, b"alpha"),
            ("hard.txt", tar::EntryType::Link, Some("a.txt"), b""),
            ("c.txt", tar::EntryType::Regular, None, b"see"),
        ],
    );
    let dest = temp.path().join("dest");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("a.txt"), b"mine").unwrap();
    let resolutions = crate::file_operations::path_resolution_from_entries(vec![
        crate::file_operations::PathResolution {
            destination_path: dest.join("a.txt").to_string_lossy().to_string(),
            resolution: "skip".to_string(),
        },
    ]);

    extract_archive_to_directory_with_options(
        &tar_path,
        &dest,
        ExtractOptions {
            conflict_resolutions: Some(&resolutions),
            ..options(None, RootFolder::Keep, None)
        },
    )
    .unwrap();
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(dest.join("hard.txt")).unwrap(), b"alpha");
    assert_eq!(fs::read(dest.join("c.txt")).unwrap(), b"see");
    let leftovers: Vec<_> = fs::read_dir(&dest).unwrap().flatten().collect();
    assert_eq!(leftovers.len(), 3);
}

#[test]
fn entries_inside_a_file_or_link_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let cases: [&[RawTarEntry<'_>]; 3] = [
        &[
            ("link", tar::EntryType::Symlink, Some("/tmp"), b""),
            ("link/x", tar::EntryType::Regular, None, b"x"),
        ],
        &[
            ("dir/a/x", tar::EntryType::Regular, None, b"x"),
            ("dir/a", tar::EntryType::Regular, None, b"a"),
        ],
        &[
            ("same", tar::EntryType::Regular, None, b"a"),
            ("same", tar::EntryType::Directory, None, b""),
        ],
    ];
    for (index, entries) in cases.iter().enumerate() {
        let tar_path = temp.path().join(format!("nested-{index}.tar"));
        write_raw_tar(&tar_path, entries);
        let dest = temp.path().join(format!("dest-{index}"));
        let error = extract(&tar_path, &dest).unwrap_err();
        assert!(error.contains("inside a file or link"), "{index}: {error}");
        assert!(!dest.exists(), "{index}");
    }

    let zip_path = temp.path().join("nested.zip");
    write_zip(&zip_path, &[("a", b""), ("a/b", b"")]);
    assert!(extract(&zip_path, &temp.path().join("zip-dest")).is_err());
}

#[test]
fn too_deep_or_too_long_paths_are_refused_and_deep_ones_below_work() {
    use super::extract_output::{MAX_PATH_BYTES, MAX_PATH_COMPONENTS};
    use super::jobs::ARCHIVE_ERROR_PATH_TOO_LONG;
    let temp = tempfile::tempdir().unwrap();
    let deep = |depth: usize| vec!["d"; depth].join("/");
    // Each part stays below the 255 byte name limit of Windows; together they are too long.
    let long_name = "n".repeat(250);
    let long_path = vec![long_name.as_str(); MAX_PATH_BYTES / 250 + 1].join("/");
    let cases = [
        format!("{}/file", deep(MAX_PATH_COMPONENTS)),
        format!("{long_path}/file"),
    ];
    for (index, name) in cases.iter().enumerate() {
        let zip_path = temp.path().join(format!("deep-{index}.zip"));
        write_zip(&zip_path, &[(name, b"")]);
        let error = extract(&zip_path, &temp.path().join(format!("dest-{index}"))).unwrap_err();
        assert_eq!(error, ARCHIVE_ERROR_PATH_TOO_LONG, "{index}");
    }

    // Just below the limit, the folders are created one by one.
    let name = format!("{}/file", deep(MAX_PATH_COMPONENTS - 1));
    let zip_path = temp.path().join("deep-ok.zip");
    write_zip(&zip_path, &[(&name, b"deep")]);
    let dest = temp.path().join("dest-ok");
    extract(&zip_path, &dest).unwrap();
    assert_eq!(fs::read(dest.join(&name)).unwrap(), b"deep");
}

/// Renames the last, one block long entry and keeps the length, time and inode of the archive.
fn rename_last_entry_unnoticed(tar_path: &Path, name: &str) {
    let modified = fs::metadata(tar_path).unwrap().modified().unwrap();
    let mut entry = Vec::new();
    let mut builder = tar::Builder::new(&mut entry);
    append_raw_tar_entry(&mut builder, name, tar::EntryType::Regular, None, b"x");
    builder.finish().unwrap();
    drop(builder);
    let mut file = fs::File::options().write(true).open(tar_path).unwrap();
    file.seek(SeekFrom::End(-(entry.len() as i64))).unwrap();
    file.write_all(&entry).unwrap();
    file.set_modified(modified).unwrap();
}

/// A tar with the files `a.txt`, `b.txt` and `c.txt`.
fn write_three_file_tar(tar_path: &Path) {
    write_raw_tar(
        tar_path,
        &[
            ("a.txt", tar::EntryType::Regular, None, b"a"),
            ("b.txt", tar::EntryType::Regular, None, b"b"),
            ("c.txt", tar::EntryType::Regular, None, b"c"),
        ],
    );
}

/// Unpacks one file like opening it in the file list does.
fn extract_one(archive: &Path, name: &str, sink: Option<&ProgressSink>) -> Result<(), String> {
    let selection = EntrySelection {
        parent: PathBuf::new(),
        items: vec![PathBuf::from(name)],
    };
    let dest = tempfile::tempdir().unwrap();
    extract_archive_to_directory_with_options(
        archive,
        dest.path(),
        options(None, RootFolder::Select(&selection), sink),
    )?;
    assert!(dest.path().join(name).exists());
    Ok(())
}

#[test]
fn opening_tar_files_one_after_another_lists_the_archive_once() {
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("three.tar");
    write_three_file_tar(&tar_path);
    for name in ["a.txt", "b.txt", "c.txt"] {
        extract_one(&tar_path, name, None).unwrap();
    }

    // Only a list kept from the last file can disagree with the archive, and only once.
    rename_last_entry_unnoticed(&tar_path, "d.txt");
    let error = extract_one(&tar_path, "a.txt", None).unwrap_err();
    assert!(error.contains("changed"), "{error}");
    extract_one(&tar_path, "d.txt", None).unwrap();
}

#[test]
fn a_tar_list_is_not_kept_after_a_cancel_or_a_full_extraction() {
    let temp = tempfile::tempdir().unwrap();
    let (sink, cancel) = ProgressSink::for_test();
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);

    let cancelled = temp.path().join("cancelled.tar");
    write_three_file_tar(&cancelled);
    extract_one(&cancelled, "a.txt", None).unwrap();
    let error = extract_one(&cancelled, "a.txt", Some(&sink)).unwrap_err();
    assert_eq!(error, ARCHIVE_JOB_CANCELLED);
    rename_last_entry_unnoticed(&cancelled, "d.txt");
    extract_one(&cancelled, "d.txt", None).unwrap();

    let full = temp.path().join("full.tar");
    write_three_file_tar(&full);
    extract_one(&full, "a.txt", None).unwrap();
    extract(&full, &temp.path().join("dest")).unwrap();
    rename_last_entry_unnoticed(&full, "d.txt");
    extract_one(&full, "d.txt", None).unwrap();
}

#[test]
fn tar_extraction_notices_an_archive_that_changed_after_the_check() {
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("one.tar");
    write_raw_tar(&tar_path, &[("a.txt", tar::EntryType::Regular, None, b"a")]);
    super::tar_archive::plan(&tar_path, ArchiveFormat::Tar, None, true).unwrap();

    // Same length, time and inode: the remembered plan is used, and does not match.
    rename_last_entry_unnoticed(&tar_path, "b.txt");

    let dest = temp.path().join("dest");
    let error = extract(&tar_path, &dest).unwrap_err();
    assert!(error.contains("changed"), "{error}");
    assert!(!dest.exists());
}

#[test]
fn tar_sparse_and_contiguous_files_are_extracted() {
    fn octal(field: &mut [u8; 12], value: u64) {
        field.copy_from_slice(format!("{value:011o}\0").as_bytes());
    }
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("special.tar");
    let mut builder = tar::Builder::new(fs::File::create(&tar_path).unwrap());
    append_raw_tar_entry(
        &mut builder,
        "contiguous.txt",
        tar::EntryType::Continuous,
        None,
        b"same",
    );
    let mut header = tar::Header::new_gnu();
    header.set_path("sparse.bin").unwrap();
    header.set_entry_type(tar::EntryType::GNUSparse);
    header.set_mode(0o644);
    header.set_size(3);
    let gnu = header.as_gnu_mut().unwrap();
    octal(&mut gnu.sparse[0].offset, 5);
    octal(&mut gnu.sparse[0].numbytes, 3);
    // GNU tar ends the map with an empty block at the end of the file.
    octal(&mut gnu.sparse[1].offset, 10);
    octal(&mut gnu.sparse[1].numbytes, 0);
    octal(&mut gnu.realsize, 10);
    header.set_cksum();
    builder.append(&header, &b"abc"[..]).unwrap();
    builder.finish().unwrap();
    drop(builder);

    let dest = temp.path().join("dest");
    extract(&tar_path, &dest).unwrap();
    assert_eq!(fs::read(dest.join("contiguous.txt")).unwrap(), b"same");
    assert_eq!(
        fs::read(dest.join("sparse.bin")).unwrap(),
        b"\0\0\0\0\0abc\0\0"
    );
}

#[test]
fn tar_metadata_in_front_of_an_entry_is_limited() {
    let temp = tempfile::tempdir().unwrap();
    let tar_path = temp.path().join("long-name.tar");
    let long_name = vec![b'a'; 2 * 1024 * 1024];
    let mut builder = tar::Builder::new(fs::File::create(&tar_path).unwrap());
    let mut header = tar::Header::new_gnu();
    header.as_gnu_mut().unwrap().name[..13].copy_from_slice(b"././@LongLink");
    header.set_entry_type(tar::EntryType::GNULongName);
    header.set_size(long_name.len() as u64);
    header.set_cksum();
    builder.append(&header, &long_name[..]).unwrap();
    append_raw_tar_entry(&mut builder, "x", tar::EntryType::Regular, None, b"x");
    builder.finish().unwrap();
    drop(builder);

    let error = super::tar_archive::plan(&tar_path, ArchiveFormat::Tar, None, false).unwrap_err();
    assert_eq!(error, super::jobs::ARCHIVE_ERROR_TOO_LARGE);
}

#[test]
fn windows_only_accepts_names_windows_can_create() {
    use super::extract_output::is_windows_safe_name;
    for name in [
        "a.txt", "CONSOLE", "com0", "COM10", ".hidden", "LPTX", "CONIN", "ü.txt",
    ] {
        assert!(is_windows_safe_name(name), "{name}");
    }
    for name in [
        "a:b",
        "file.txt:stream",
        "CON",
        "nul.txt",
        "Com1",
        "lpt9.log",
        "x.",
        "x ",
        "conin$",
        "CONOUT$.txt",
        "COM¹",
        "lpt³.log",
        "a<b",
        "a>b",
        "a\"b",
        "a|b",
        "a?b",
        "a*b",
        "tab\there",
    ] {
        assert!(!is_windows_safe_name(name), "{name}");
    }
}

#[test]
fn progress_never_goes_backward() {
    let temp = tempfile::tempdir().unwrap();
    let source = make_source_tree(temp.path());
    let archive = temp.path().join("out.7z");
    compress(&source, &archive, ArchiveFormat::SevenZip);

    let (sink, mut progress) = ProgressSink::for_test_with_progress();
    extract_archive_to_directory_with_options(
        &archive,
        &temp.path().join("dest"),
        options(None, RootFolder::Keep, Some(&sink)),
    )
    .unwrap();
    let mut percents = Vec::new();
    while let Ok((percent, _)) = progress.try_recv() {
        percents.push(percent);
    }
    assert!(!percents.is_empty());
    assert!(
        percents.windows(2).all(|pair| pair[0] <= pair[1]),
        "{percents:?}"
    );
    assert_eq!(percents.last(), Some(&100));
}

#[cfg(unix)]
#[test]
fn extracting_a_linked_archive_keeps_the_destination_drive_busy() {
    use super::jobs::ArchiveJobRequest;
    use crate::drive_removal::{JobPaths, Removal, DRIVE_BUSY};

    let temp = tempfile::tempdir().unwrap();
    let source_drive = temp.path().join("source");
    let target_drive = temp.path().join("target");
    fs::create_dir(&source_drive).unwrap();
    fs::create_dir(&target_drive).unwrap();
    let archive = source_drive.join("photos.zip");
    fs::write(&archive, b"PK\x05\x06").unwrap();
    let link = target_drive.join("photos.zip");
    std::os::unix::fs::symlink(&archive, &link).unwrap();

    let request = ArchiveJobRequest::ExtractToNamedFolder {
        archive_path: link.to_string_lossy().into_owned(),
        password: None,
        encoding: None,
        per_path_resolutions: None,
    };
    let _job = JobPaths::register(request.paths().iter().map(String::as_str)).unwrap();
    assert_eq!(
        Removal::start([target_drive.to_str().unwrap()])
            .err()
            .as_deref(),
        Some(DRIVE_BUSY)
    );
}
