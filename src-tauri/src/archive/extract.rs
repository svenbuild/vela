// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use zip::result::ZipError;
use zip::ZipArchive;

use crate::file_operations::ConflictItem;

use super::block_io::BlockReader;
use super::encoding::decode_zip_entry_path_str;
use super::extract_output::{
    find_output_conflicts, finish_plan, safe_entry_path, ConflictResolutions, EntryWriter,
    PlanBuilder, PlannedEntry,
};
use super::format::ArchiveFormat;
use super::jobs::{ProgressSink, ARCHIVE_ERROR_WRONG_PASSWORD};
use super::{rar_archive, sevenz_archive, tar_archive};

/// The buffer starts small, as most files are.
const FIRST_COPY_BYTES: usize = 64 * 1024;
const MAX_COPY_BYTES: usize = 1024 * 1024;

pub fn is_safe_archive_relative_path(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// Returns the one top-level folder that holds every entry, or `None` if there is no such folder.
pub fn shared_root_directory<I>(entries: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = (PathBuf, bool)>,
{
    let mut root_dir: Option<PathBuf> = None;
    let mut has_nested_entry = false;

    for (entry_path, entry_is_dir) in entries {
        let mut components = entry_path.components();
        let Some(first_component) = components.next() else {
            continue;
        };
        let entry_is_nested = components.next().is_some();

        if !entry_is_nested && !entry_is_dir {
            return None;
        }

        let first_component_path = Path::new(first_component.as_os_str());
        match &root_dir {
            Some(existing_root) if existing_root.as_path() != first_component_path => return None,
            Some(_) => {}
            None => root_dir = Some(first_component_path.to_path_buf()),
        }

        has_nested_entry |= entry_is_nested;
    }

    root_dir.filter(|_| has_nested_entry)
}

/// Keeps only the rwx permission bits of an archive entry, so setuid, setgid and sticky bits
/// from an archive are never applied to extracted files.
#[cfg(unix)]
pub fn safe_unix_mode(mode: u32) -> u32 {
    mode & 0o777
}

/// ZIP stores local time without a zone.
fn zip_time_to_system_time(time: zip::DateTime) -> Option<std::time::SystemTime> {
    let local = jiff::civil::DateTime::new(
        time.year() as i16,
        time.month() as i8,
        time.day() as i8,
        time.hour() as i8,
        time.minute() as i8,
        time.second() as i8,
        0,
    )
    .ok()?;
    local_time_to_system_time(local)
}

/// A local time without a zone, as ZIP and the RAR tools give it.
pub(super) fn local_time_to_system_time(
    local: jiff::civil::DateTime,
) -> Option<std::time::SystemTime> {
    let timestamp = jiff::tz::TimeZone::system().to_timestamp(local).ok()?;
    let seconds = u64::try_from(timestamp.as_second()).ok()?;
    Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
}

fn is_zip_password_incorrect(error: &ZipError) -> bool {
    matches!(error, ZipError::InvalidPassword)
}

fn is_zip_password_required(error: &ZipError) -> bool {
    matches!(
        error,
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED)
    )
}

/// Reads from `inner` and stops with an error once the job is cancelled.
pub struct CancellableReader<'a, R> {
    pub inner: R,
    pub sink: Option<&'a ProgressSink>,
}

impl<R: Read> Read for CancellableReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if let Some(progress_sink) = self.sink {
            progress_sink
                .check_cancelled()
                .map_err(std::io::Error::other)?;
        }
        self.inner.read(buffer)
    }
}

/// Copies everything and returns the number of bytes copied. A decoder gives a few KB at a time;
/// they are collected, because a network folder of the desktop (FUSE) sends one request per write.
pub fn copy_with_periodic_cancel<R: Read + ?Sized, W: Write + ?Sized>(
    reader: &mut R,
    writer: &mut W,
    sink: Option<&ProgressSink>,
) -> Result<u64, String> {
    let mut buffer = vec![0u8; FIRST_COPY_BYTES];
    let mut copied = 0u64;
    let mut filled = 0;
    loop {
        if let Some(progress_sink) = sink {
            progress_sink.check_cancelled()?;
        }
        let read_count = reader
            .read(&mut buffer[filled..])
            .map_err(|error| format!("Failed to read data: {}", error))?;
        filled += read_count;
        if filled == buffer.len() && filled < MAX_COPY_BYTES {
            buffer.resize(filled * 4, 0);
        } else if read_count == 0 || filled == buffer.len() {
            writer
                .write_all(&buffer[..filled])
                .map_err(|error| format!("Failed to write data: {}", error))?;
            copied += filled as u64;
            filled = 0;
        }
        if read_count == 0 {
            return Ok(copied);
        }
    }
}

pub fn get_entry_path<R: Read + ?Sized>(
    file: &zip::read::ZipFile<'_, R>,
    encoding: Option<&str>,
) -> Result<PathBuf, String> {
    // A name flagged as UTF-8 (bit 11) stays UTF-8 even in a zip with a legacy encoding.
    let legacy = encoding.filter(|_| file.flags().as_u16() & (1 << 11) == 0);
    if let Some(enc_label) = legacy {
        let path = PathBuf::from(decode_zip_entry_path_str(file.name_raw(), enc_label)?);

        if !is_safe_archive_relative_path(&path) {
            return Err("Zip contains unsafe path entry".to_string());
        }

        Ok(path)
    } else {
        file.enclosed_name()
            .ok_or_else(|| "Zip contains unsafe path entry".to_string())
            .map(|path| path.to_path_buf())
    }
}

fn read_entry<'a, R: Read + Seek>(
    archive: &'a mut ZipArchive<R>,
    index: usize,
    password: Option<&[u8]>,
) -> Result<zip::read::ZipFile<'a, R>, String> {
    match password {
        Some(password_bytes) => archive
            .by_index_decrypt(index, password_bytes)
            .map_err(|error| {
                if is_zip_password_incorrect(&error) || is_zip_password_required(&error) {
                    ARCHIVE_ERROR_WRONG_PASSWORD.to_string()
                } else {
                    format!("Failed to read zip entry: {}", error)
                }
            }),
        None => archive
            .by_index(index)
            .map_err(|error| format!("Failed to read zip entry: {}", error)),
    }
}

#[cfg(test)]
pub fn extract_zip_to_directory(
    zip_path: &Path,
    dest_dir: &Path,
    password: Option<&[u8]>,
    encoding: Option<&str>,
) -> Result<(), String> {
    extract_archive_to_directory_with_options(
        zip_path,
        dest_dir,
        ExtractOptions {
            password,
            encoding,
            root_folder: RootFolder::Strip,
            conflict_resolutions: None,
            sink: None,
        },
    )
}

/// Some entries of an archive folder: `items` are paths inside the archive, each in `parent`.
/// They are written without `parent` in front.
#[derive(Debug, PartialEq, Eq)]
pub struct EntrySelection {
    pub parent: PathBuf,
    pub items: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RootFolder<'a> {
    Keep,
    Strip,
    /// Only the selected entries and what is inside them.
    Select(&'a EntrySelection),
}

pub struct ExtractOptions<'a> {
    pub password: Option<&'a [u8]>,
    pub encoding: Option<&'a str>,
    pub root_folder: RootFolder<'a>,
    pub conflict_resolutions: Option<&'a ConflictResolutions>,
    pub sink: Option<&'a ProgressSink>,
}

pub(super) fn open_archive(zip_path: &Path) -> Result<ZipArchive<BlockReader>, String> {
    let file =
        fs::File::open(zip_path).map_err(|error| format!("Failed to open zip file: {}", error))?;
    ZipArchive::new(BlockReader::new(file))
        .map_err(|error| format!("Failed to read zip archive: {}", error))
}

fn plan_zip_entries<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    encoding: Option<&str>,
    sink: Option<&ProgressSink>,
) -> Result<Vec<PlannedEntry>, String> {
    let mut plan = PlanBuilder::default();

    for archive_index in 0..archive.len() {
        let file = archive
            .by_index_raw(archive_index)
            .map_err(|error| format!("Failed to read zip entry: {}", error))?;
        let planned = PlannedEntry {
            relative_path: safe_entry_path(&get_entry_path(&file, encoding)?)?,
            is_dir: file.is_dir(),
            size: file.size(),
            archive_index,
            link_target: None,
            modified: file.last_modified().and_then(zip_time_to_system_time),
        };
        plan.push(planned, sink)?;
    }

    plan.into_entries()
}

fn extract_zip(
    zip_path: &Path,
    dest_dir: &Path,
    options: ExtractOptions<'_>,
) -> Result<(), String> {
    let mut archive = open_archive(zip_path)?;
    let entries = finish_plan(
        plan_zip_entries(&mut archive, options.encoding, options.sink)?,
        options.root_folder,
    );
    let mut writer = EntryWriter::start(
        zip_path,
        dest_dir,
        entries,
        options.conflict_resolutions,
        options.sink,
    )?;

    for archive_index in 0..archive.len() {
        match writer.planned(archive_index) {
            None => continue,
            Some(true) => writer.write(archive_index, &mut std::io::empty(), None, false)?,
            Some(false) => {
                let mut file = read_entry(&mut archive, archive_index, options.password)?;
                // Symlink entries are written as regular files holding the link target, so an
                // archive can never place a link that points outside the destination.
                let unix_mode = if file.is_symlink() {
                    None
                } else {
                    file.unix_mode()
                };
                let encrypted = options.password.is_some() && file.encrypted();
                writer.write(archive_index, &mut file, unix_mode, encrypted)?;
            }
        }
    }

    writer.commit()
}

/// Lists the entries that would be written, in archive order. Nothing is unpacked.
pub(super) fn plan_archive(
    archive_path: &Path,
    format: ArchiveFormat,
    encoding: Option<&str>,
    password: Option<&[u8]>,
    root_folder: RootFolder<'_>,
    sink: &ProgressSink,
) -> Result<Vec<PlannedEntry>, String> {
    let sink = Some(sink);
    let entries = match format {
        ArchiveFormat::Zip => plan_zip_entries(&mut open_archive(archive_path)?, encoding, sink)?,
        ArchiveFormat::SevenZip => sevenz_archive::plan(archive_path, password, sink)?,
        ArchiveFormat::Rar => rar_archive::plan(archive_path, sink)?,
        tar_format => tar_archive::plan(archive_path, tar_format, sink, true)?,
    };
    Ok(finish_plan(entries, root_folder))
}

/// `source_folder` is where the conflicts say the entries come from: the archive, or the
/// archive folder of a selection.
pub fn list_extract_conflicts(
    archive_path: &Path,
    source_folder: &Path,
    dest_dir: &Path,
    encoding: Option<&str>,
    password: Option<&[u8]>,
    root_folder: RootFolder,
    sink: &ProgressSink,
) -> Result<Vec<ConflictItem>, String> {
    let format = ArchiveFormat::detect(archive_path)?;
    let entries = plan_archive(archive_path, format, encoding, password, root_folder, sink)?;

    Ok(find_output_conflicts(&entries, dest_dir, Some(sink))?
        .into_iter()
        .map(|conflict| {
            ConflictItem::for_archive_entry(
                source_folder,
                &conflict.relative_path,
                conflict.source_is_dir,
                conflict.source_size,
                &dest_dir.join(&conflict.relative_path),
            )
        })
        .collect())
}

pub fn extract_archive_to_directory_with_options(
    archive_path: &Path,
    dest_dir: &Path,
    options: ExtractOptions<'_>,
) -> Result<(), String> {
    match ArchiveFormat::detect(archive_path)? {
        ArchiveFormat::Zip => extract_zip(archive_path, dest_dir, options),
        ArchiveFormat::SevenZip => sevenz_archive::extract(archive_path, dest_dir, options),
        ArchiveFormat::Rar => rar_archive::extract(archive_path, dest_dir, options),
        tar_format => tar_archive::extract(archive_path, tar_format, dest_dir, options),
    }
}

#[cfg(test)]
mod tests {
    use super::super::jobs::ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS;
    use super::*;
    use std::io::Write;
    use zip::unstable::write::FileOptionsExt;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn zip_file_options() -> SimpleFileOptions {
        SimpleFileOptions::default()
    }

    #[test]
    fn small_pieces_of_a_decoder_are_written_together() {
        struct Pieces(Vec<u8>);
        impl Read for Pieces {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let count = self.0.len().min(buffer.len()).min(8192);
                buffer[..count].copy_from_slice(&self.0[..count]);
                self.0.drain(..count);
                Ok(count)
            }
        }
        struct Writes(Vec<u8>, usize);
        impl Write for Writes {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.extend_from_slice(bytes);
                self.1 += 1;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let data: Vec<u8> = (0..2_500_000u32).map(|n| (n / 7) as u8).collect();
        let mut writes = Writes(Vec::new(), 0);

        let copied =
            copy_with_periodic_cancel(&mut Pieces(data.clone()), &mut writes, None).unwrap();

        assert_eq!(copied, data.len() as u64);
        assert!(writes.0 == data);
        assert_eq!(writes.1, 3);
    }

    #[test]
    fn rejects_zip_slip_path_components() {
        assert!(!is_safe_archive_relative_path(Path::new("../etc/passwd")));
        assert!(!is_safe_archive_relative_path(Path::new("a/../b")));
    }

    #[test]
    fn accepts_simple_relative_paths() {
        assert!(is_safe_archive_relative_path(Path::new("a/b")));
        assert!(is_safe_archive_relative_path(Path::new("./a")));
    }

    #[test]
    fn round_trip_zip_create_and_extract() {
        let temp = tempfile::tempdir().unwrap();
        let source_file = temp.path().join("hello.txt");
        fs::write(&source_file, b"content").unwrap();

        let zip_path = temp.path().join("out.zip");
        super::super::compress::create_archive_from_sources_with_sink(
            std::slice::from_ref(&source_file),
            &zip_path,
            ArchiveFormat::Zip,
            None,
        )
        .unwrap();

        let extract_dir = temp.path().join("extracted");
        fs::create_dir_all(&extract_dir).unwrap();
        extract_zip_to_directory(&zip_path, &extract_dir, None, None).unwrap();

        let extracted = extract_dir.join("hello.txt");
        assert_eq!(fs::read(&extracted).unwrap(), b"content");
    }

    fn write_zip_with_files(zip_path: &Path, entry_names: &[&str]) {
        let mut zip_writer = ZipWriter::new(fs::File::create(zip_path).unwrap());
        for entry_name in entry_names {
            zip_writer
                .start_file(*entry_name, zip_file_options())
                .unwrap();
            zip_writer.write_all(entry_name.as_bytes()).unwrap();
        }
        zip_writer.finish().unwrap();
    }

    #[test]
    fn extraction_keeps_folders_when_archive_has_several_top_level_items() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("project.zip");
        write_zip_with_files(&zip_path, &["README.md", "src/main.rs", "docs/guide.md"]);

        let extract_dir = temp.path().join("extract");
        extract_zip_to_directory(&zip_path, &extract_dir, None, None).unwrap();

        assert!(extract_dir.join("README.md").is_file());
        assert!(extract_dir.join("src").join("main.rs").is_file());
        assert!(extract_dir.join("docs").join("guide.md").is_file());
        assert!(!extract_dir.join("main.rs").exists());
    }

    #[test]
    fn extraction_can_keep_single_shared_root_folder() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("project.zip");
        write_zip_with_files(&zip_path, &["project/README.md", "project/src/main.rs"]);

        let extract_dir = temp.path().join("extract");
        extract_archive_to_directory_with_options(
            &zip_path,
            &extract_dir,
            ExtractOptions {
                password: None,
                encoding: None,
                root_folder: RootFolder::Keep,
                conflict_resolutions: None,
                sink: None,
            },
        )
        .unwrap();

        assert!(extract_dir.join("project").join("README.md").is_file());
        assert!(!extract_dir.join("README.md").exists());
    }

    #[test]
    fn extraction_strips_single_shared_root_folder() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("project.zip");
        write_zip_with_files(&zip_path, &["project/README.md", "project/src/main.rs"]);

        let extract_dir = temp.path().join("extract");
        extract_zip_to_directory(&zip_path, &extract_dir, None, None).unwrap();

        assert!(extract_dir.join("README.md").is_file());
        assert!(extract_dir.join("src").join("main.rs").is_file());
        assert!(!extract_dir.join("project").exists());
    }

    #[test]
    fn malicious_zip_does_not_escape() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("evil.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip_file_options();
        zip_writer.start_file("../escape.txt", options).unwrap();
        zip_writer.write_all(b"x").unwrap();
        zip_writer.finish().unwrap();

        let extract_dir = temp.path().join("safe");
        fs::create_dir_all(&extract_dir).unwrap();
        let result = extract_zip_to_directory(&zip_path, &extract_dir, None, None);
        assert!(result.is_err());
    }

    #[test]
    fn extraction_rejects_existing_output_file() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("archive.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip_file_options();
        zip_writer.start_file("hello.txt", options).unwrap();
        zip_writer.write_all(b"new").unwrap();
        zip_writer.finish().unwrap();

        let extract_dir = temp.path().join("extract");
        fs::create_dir_all(&extract_dir).unwrap();
        fs::write(extract_dir.join("hello.txt"), b"existing").unwrap();

        let result = extract_zip_to_directory(&zip_path, &extract_dir, None, None);
        assert_eq!(result.unwrap_err(), ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS);
    }

    fn list_files(directory: &Path) -> Vec<(String, String)> {
        let mut files: Vec<(String, String)> = walkdir::WalkDir::new(directory)
            .into_iter()
            .flatten()
            .filter(|entry| entry.path() != directory)
            .map(|entry| {
                let relative_path = entry.path().strip_prefix(directory).unwrap();
                (
                    relative_path.to_string_lossy().replace('\\', "/"),
                    fs::read_to_string(entry.path()).unwrap_or_else(|_| "<folder>".to_string()),
                )
            })
            .collect();
        files.sort();
        files
    }

    fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
        files
            .iter()
            .map(|(name, content)| (name.to_string(), content.to_string()))
            .collect()
    }

    fn extract_with_resolutions(
        zip_path: &Path,
        extract_dir: &Path,
        resolutions: &[(&str, &str)],
    ) -> Result<(), String> {
        let resolutions = resolutions
            .iter()
            .map(
                |(relative_path, resolution)| crate::file_operations::PathResolution {
                    destination_path: extract_dir
                        .join(relative_path)
                        .to_string_lossy()
                        .to_string(),
                    resolution: resolution.to_string(),
                },
            )
            .collect();
        extract_archive_to_directory_with_options(
            zip_path,
            extract_dir,
            ExtractOptions {
                password: None,
                encoding: None,
                root_folder: RootFolder::Keep,
                conflict_resolutions: Some(&crate::file_operations::path_resolution_from_entries(
                    resolutions,
                )),
                sink: None,
            },
        )
    }

    #[test]
    fn extraction_with_conflicts_touches_nothing_without_a_decision() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("archive.zip");
        write_zip_with_files(&zip_path, &["a.txt", "b/c.txt", "d.txt"]);
        let extract_dir = temp.path().join("extract");
        fs::create_dir_all(&extract_dir).unwrap();
        fs::write(extract_dir.join("d.txt"), b"existing").unwrap();

        let result = extract_zip_to_directory(&zip_path, &extract_dir, None, None);

        assert_eq!(result.unwrap_err(), ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS);
        assert_eq!(list_files(&extract_dir), owned(&[("d.txt", "existing")]));
    }

    #[test]
    fn extraction_applies_conflict_decisions() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("archive.zip");
        write_zip_with_files(
            &zip_path,
            &[
                "keep.txt",
                "replace.txt",
                "skip.txt",
                "folder/x.txt",
                "skipped/y.txt",
                "taken/z.txt",
            ],
        );
        let extract_dir = temp.path().join("extract");
        fs::create_dir_all(extract_dir.join("folder")).unwrap();
        for name in [
            "keep.txt",
            "replace.txt",
            "skip.txt",
            "skipped",
            "taken",
            "folder/other.txt",
        ] {
            fs::write(extract_dir.join(name), b"old").unwrap();
        }

        let conflicts = list_extract_conflicts(
            &zip_path,
            &zip_path,
            &extract_dir,
            None,
            None,
            RootFolder::Keep,
            &ProgressSink::for_test().0,
        )
        .unwrap();
        let conflict_names: Vec<&str> = conflicts
            .iter()
            .map(|conflict| conflict.relative_path.as_str())
            .collect();
        assert_eq!(
            conflict_names,
            ["keep.txt", "replace.txt", "skip.txt", "skipped", "taken"]
        );

        extract_with_resolutions(
            &zip_path,
            &extract_dir,
            &[
                ("keep.txt", "auto-rename"),
                ("replace.txt", "replace"),
                ("skip.txt", "skip"),
                ("skipped", "skip"),
                ("taken", "replace"),
            ],
        )
        .unwrap();

        assert_eq!(
            list_files(&extract_dir),
            owned(&[
                ("folder", "<folder>"),
                ("folder/other.txt", "old"),
                ("folder/x.txt", "folder/x.txt"),
                ("keep (2).txt", "keep.txt"),
                ("keep.txt", "old"),
                ("replace.txt", "replace.txt"),
                ("skip.txt", "old"),
                ("skipped", "old"),
                ("taken", "<folder>"),
                ("taken/z.txt", "taken/z.txt"),
            ])
        );
    }

    #[test]
    fn failed_extraction_restores_the_destination() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("archive.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        zip_writer
            .start_file("new/a.txt", zip_file_options())
            .unwrap();
        zip_writer.write_all(b"new").unwrap();
        zip_writer
            .start_file("replace.txt", zip_file_options())
            .unwrap();
        zip_writer.write_all(b"new").unwrap();
        zip_writer
            .start_file(
                "secret.txt",
                zip_file_options()
                    .with_deprecated_encryption(b"aaaaaa")
                    .unwrap(),
            )
            .unwrap();
        zip_writer.write_all(b"hidden").unwrap();
        zip_writer.finish().unwrap();
        let extract_dir = temp.path().join("extract");
        fs::create_dir_all(&extract_dir).unwrap();
        fs::write(extract_dir.join("replace.txt"), b"old").unwrap();

        let result =
            extract_with_resolutions(&zip_path, &extract_dir, &[("replace.txt", "replace")]);

        assert!(result.is_err());
        assert_eq!(list_files(&extract_dir), owned(&[("replace.txt", "old")]));

        let new_dir = temp.path().join("not").join("there").join("yet");
        assert!(extract_with_resolutions(&zip_path, &new_dir, &[]).is_err());
        assert!(!temp.path().join("not").exists());
    }

    #[test]
    fn extraction_never_replaces_its_own_archive() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("archive.zip");
        write_zip_with_files(&zip_path, &["archive.zip", "a.txt"]);

        let result =
            extract_with_resolutions(&zip_path, temp.path(), &[("archive.zip", "replace")]);

        assert!(result.is_err());
        assert!(open_archive(&zip_path).is_ok());
        assert!(!temp.path().join("a.txt").exists());
    }

    #[test]
    fn extract_encrypted_zip_rejects_wrong_password() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("encrypted.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip_file_options()
            .with_deprecated_encryption(b"aaaaaa")
            .unwrap();
        zip_writer.start_file("secret.txt", options).unwrap();
        zip_writer.write_all(b"hidden").unwrap();
        zip_writer.finish().unwrap();

        let extract_dir = temp.path().join("extracted");
        fs::create_dir_all(&extract_dir).unwrap();
        let result = extract_zip_to_directory(&zip_path, &extract_dir, Some(b"wrong"), None);
        assert_eq!(result.unwrap_err(), ARCHIVE_ERROR_WRONG_PASSWORD);
    }

    #[test]
    fn extract_aes_encrypted_zip_with_password() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("aes.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip_file_options().with_aes_encryption(zip::AesMode::Aes256, "correct horse");
        zip_writer.start_file("secret.txt", options).unwrap();
        zip_writer.write_all(b"hidden").unwrap();
        zip_writer.finish().unwrap();

        let wrong_dir = temp.path().join("wrong");
        let result = extract_zip_to_directory(&zip_path, &wrong_dir, Some(b"wrong"), None);
        assert_eq!(result.unwrap_err(), ARCHIVE_ERROR_WRONG_PASSWORD);
        assert!(!wrong_dir.join("secret.txt").exists());

        let missing_dir = temp.path().join("missing");
        let error = extract_zip_to_directory(&zip_path, &missing_dir, None, None).unwrap_err();
        assert!(
            error.contains(ZipError::PASSWORD_REQUIRED),
            "unexpected error: {error}"
        );
        assert!(!missing_dir.join("secret.txt").exists());

        let extract_dir = temp.path().join("extracted");
        extract_zip_to_directory(&zip_path, &extract_dir, Some(b"correct horse"), None).unwrap();
        assert_eq!(fs::read(extract_dir.join("secret.txt")).unwrap(), b"hidden");
    }

    #[test]
    fn symlink_entry_is_extracted_as_regular_file() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("symlink.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip_file_options();
        zip_writer
            .add_symlink("link", "../outside.txt", options)
            .unwrap();
        zip_writer.finish().unwrap();

        let extract_dir = temp.path().join("safe");
        fs::create_dir_all(&extract_dir).unwrap();
        extract_zip_to_directory(&zip_path, &extract_dir, None, None).unwrap();

        let link_metadata = fs::symlink_metadata(extract_dir.join("link")).unwrap();
        assert!(!link_metadata.file_type().is_symlink());
        assert!(link_metadata.is_file());
        assert_eq!(
            fs::read(extract_dir.join("link")).unwrap(),
            b"../outside.txt"
        );
        assert!(!temp.path().join("outside.txt").exists());

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(link_metadata.permissions().mode() & 0o777, 0o777);
        }
    }

    #[cfg(unix)]
    #[test]
    fn extraction_does_not_follow_dangling_symlink_in_destination() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("archive.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        zip_writer
            .start_file("hello.txt", zip_file_options())
            .unwrap();
        zip_writer.write_all(b"new").unwrap();
        zip_writer.finish().unwrap();

        let extract_dir = temp.path().join("extract");
        fs::create_dir_all(&extract_dir).unwrap();
        let outside_target = temp.path().join("outside.txt");
        std::os::unix::fs::symlink(&outside_target, extract_dir.join("hello.txt")).unwrap();

        let result = extract_zip_to_directory(&zip_path, &extract_dir, None, None);
        assert_eq!(result.unwrap_err(), ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS);
        assert!(!outside_target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn extraction_strips_setuid_setgid_and_sticky_bits() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("modes.zip");
        let mut zip_writer = ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip_file_options().external_attributes((0o100000 | 0o7755) << 16);
        zip_writer.start_file("tool", options).unwrap();
        zip_writer.write_all(b"#!/bin/sh").unwrap();
        zip_writer.finish().unwrap();

        let extract_dir = temp.path().join("extract");
        extract_zip_to_directory(&zip_path, &extract_dir, None, None).unwrap();

        let mode = fs::metadata(extract_dir.join("tool"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn safe_unix_mode_keeps_only_permission_bits() {
        assert_eq!(safe_unix_mode(0o104755), 0o755);
        assert_eq!(safe_unix_mode(0o102755), 0o755);
        assert_eq!(safe_unix_mode(0o041777), 0o777);
        assert_eq!(safe_unix_mode(0o100644), 0o644);
    }
}
