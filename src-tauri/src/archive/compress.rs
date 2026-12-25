// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use jiff::{tz::TimeZone, Timestamp};
use rayon::prelude::*;
use sevenz_rust2::ArchiveEntry as SevenZipEntry;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;
use walkdir::WalkDir;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;
use zip::ZipWriter;

use crate::utils::{disk_threads, normalize_path};

use super::block_io::BlockWriter;
use super::extract::CancellableReader;
use super::format::{create_unique_archive_file, ArchiveFormat};
use super::jobs::{ProgressSink, ARCHIVE_ERROR_DESTINATION_INSIDE_SELECTED_FOLDER};
use super::tar_archive::TarEncoder;

fn path_to_zip_entry_path(path: &Path) -> String {
    normalize_path(&path.to_string_lossy())
}

fn zip_file_options(modified: Option<SystemTime>) -> SimpleFileOptions {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let modified = modified.unwrap_or_else(SystemTime::now);
    // Times jiff cannot hold are far outside the ZIP range, so they clamp like any other
    let time = Timestamp::try_from(modified).unwrap_or(if modified < SystemTime::UNIX_EPOCH {
        Timestamp::MIN
    } else {
        Timestamp::MAX
    });
    options.last_modified_time(zip_time(time, &TimeZone::system()))
}

// ZIP stores local time from 1980 to 2107; times outside are clamped to the nearest end.
fn zip_time(time: Timestamp, zone: &TimeZone) -> zip::DateTime {
    let local = time.to_zoned_datetime(zone.clone());
    if local.year() > 2107 {
        return zip::DateTime::from_date_and_time(2107, 12, 31, 23, 59, 58).unwrap_or_default();
    }
    u16::try_from(local.year())
        .ok()
        .and_then(|year| {
            zip::DateTime::from_date_and_time(
                year,
                local.month() as u8,
                local.day() as u8,
                local.hour() as u8,
                local.minute() as u8,
                local.second() as u8,
            )
            .ok()
        })
        .unwrap_or_default()
}

fn is_stored_as_link(path: &Path) -> bool {
    path.is_symlink() && !path.is_file()
}

fn build_archive_entries(sources: &[PathBuf]) -> Result<Vec<(PathBuf, String)>, String> {
    let named = sources
        .iter()
        .map(|source| {
            let name = source
                .file_name()
                .and_then(|value| value.to_str())
                .ok_or_else(|| "Invalid file name".to_string())?;
            Ok((source.clone(), path_to_zip_entry_path(Path::new(name))))
        })
        .collect::<Result<Vec<_>, String>>()?;
    build_named_entries(&named)
}

/// The entries for `sources`, each stored under its entry name (folders with what is inside).
pub(super) fn build_named_entries(
    sources: &[(PathBuf, String)],
) -> Result<Vec<(PathBuf, String)>, String> {
    let mut result: Vec<(PathBuf, String)> = Vec::new();

    for (source, entry_name) in sources {
        if source.is_file() {
            result.push((source.clone(), entry_name.clone()));
        } else if source.is_dir() {
            let root_zip = entry_name;

            for walk_entry in WalkDir::new(source).follow_links(false).into_iter() {
                let walk_entry = walk_entry.map_err(|error| error.to_string())?;
                let entry_path = walk_entry.path();
                let relative = entry_path
                    .strip_prefix(source)
                    .map_err(|error| error.to_string())?;

                let zip_path = if relative.as_os_str().is_empty() {
                    format!("{}/", root_zip)
                } else if walk_entry.file_type().is_dir() {
                    format!("{}/{}/", root_zip, path_to_zip_entry_path(relative))
                } else {
                    format!("{}/{}", root_zip, path_to_zip_entry_path(relative))
                };

                result.push((entry_path.to_path_buf(), zip_path));
            }
        }
    }

    let mut seen = HashSet::new();
    for (_, zip_path) in &result {
        if !seen.insert(zip_path.clone()) {
            return Err(format!("Duplicate entry name in archive: {}", zip_path));
        }
    }

    Ok(result)
}

/// One archive format. Entry names use `/`; folder names end with `/`. `metadata` of a file
/// comes from the open handle that `contents` reads.
pub(super) trait ArchiveBuilder {
    fn add_directory(&mut self, name: &str, disk_path: &Path) -> io::Result<()>;
    fn add_link(&mut self, name: &str, target: &Path, disk_path: &Path) -> io::Result<()>;
    fn add_file(
        &mut self,
        name: &str,
        disk_path: &Path,
        metadata: &fs::Metadata,
        contents: &mut dyn Read,
    ) -> io::Result<()>;
    fn finish(self: Box<Self>) -> io::Result<()>;
}

/// Reads exactly `remaining` bytes and fails when the file ends sooner, so a file that
/// changes while it is compressed never leaves a tar header with the wrong size.
struct ExactLength<'a> {
    inner: &'a mut dyn Read,
    remaining: u64,
}

impl Read for ExactLength<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Ok(0);
        }
        let length = buffer
            .len()
            .min(usize::try_from(self.remaining).unwrap_or(usize::MAX));
        let count = self.inner.read(&mut buffer[..length])?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "File got shorter while it was compressed",
            ));
        }
        self.remaining -= count as u64;
        Ok(count)
    }
}

impl<W: Write + Seek> ArchiveBuilder for ZipWriter<W> {
    fn add_directory(&mut self, name: &str, disk_path: &Path) -> io::Result<()> {
        let modified = fs::metadata(disk_path).and_then(|metadata| metadata.modified());
        let options = zip_file_options(modified.ok());
        ZipWriter::add_directory(self, name, options).map_err(io::Error::other)
    }

    fn add_link(&mut self, name: &str, target: &Path, disk_path: &Path) -> io::Result<()> {
        let modified = fs::symlink_metadata(disk_path).and_then(|metadata| metadata.modified());
        self.add_symlink(
            name,
            path_to_zip_entry_path(target),
            zip_file_options(modified.ok()),
        )
        .map_err(io::Error::other)
    }

    fn add_file(
        &mut self,
        name: &str,
        _disk_path: &Path,
        metadata: &fs::Metadata,
        contents: &mut dyn Read,
    ) -> io::Result<()> {
        let options = zip_file_options(metadata.modified().ok());
        #[cfg(unix)]
        let options = {
            use std::os::unix::fs::PermissionsExt;
            options.unix_permissions(metadata.permissions().mode())
        };
        self.start_file(name, options).map_err(io::Error::other)?;
        io::copy(contents, self).map(|_| ())
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        ZipWriter::finish(*self).map_err(io::Error::other)?.flush()
    }
}

impl ArchiveBuilder for tar::Builder<TarEncoder> {
    fn add_directory(&mut self, name: &str, disk_path: &Path) -> io::Result<()> {
        let mut header = tar::Header::new_gnu();
        header.set_metadata_in_mode(&fs::metadata(disk_path)?, tar::HeaderMode::Complete);
        self.append_data(&mut header, name, io::empty())
    }

    fn add_link(&mut self, name: &str, target: &Path, disk_path: &Path) -> io::Result<()> {
        let mut header = tar::Header::new_gnu();
        header.set_metadata_in_mode(&fs::symlink_metadata(disk_path)?, tar::HeaderMode::Complete);
        header.set_size(0);
        self.append_link(&mut header, name, target)
    }

    fn add_file(
        &mut self,
        name: &str,
        _disk_path: &Path,
        metadata: &fs::Metadata,
        contents: &mut dyn Read,
    ) -> io::Result<()> {
        let mut header = tar::Header::new_gnu();
        header.set_metadata_in_mode(metadata, tar::HeaderMode::Complete);
        let mut contents = ExactLength {
            inner: contents,
            remaining: metadata.len(),
        };
        self.append_data(&mut header, name, &mut contents)
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        self.into_inner()?.finish()
    }
}

impl ArchiveBuilder for sevenz_rust2::ArchiveWriter<BlockWriter> {
    fn add_directory(&mut self, name: &str, disk_path: &Path) -> io::Result<()> {
        let name = name.trim_end_matches('/').to_string();
        #[allow(unused_mut)]
        let mut entry = SevenZipEntry::from_path(disk_path, name);
        #[cfg(unix)]
        set_sevenz_unix_attributes(&mut entry, &fs::metadata(disk_path)?);
        self.push_archive_entry::<&[u8]>(entry, None)
            .map(|_| ())
            .map_err(io::Error::other)
    }

    fn add_link(&mut self, name: &str, target: &Path, disk_path: &Path) -> io::Result<()> {
        // 7-Zip keeps a link as a file that holds the target, marked by its Unix mode.
        let mut entry = SevenZipEntry::new_file(name);
        #[cfg(unix)]
        set_sevenz_unix_attributes(&mut entry, &fs::symlink_metadata(disk_path)?);
        #[cfg(not(unix))]
        let _ = disk_path;
        let target = path_to_zip_entry_path(target);
        self.push_archive_entry(entry, Some(target.as_bytes()))
            .map(|_| ())
            .map_err(io::Error::other)
    }

    fn add_file(
        &mut self,
        name: &str,
        disk_path: &Path,
        metadata: &fs::Metadata,
        contents: &mut dyn Read,
    ) -> io::Result<()> {
        #[allow(unused_mut)]
        let mut entry = SevenZipEntry::from_path(disk_path, name.to_string());
        #[cfg(unix)]
        set_sevenz_unix_attributes(&mut entry, metadata);
        let contents = (metadata.len() > 0).then_some(contents);
        self.push_archive_entry(entry, contents)
            .map(|_| ())
            .map_err(io::Error::other)
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        sevenz_rust2::ArchiveWriter::finish(*self)?.flush()
    }
}

#[cfg(unix)]
fn set_sevenz_unix_attributes(entry: &mut SevenZipEntry, metadata: &fs::Metadata) {
    entry.has_windows_attributes = true;
    entry.windows_attributes = super::sevenz_archive::unix_attributes(metadata);
}

pub(super) fn sevenz_writer(
    file: fs::File,
) -> Result<sevenz_rust2::ArchiveWriter<BlockWriter>, String> {
    sevenz_rust2::ArchiveWriter::new(BlockWriter::new(file))
        .map_err(|error| format!("Failed to create 7z archive: {}", error))
}

pub(super) fn tar_builder(
    file: fs::File,
    format: ArchiveFormat,
) -> Result<tar::Builder<TarEncoder>, String> {
    let mut builder = tar::Builder::new(TarEncoder::new(file, format)?);
    builder.follow_symlinks(false);
    Ok(builder)
}

fn open_builder(file: fs::File, format: ArchiveFormat) -> Result<Box<dyn ArchiveBuilder>, String> {
    Ok(match format {
        ArchiveFormat::Zip => Box::new(ZipWriter::new(BlockWriter::new(file))),
        ArchiveFormat::SevenZip => Box::new(sevenz_writer(file)?),
        ArchiveFormat::Rar => return Err("RAR archives can only be extracted".to_string()),
        tar_format => Box::new(tar_builder(file, tar_format)?),
    })
}

pub(super) fn write_entries(
    builder: &mut dyn ArchiveBuilder,
    entries: Vec<(PathBuf, String)>,
    sink: Option<&ProgressSink>,
) -> io::Result<()> {
    let progress = EntryProgress::new(entries.len(), sink);
    for entry in &entries {
        write_entry(builder, entry, &progress)?;
    }
    Ok(())
}

/// Reports each entry as it is started, also when several threads write entries.
struct EntryProgress<'a> {
    started: AtomicUsize,
    total: usize,
    sink: Option<&'a ProgressSink>,
    /// Held while a larger file is read: a hard disk is much slower when it has to jump between
    /// several of them.
    reading: Mutex<()>,
}

impl<'a> EntryProgress<'a> {
    fn new(total: usize, sink: Option<&'a ProgressSink>) -> Self {
        Self {
            started: AtomicUsize::new(0),
            total: total.max(1),
            sink,
            reading: Mutex::new(()),
        }
    }

    fn start(&self, entry_name: &str) -> io::Result<()> {
        if let Some(sink) = self.sink {
            sink.check_cancelled().map_err(io::Error::other)?;
            let started = self.started.fetch_add(1, Ordering::Relaxed) + 1;
            let percent = (started * 100 / self.total).min(100) as u32;
            sink.report(percent, entry_name.to_string());
        }
        Ok(())
    }
}

fn write_entry(
    builder: &mut dyn ArchiveBuilder,
    (disk_path, entry_name): &(PathBuf, String),
    progress: &EntryProgress<'_>,
) -> io::Result<()> {
    progress.start(entry_name)?;

    if is_stored_as_link(disk_path) {
        let target = fs::read_link(disk_path)?;
        builder.add_link(entry_name, &target, disk_path)
    } else if entry_name.ends_with('/') {
        builder.add_directory(entry_name, disk_path)
    } else {
        let file = fs::File::open(disk_path)?;
        let metadata = file.metadata()?;
        let mut contents = CancellableReader {
            inner: file,
            sink: progress.sink,
        };
        if (ZIP_READ_ALONE_BYTES..ZIP_STREAM_BYTES).contains(&metadata.len()) {
            let mut bytes = Vec::with_capacity(metadata.len() as usize);
            {
                let _reading = progress.reading.lock();
                (&mut contents)
                    .take(metadata.len())
                    .read_to_end(&mut bytes)?;
            }
            let mut contents = CancellableReader {
                inner: bytes.as_slice().chain(contents.inner),
                sink: progress.sink,
            };
            return builder.add_file(entry_name, disk_path, &metadata, &mut contents);
        }
        builder.add_file(entry_name, disk_path, &metadata, &mut contents)
    }
}

const ZIP_READ_ALONE_BYTES: u64 = 1024 * 1024;
const MAX_ZIP_THREADS: usize = 8;
/// Files from this size on are compressed straight into the archive, one after the other.
const ZIP_STREAM_BYTES: u64 = 16 * 1024 * 1024;
/// How much one thread compresses in memory before it takes the next part.
const ZIP_PART_BYTES: u64 = 2 * 1024 * 1024;
const ZIP_PART_ENTRIES: usize = 200;
/// How much of the sources may be in memory at the same time.
const ZIP_ROUND_BYTES: u64 = 64 * 1024 * 1024;
/// How many files are measured at once, shortly before they are read: one can grow meanwhile.
const ZIP_MEASURED_ENTRIES: usize = 2048;

/// Writes a ZIP with several threads. Each one compresses the next few entries into a small
/// archive in memory; those are joined in the order of `entries`, so the result has the same
/// bytes as with one thread.
fn write_zip_entries(
    writer: &mut ZipWriter<BlockWriter>,
    entries: &[(PathBuf, String)],
    sink: Option<&ProgressSink>,
) -> io::Result<()> {
    let progress = EntryProgress::new(entries.len(), sink);
    let threads = std::thread::available_parallelism()
        .map_or(1, |cores| cores.get())
        .min(MAX_ZIP_THREADS);
    let pool = disk_threads(threads).map_err(io::Error::other)?;
    for entries in entries.chunks(ZIP_MEASURED_ENTRIES) {
        write_measured_zip_entries(writer, entries, &pool, &progress)?;
    }
    Ok(())
}

fn write_measured_zip_entries(
    writer: &mut ZipWriter<BlockWriter>,
    entries: &[(PathBuf, String)],
    pool: &rayon::ThreadPool,
    progress: &EntryProgress<'_>,
) -> io::Result<()> {
    let sizes: Vec<u64> = pool.install(|| {
        entries
            .par_iter()
            .map(|(path, _)| {
                if let Some(sink) = progress.sink {
                    sink.check_cancelled().map_err(io::Error::other)?;
                }
                Ok(fs::metadata(path).map_or(0, |metadata| metadata.len()))
            })
            .collect::<io::Result<_>>()
    })?;

    let mut start = 0;
    while start < entries.len() {
        if sizes[start] >= ZIP_STREAM_BYTES {
            write_entry(writer, &entries[start], progress)?;
            start += 1;
            continue;
        }

        let mut parts = Vec::new();
        let mut round_bytes = 0;
        while round_bytes < ZIP_ROUND_BYTES
            && start < entries.len()
            && sizes[start] < ZIP_STREAM_BYTES
        {
            let part_start = start;
            let mut part_bytes = 0;
            while start < entries.len()
                && start - part_start < ZIP_PART_ENTRIES
                && part_bytes < ZIP_PART_BYTES
                && sizes[start] < ZIP_STREAM_BYTES
            {
                part_bytes += sizes[start];
                start += 1;
            }
            parts.push(&entries[part_start..start]);
            round_bytes += part_bytes;
        }

        let compressed: Vec<io::Result<_>> = pool.install(|| {
            parts
                .par_iter()
                .map(|part| {
                    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
                    for entry in *part {
                        write_entry(&mut writer, entry, progress)?;
                    }
                    writer.finish_into_readable().map_err(io::Error::other)
                })
                .collect()
        });
        for part in compressed {
            writer.merge_archive(part?).map_err(|error| match error {
                ZipError::Io(error) => error,
                error => io::Error::other(error),
            })?;
        }
    }
    Ok(())
}

/// Compresses `source_paths` into a new archive at `destination`, or next to it with " (1)" …
/// when that name is taken. Returns the path of the archive.
pub fn create_archive_from_sources_with_sink(
    source_paths: &[PathBuf],
    destination: &Path,
    format: ArchiveFormat,
    sink: Option<&ProgressSink>,
) -> Result<PathBuf, String> {
    if format == ArchiveFormat::Rar {
        return Err("RAR archives can only be extracted".to_string());
    }
    if source_paths.is_empty() {
        return Err("No sources to compress".to_string());
    }

    let mut canonical_sources = Vec::new();
    for path in source_paths {
        let canonical = path
            .canonicalize()
            .map_err(|error| format!("Failed to resolve path: {}", error))?;
        if !canonical.exists() {
            return Err(format!("Path does not exist: {}", canonical.display()));
        }
        canonical_sources.push(canonical);
    }

    let dest_path = destination.to_path_buf();
    let parent = dest_path
        .parent()
        .ok_or_else(|| "Invalid destination path".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;

    let parent_canonical = parent
        .canonicalize()
        .map_err(|error| format!("Failed to resolve destination folder: {}", error))?;
    let dest_canonical = parent_canonical.join(
        dest_path
            .file_name()
            .ok_or_else(|| "Invalid destination file name".to_string())?,
    );

    for source in &canonical_sources {
        if source.is_dir() && dest_canonical.starts_with(source) {
            return Err(ARCHIVE_ERROR_DESTINATION_INSIDE_SELECTED_FOLDER.to_string());
        }
    }

    let entries = build_archive_entries(&canonical_sources)?;
    // The new file is this job's own, so removing it on failure never touches another file.
    let (dest_path, file) = create_unique_archive_file(&dest_path)?;
    let written = if format == ArchiveFormat::Zip {
        let mut writer = ZipWriter::new(BlockWriter::new(file));
        write_zip_entries(&mut writer, &entries, sink)
            .and_then(|()| ArchiveBuilder::finish(Box::new(writer)))
            .map_err(|error| format!("Failed to create archive: {}", error))
    } else {
        open_builder(file, format).and_then(|mut builder| {
            write_entries(builder.as_mut(), entries, sink)
                .and_then(|()| builder.finish())
                .map_err(|error| format!("Failed to create archive: {}", error))
        })
    };
    // Much of the archive is only written when it is finished, so a cancel can come after the
    // last entry.
    let written = written.and_then(|()| sink.map_or(Ok(()), ProgressSink::check_cancelled));
    if let Err(error) = written {
        let _ = fs::remove_file(&dest_path);
        if let Some(progress_sink) = sink {
            progress_sink.check_cancelled()?;
        }
        return Err(error);
    }

    Ok(dest_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn tar_entry_fails_when_the_file_got_shorter() {
        let mut shorter: &[u8] = b"abc";
        let mut contents = ExactLength {
            inner: &mut shorter,
            remaining: 5,
        };
        assert!(io::copy(&mut contents, &mut io::sink()).is_err());

        let mut longer: &[u8] = b"abcdefgh";
        let mut contents = ExactLength {
            inner: &mut longer,
            remaining: 5,
        };
        assert_eq!(io::copy(&mut contents, &mut io::sink()).unwrap(), 5);
    }

    #[cfg(unix)]
    fn create_link(target: &Path, link: &Path, _is_dir: bool) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn create_link(target: &Path, link: &Path, is_dir: bool) -> std::io::Result<()> {
        if is_dir {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }

    #[test]
    fn folder_with_broken_and_directory_links_is_compressed() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("project");
        fs::create_dir_all(source.join("real")).unwrap();
        fs::write(source.join("real").join("notes.txt"), b"notes").unwrap();

        let links_created = create_link(Path::new("missing.txt"), &source.join("broken"), false)
            .is_ok()
            && create_link(Path::new("real"), &source.join("linked"), true).is_ok()
            && create_link(
                &source.join("real").join("notes.txt"),
                &source.join("file-link"),
                false,
            )
            .is_ok();
        if !links_created {
            return;
        }

        let zip_path = temp.path().join("project.zip");
        create_archive_from_sources_with_sink(
            std::slice::from_ref(&source),
            &zip_path,
            ArchiveFormat::Zip,
            None,
        )
        .unwrap();

        let mut archive = zip::ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
        for (name, expected_link, expected_content) in [
            ("project/broken", true, "missing.txt"),
            ("project/linked", true, "real"),
            ("project/file-link", false, "notes"),
            ("project/real/notes.txt", false, "notes"),
        ] {
            let mut entry = archive.by_name(name).unwrap();
            let mut content = String::new();
            entry.read_to_string(&mut content).unwrap();
            assert_eq!(entry.is_symlink(), expected_link, "{name}");
            assert_eq!(content, expected_content, "{name}");
        }
    }

    #[test]
    fn zip_preserves_file_modified_time_in_local_time() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("notes.txt");
        fs::write(&source, b"notes").unwrap();
        let local_time = jiff::civil::datetime(2020, 7, 14, 12, 34, 56, 0);
        let modified = local_time
            .to_zoned_datetime(TimeZone::system())
            .unwrap()
            .timestamp()
            .try_into()
            .unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(modified)
            .unwrap();

        let destination = temp.path().join("notes.zip");
        let zip_path = create_archive_from_sources_with_sink(
            &[source],
            &destination,
            ArchiveFormat::Zip,
            None,
        )
        .unwrap();

        let mut archive = zip::ZipArchive::new(fs::File::open(zip_path).unwrap()).unwrap();
        let entry = archive.by_name("notes.txt").unwrap();
        assert_eq!(
            entry.last_modified(),
            Some(zip::DateTime::from_date_and_time(2020, 7, 14, 12, 34, 56).unwrap())
        );
    }

    #[test]
    fn zip_time_uses_the_given_zone_and_clamps_to_the_dos_range() {
        let zone = TimeZone::fixed(jiff::tz::offset(2));
        let time = |text: &str| text.parse::<Timestamp>().unwrap();
        let dos =
            |y, mo, d, h, mi, s| zip::DateTime::from_date_and_time(y, mo, d, h, mi, s).unwrap();

        assert_eq!(
            zip_time(time("2020-07-14T10:34:56Z"), &zone),
            dos(2020, 7, 14, 12, 34, 56)
        );
        assert_eq!(
            zip_time(time("1970-01-01T00:00:00Z"), &zone),
            zip::DateTime::default()
        );
        assert_eq!(
            zip_time(time("2200-01-01T00:00:00Z"), &zone),
            dos(2107, 12, 31, 23, 59, 58)
        );
        assert_eq!(
            zip_time(Timestamp::MAX, &zone),
            dos(2107, 12, 31, 23, 59, 58)
        );
        assert_eq!(zip_time(Timestamp::MIN, &zone), zip::DateTime::default());
    }

    #[test]
    fn zip_with_many_threads_has_the_same_bytes_as_with_one() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("project");
        for index in 0..900usize {
            let folder = source.join(format!("folder {}", index % 7));
            fs::create_dir_all(&folder).unwrap();
            // Some empty, some compressible, some not
            let contents: Vec<u8> = (0..(index % 40) * 997)
                .map(|byte| if index % 3 == 0 { byte * byte * index } else { byte / 50 } as u8)
                .collect();
            fs::write(folder.join(format!("Übung {index}.bin")), contents).unwrap();
        }
        // Too big for the memory of a thread, in the middle of the others
        fs::write(
            source.join("folder 3").join("Übung 5 big.bin"),
            vec![7; ZIP_STREAM_BYTES as usize],
        )
        .unwrap();
        for index in 0..3 {
            let contents: Vec<u8> = (0..ZIP_READ_ALONE_BYTES as usize + index)
                .map(|byte| (byte * byte * 31 / 7) as u8)
                .collect();
            fs::write(source.join(format!("photo {index}.jpg")), contents).unwrap();
        }
        fs::create_dir(source.join("empty")).unwrap();

        let entries = build_archive_entries(std::slice::from_ref(&source)).unwrap();
        let expected_path = temp.path().join("one.zip");
        let mut builder = open_builder(
            fs::File::create(&expected_path).unwrap(),
            ArchiveFormat::Zip,
        )
        .unwrap();
        write_entries(builder.as_mut(), entries, None).unwrap();
        builder.finish().unwrap();
        let zip_path = create_archive_from_sources_with_sink(
            &[source],
            &temp.path().join("many.zip"),
            ArchiveFormat::Zip,
            None,
        )
        .unwrap();

        assert!(fs::read(expected_path).unwrap() == fs::read(zip_path).unwrap());
    }

    #[tokio::test]
    async fn packing_many_files_sends_only_a_few_updates_to_the_window() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("project");
        fs::create_dir(&source).unwrap();
        for index in 0..2000 {
            fs::write(source.join(format!("{index}.txt")), "x").unwrap();
        }
        let zip = temp.path().join("project.zip");
        let (sink, mut progress) = ProgressSink::for_test_with_progress();
        let started = std::time::Instant::now();
        let packed = tokio::task::spawn_blocking(move || {
            create_archive_from_sources_with_sink(&[source], &zip, ArchiveFormat::Zip, Some(&sink))
                .unwrap();
        });

        let mut updates = 0;
        crate::delete_job::throttle_progress(&mut progress, |_| updates += 1).await;

        packed.await.unwrap();
        let quarter_seconds = started.elapsed().as_millis() / 250;
        assert!((1..=quarter_seconds + 2).contains(&updates), "{updates}");
    }

    #[test]
    fn a_cancel_also_stops_while_a_file_in_memory_is_packed() {
        struct CancelledBuilder(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl ArchiveBuilder for CancelledBuilder {
            fn add_directory(&mut self, _: &str, _: &Path) -> io::Result<()> {
                unreachable!()
            }
            fn add_link(&mut self, _: &str, _: &Path, _: &Path) -> io::Result<()> {
                unreachable!()
            }
            fn add_file(
                &mut self,
                _: &str,
                _: &Path,
                _: &fs::Metadata,
                contents: &mut dyn Read,
            ) -> io::Result<()> {
                self.0.store(true, Ordering::Relaxed);
                io::copy(contents, &mut io::sink()).map(|_| ())
            }
            fn finish(self: Box<Self>) -> io::Result<()> {
                unreachable!()
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("photo.jpg");
        fs::write(&file, vec![1; ZIP_READ_ALONE_BYTES as usize]).unwrap();
        let (sink, cancel) = ProgressSink::for_test();

        let written = write_entry(
            &mut CancelledBuilder(cancel),
            &(file, "photo.jpg".to_string()),
            &EntryProgress::new(1, Some(&sink)),
        );

        assert!(written.is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_cancel_after_the_last_entry_was_read_leaves_no_archive() {
        use super::super::jobs::ARCHIVE_JOB_CANCELLED;
        use std::os::unix::ffi::OsStrExt;
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        fs::create_dir(&source).unwrap();
        let pipe = source.join("pipe");
        let name = std::ffi::CString::new(pipe.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        let destination = temp.path().join("a.zip");
        let (sink, cancel) = ProgressSink::for_test();

        let created = std::thread::scope(|scope| {
            scope.spawn(|| {
                // The packing waits in its last read until the pipe is closed.
                let mut writer = fs::OpenOptions::new().write(true).open(&pipe).unwrap();
                writer.write_all(b"last").unwrap();
                std::thread::sleep(std::time::Duration::from_millis(200));
                cancel.store(true, Ordering::Relaxed);
            });
            create_archive_from_sources_with_sink(
                std::slice::from_ref(&source),
                &destination,
                ArchiveFormat::Zip,
                Some(&sink),
            )
        });

        assert_eq!(created.unwrap_err(), ARCHIVE_JOB_CANCELLED);
        assert!(!destination.exists());
    }

    /// The last bytes are written when the archive is finished.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_full_disk_is_an_error_for_a_small_archive_too() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("a.txt");
        fs::write(&source, b"alpha").unwrap();

        for format in [
            ArchiveFormat::Zip,
            ArchiveFormat::SevenZip,
            ArchiveFormat::Tar,
            ArchiveFormat::TarGz,
            ArchiveFormat::TarXz,
            ArchiveFormat::TarZst,
            ArchiveFormat::TarBz2,
        ] {
            let full = fs::OpenOptions::new()
                .write(true)
                .open("/dev/full")
                .unwrap();
            let entries = vec![(source.clone(), "a.txt".to_string())];
            let written = open_builder(full, format).and_then(|mut builder| {
                write_entries(builder.as_mut(), entries, None)
                    .and_then(|()| builder.finish())
                    .map_err(|error| error.to_string())
            });
            assert!(written.unwrap_err().contains("No space left"), "{format:?}");
        }
    }

    #[test]
    fn compressing_twice_to_the_same_name_keeps_both_archives() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("a.txt");
        fs::write(&source, b"alpha").unwrap();
        let destination = temp.path().join("a.zip");

        let first = create_archive_from_sources_with_sink(
            std::slice::from_ref(&source),
            &destination,
            ArchiveFormat::Zip,
            None,
        )
        .unwrap();
        let first_bytes = fs::read(&first).unwrap();
        let second = create_archive_from_sources_with_sink(
            std::slice::from_ref(&source),
            &destination,
            ArchiveFormat::Zip,
            None,
        )
        .unwrap();

        assert_eq!(first, destination);
        assert_eq!(second, temp.path().join("a (1).zip"));
        assert_eq!(fs::read(&first).unwrap(), first_bytes);
        assert!(second.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn failed_compression_leaves_no_archive_and_keeps_existing_files() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("project");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("a.txt"), b"a").unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(source.join("socket")).unwrap();

        let zip_path = temp.path().join("project.zip");
        fs::write(&zip_path, b"someone else's file").unwrap();
        assert!(create_archive_from_sources_with_sink(
            &[source],
            &zip_path,
            ArchiveFormat::Zip,
            None
        )
        .is_err());
        assert_eq!(fs::read(&zip_path).unwrap(), b"someone else's file");
        assert!(!temp.path().join("project (1).zip").exists());
    }
}
