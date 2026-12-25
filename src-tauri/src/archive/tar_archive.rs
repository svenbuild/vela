// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::SystemTime;

use super::block_io::BlockWriter;
use super::extract::{copy_with_periodic_cancel, CancellableReader, ExtractOptions, RootFolder};
use super::extract_output::{
    finish_plan, safe_entry_path, EntryWriter, PlanBuilder, PlannedEntry, MAX_ARCHIVE_ENTRIES,
    MAX_DECODER_MEMORY_KB,
};
use super::format::ArchiveFormat;
use super::jobs::{ProgressSink, ARCHIVE_ERROR_TOO_LARGE, ARCHIVE_ERROR_TOO_MANY_ENTRIES};

/// Headers, long names and pax records allowed in front of each entry's data. The tar crate
/// reads them into memory, so they must stay small.
const MAX_ENTRY_METADATA_BYTES: u64 = 1024 * 1024;
const ARCHIVE_CHANGED: &str = "The archive changed while it was being extracted";

pub(super) fn decompressed<R: Read + 'static>(
    file: R,
    format: ArchiveFormat,
) -> Result<Box<dyn Read>, String> {
    let reader = BufReader::new(file);
    Ok(match format {
        ArchiveFormat::Tar => Box::new(reader),
        ArchiveFormat::TarGz => Box::new(flate2::bufread::MultiGzDecoder::new(reader)),
        ArchiveFormat::TarXz => {
            let stream = xz2::stream::Stream::new_auto_decoder(
                MAX_DECODER_MEMORY_KB as u64 * 1024,
                xz2::stream::CONCATENATED,
            )
            .map_err(|error| format!("Failed to read xz stream: {}", error))?;
            Box::new(xz2::bufread::XzDecoder::new_stream(reader, stream))
        }
        ArchiveFormat::TarZst => Box::new(
            zstd::stream::read::Decoder::with_buffer(reader)
                .map_err(|error| format!("Failed to read zstd stream: {}", error))?,
        ),
        ArchiveFormat::TarBz2 => Box::new(bzip2::bufread::MultiBzDecoder::new(reader)),
        _ => return Err("Not a tar archive".to_string()),
    })
}

/// Fails instead of reading past `limit`, which `for_each_entry` sets for each entry.
struct BoundedReader<R> {
    inner: R,
    position: u64,
    limit: Rc<Cell<u64>>,
}

impl<R: Read> Read for BoundedReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let allowed = self.limit.get().saturating_sub(self.position);
        if allowed == 0 {
            return Err(io::Error::other(ARCHIVE_ERROR_TOO_LARGE));
        }
        let length = buffer
            .len()
            .min(usize::try_from(allowed).unwrap_or(usize::MAX));
        let count = self.inner.read(&mut buffer[..length])?;
        self.position += count as u64;
        Ok(count)
    }
}

type TarReader<'a> = BoundedReader<CancellableReader<'a, Box<dyn Read>>>;

/// A read error, or the cancel or limit that caused it.
fn read_error(sink: Option<&ProgressSink>, what: &str, error: io::Error) -> String {
    if let Some(Err(cancelled)) = sink.map(ProgressSink::check_cancelled) {
        return cancelled;
    }
    if error.to_string().contains(ARCHIVE_ERROR_TOO_LARGE) {
        return ARCHIVE_ERROR_TOO_LARGE.to_string();
    }
    format!("Failed to read {}: {}", what, error)
}

/// Calls `visit` with the archive index of every tar entry, in archive order. Reading stops
/// as soon as the job is cancelled, also inside a long entry, and once there are too many
/// entries or too much data in front of one.
fn for_each_entry<'s>(
    path: &Path,
    format: ArchiveFormat,
    sink: Option<&'s ProgressSink>,
    mut visit: impl FnMut(usize, &mut tar::Entry<'_, TarReader<'s>>) -> Result<(), String>,
) -> Result<(), String> {
    let file =
        fs::File::open(path).map_err(|error| format!("Failed to open archive: {}", error))?;
    let limit = Rc::new(Cell::new(MAX_ENTRY_METADATA_BYTES));
    let mut archive = tar::Archive::new(BoundedReader {
        inner: CancellableReader {
            inner: decompressed(file, format)?,
            sink,
        },
        position: 0,
        limit: limit.clone(),
    });
    let entries = archive
        .entries()
        .map_err(|error| read_error(sink, "tar entries", error))?;
    for (archive_index, entry) in entries.enumerate() {
        if archive_index >= MAX_ARCHIVE_ENTRIES {
            return Err(ARCHIVE_ERROR_TOO_MANY_ENTRIES.to_string());
        }
        let mut entry = entry.map_err(|error| read_error(sink, "tar entry", error))?;
        // For a sparse file `size` is the expanded size, which is more than it takes here.
        let data_end = entry
            .raw_file_position()
            .saturating_add(entry.size().div_ceil(512).saturating_mul(512));
        limit.set(data_end.saturating_add(MAX_ENTRY_METADATA_BYTES));
        visit(archive_index, &mut entry)?;
    }
    Ok(())
}

fn entry_path(entry: &tar::Entry<'_, TarReader<'_>>) -> Result<PathBuf, String> {
    let path = entry
        .path()
        .map_err(|error| format!("Failed to read tar entry path: {}", error))?;
    safe_entry_path(&path)
}

/// Regular files include contiguous (`7`) and GNU sparse (`S`) files; the tar crate fills in
/// the holes of sparse files. Devices, FIFOs and similar entries are not extracted.
fn is_regular_file(entry_type: tar::EntryType) -> bool {
    entry_type.is_file() || entry_type.is_contiguous() || entry_type.is_gnu_sparse()
}

/// Turns tar entries into planned entries, the same way for the plan and the extraction.
#[derive(Default)]
struct TarPlanner {
    /// Archive index and size of each path seen so far.
    seen: HashMap<PathBuf, (usize, u64)>,
}

impl TarPlanner {
    /// `None` for entries that are not extracted. A hard link counts with the size of its
    /// target, because it is copied where the file system has no hard links.
    fn plan(
        &mut self,
        archive_index: usize,
        entry: &tar::Entry<'_, TarReader<'_>>,
    ) -> Result<Option<PlannedEntry>, String> {
        let entry_type = entry.header().entry_type();
        let (size, link_target) = if entry_type.is_hard_link() {
            let target = self.link_target(entry)?;
            (
                target.map_or(0, |(_, size)| size),
                target.map(|(index, _)| index),
            )
        } else if entry_type.is_dir() || entry_type.is_symlink() || is_regular_file(entry_type) {
            (entry.size(), None)
        } else {
            return Ok(None);
        };
        let relative_path = entry_path(entry)?;
        self.seen
            .insert(relative_path.clone(), (archive_index, size));
        Ok(Some(PlannedEntry {
            relative_path,
            is_dir: entry_type.is_dir(),
            size,
            archive_index,
            link_target,
            modified: entry
                .header()
                .mtime()
                .ok()
                .map(|seconds| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds)),
        }))
    }

    /// Archive index and size of the entry a hard link points to.
    fn link_target(
        &self,
        entry: &tar::Entry<'_, TarReader<'_>>,
    ) -> Result<Option<(usize, u64)>, String> {
        let target = entry
            .link_name()
            .map_err(|error| format!("Failed to read tar link: {}", error))?
            .unwrap_or_default();
        Ok(self.seen.get(&safe_entry_path(&target)?).copied())
    }
}

/// Identifies one version of an archive file.
#[derive(Clone, PartialEq)]
pub(super) struct PlanKey {
    path: PathBuf,
    length: u64,
    modified: Option<SystemTime>,
    /// Device and inode.
    #[cfg(unix)]
    file: (u64, u64),
}

impl PlanKey {
    pub(super) fn of(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_path_buf(),
            length: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            file: {
                use std::os::unix::fs::MetadataExt;
                (metadata.dev(), metadata.ino())
            },
        })
    }
}

/// The plans of the last conflict checks and of the last extractions of single entries, one per
/// archive. Reading a compressed tar means decompressing all of it, so the next extraction
/// reuses this instead of reading it again. The extraction compares every entry with it, so a
/// changed archive is noticed.
static REMEMBERED_PLANS: Mutex<Vec<(PlanKey, Vec<PlannedEntry>)>> = Mutex::new(Vec::new());
const MAX_REMEMBERED_PLANS: usize = 8;

fn take_remembered_plan(key: &PlanKey) -> Option<Vec<PlannedEntry>> {
    let mut remembered = REMEMBERED_PLANS.lock().ok()?;
    let index = remembered
        .iter()
        .position(|(remembered_key, _)| remembered_key == key)?;
    Some(remembered.remove(index).1)
}

fn remember_plan(key: PlanKey, entries: Vec<PlannedEntry>) {
    if let Ok(mut remembered) = REMEMBERED_PLANS.lock() {
        remembered.retain(|(remembered_key, _)| *remembered_key != key);
        if remembered.len() == MAX_REMEMBERED_PLANS {
            remembered.remove(0);
        }
        remembered.push((key, entries));
    }
}

/// Lists the entries. With `remember`, the plan is kept for the next call for the same file.
pub fn plan(
    path: &Path,
    format: ArchiveFormat,
    sink: Option<&ProgressSink>,
    remember: bool,
) -> Result<Vec<PlannedEntry>, String> {
    let key = PlanKey::of(path);
    let remembered = key.as_ref().and_then(take_remembered_plan);
    let entries = match remembered {
        Some(entries) => entries,
        None => {
            let mut builder = PlanBuilder::default();
            let mut planner = TarPlanner::default();
            for_each_entry(path, format, sink, |archive_index, entry| {
                match planner.plan(archive_index, entry)? {
                    Some(planned) => builder.push(planned, sink),
                    None => Ok(()),
                }
            })?;
            builder.into_entries()?
        }
    };
    if let (true, Some(key)) = (remember, key) {
        remember_plan(key, entries.clone());
    }
    Ok(entries)
}

pub fn extract(
    path: &Path,
    format: ArchiveFormat,
    dest_dir: &Path,
    options: ExtractOptions<'_>,
) -> Result<(), String> {
    let key = PlanKey::of(path);
    let planned = plan(path, format, options.sink, false)?;
    let mut writer = EntryWriter::start(
        path,
        dest_dir,
        finish_plan(planned.clone(), options.root_folder),
        options.conflict_resolutions,
        options.sink,
    )?;
    // Files that planned hard links point to. When the user skipped one, its data is kept
    // in a private unnamed file so that the links still get it.
    let link_targets: HashSet<usize> = planned
        .iter()
        .filter(|entry| writer.planned(entry.archive_index).is_some())
        .filter_map(|entry| entry.link_target)
        .collect();
    let mut skipped_targets: Option<fs::File> = None;
    let mut skipped_data: HashMap<usize, (u64, u64)> = HashMap::new();
    let mut expected = planned.iter();
    let mut planner = TarPlanner::default();

    for_each_entry(path, format, options.sink, |archive_index, entry| {
        let Some(entry_plan) = planner.plan(archive_index, entry)? else {
            return Ok(());
        };
        if expected.next() != Some(&entry_plan) {
            return Err(ARCHIVE_CHANGED.to_string());
        }
        let entry_type = entry.header().entry_type();
        let is_planned = writer.planned(archive_index).is_some();
        // A hard link that is extracted needs its target's data, even when the target is not.
        let keeps_data = link_targets.contains(&archive_index)
            && !entry_type.is_symlink()
            && !entry_type.is_hard_link();
        if !is_planned && !keeps_data {
            return Ok(());
        }
        let mode = entry.header().mode().ok();

        if entry_type.is_symlink() {
            // Like zip: a link becomes a regular file that holds the link target.
            let target = entry.link_name_bytes().unwrap_or_default().into_owned();
            writer.write(archive_index, &mut target.as_slice(), None, false)
        } else if entry_type.is_hard_link() {
            let target_index = entry_plan.link_target.ok_or("Tar link target is missing")?;
            match (
                writer.output_of(target_index),
                skipped_data.get(&target_index),
            ) {
                (Some(_), _) => writer.write_hard_link(archive_index, target_index, mode),
                (None, Some(&(start, length))) => {
                    let file = skipped_targets
                        .as_mut()
                        .ok_or("Tar link target is missing")?;
                    file.seek(SeekFrom::Start(start))
                        .map_err(|error| format!("Failed to read tar link target: {}", error))?;
                    writer.write(archive_index, &mut file.take(length), mode, false)
                }
                (None, None) => Err("Tar link target is missing".to_string()),
            }
        } else {
            if is_planned {
                writer.write(archive_index, entry, mode, false)?;
            }
            if keeps_data && writer.output_of(archive_index).is_none() {
                let file =
                    match &mut skipped_targets {
                        Some(file) => file,
                        None => skipped_targets.insert(tempfile::tempfile_in(dest_dir).map_err(
                            |error| format!("Failed to create temporary file: {}", error),
                        )?),
                    };
                let start = file
                    .seek(SeekFrom::End(0))
                    .map_err(|error| format!("Failed to write temporary file: {}", error))?;
                let length = copy_with_periodic_cancel(entry, file, options.sink)?;
                skipped_data.insert(archive_index, (start, length));
            }
            Ok(())
        }
    })?;
    if expected.next().is_some() {
        return Err(ARCHIVE_CHANGED.to_string());
    }

    writer.commit()?;
    // Files are often opened from an archive one after another. The plan is only kept after a
    // success, so an archive that changed unnoticed fails once and is then read anew.
    if let (RootFolder::Select(_), Some(key)) = (options.root_folder, key) {
        remember_plan(key, planned);
    }
    Ok(())
}

/// Copies every entry that `new_path` keeps into `builder`, under its new path. Hard links
/// follow their target.
pub(super) fn copy_into(
    path: &Path,
    format: ArchiveFormat,
    builder: &mut tar::Builder<TarEncoder>,
    new_path: &super::rewrite::NewPath,
    sink: &ProgressSink,
) -> Result<(), String> {
    for_each_entry(path, format, Some(sink), |_, entry| {
        let entry_type = entry.header().entry_type();
        // Hard links are extracted as copies with the same data.
        let exact = entry_type.is_dir() || entry_type.is_hard_link() || is_regular_file(entry_type);
        let Some(target_path) = new_path(&entry_path(entry)?, exact)? else {
            return Ok(());
        };
        let mut header = entry.header().clone();
        let records = kept_pax_records(entry)?;
        if !records.is_empty() {
            let mut pax = tar::Header::new_ustar();
            pax.set_entry_type(tar::EntryType::XHeader);
            pax.set_path("PaxHeaders/entry")
                .and_then(|()| {
                    pax.set_size(records.len() as u64);
                    pax.set_mode(0o644);
                    pax.set_cksum();
                    builder.append(&pax, records.as_slice())
                })
                .map_err(|error| read_error(Some(sink), "tar entry", error))?;
        }
        let written = if entry_type.is_hard_link() || entry_type.is_symlink() {
            let mut link = entry
                .link_name()
                .map_err(|error| format!("Failed to read tar link: {}", error))?
                .unwrap_or_default()
                .into_owned();
            if entry_type.is_hard_link() {
                link = new_path(&safe_entry_path(&link)?, true)?
                    .ok_or("A hard link in the archive points to a removed entry")?;
            }
            builder.append_link(&mut header, &target_path, &link)
        } else {
            if entry_type.is_gnu_sparse() {
                // The reader fills in the holes, so the copy is a plain file.
                header.set_entry_type(tar::EntryType::Regular);
            }
            // The real size may sit in a pax record, which is not copied.
            header.set_size(entry.size());
            builder.append_data(&mut header, &target_path, entry)
        };
        written.map_err(|error| read_error(Some(sink), "tar entry", error))
    })
}

/// The pax records of `entry` (extended attributes, ACLs, exact times and the like) without
/// the path, link target, size and sparse layout, which the copy writes anew.
fn kept_pax_records(entry: &mut tar::Entry<'_, TarReader<'_>>) -> Result<Vec<u8>, String> {
    let failed =
        |error: &dyn std::fmt::Display| format!("Failed to read tar pax records: {}", error);
    let mut records = Vec::new();
    let Some(extensions) = entry.pax_extensions().map_err(|error| failed(&error))? else {
        return Ok(records);
    };
    for extension in extensions {
        let extension = extension.map_err(|error| failed(&error))?;
        let key = extension.key().map_err(|error| failed(&error))?;
        if matches!(key, "path" | "linkpath" | "size") || key.starts_with("GNU.sparse.") {
            continue;
        }
        let value = extension.value_bytes();
        // "<length> <key>=<value>\n", where the length counts its own digits.
        let body = key.len() + value.len() + 3;
        let mut length = body + 1;
        while length != body + length.to_string().len() {
            length = body + length.to_string().len();
        }
        records.extend_from_slice(format!("{} {}=", length, key).as_bytes());
        records.extend_from_slice(value);
        records.push(b'\n');
    }
    Ok(records)
}

pub enum TarEncoder {
    Plain(BlockWriter),
    Gz(flate2::write::GzEncoder<BlockWriter>),
    Xz(xz2::write::XzEncoder<BlockWriter>),
    Zst(zstd::stream::write::Encoder<'static, BlockWriter>),
    Bz2(bzip2::write::BzEncoder<BlockWriter>),
}

impl TarEncoder {
    pub fn new(file: fs::File, format: ArchiveFormat) -> Result<Self, String> {
        let file = BlockWriter::new(file);
        Ok(match format {
            ArchiveFormat::Tar => Self::Plain(file),
            ArchiveFormat::TarGz => Self::Gz(flate2::write::GzEncoder::new(
                file,
                flate2::Compression::default(),
            )),
            ArchiveFormat::TarXz => Self::Xz(xz2::write::XzEncoder::new(file, 6)),
            ArchiveFormat::TarZst => Self::Zst(
                zstd::stream::write::Encoder::new(file, 0)
                    .map_err(|error| format!("Failed to start zstd stream: {}", error))?,
            ),
            ArchiveFormat::TarBz2 => Self::Bz2(bzip2::write::BzEncoder::new(
                file,
                bzip2::Compression::default(),
            )),
            _ => return Err("Not a tar archive".to_string()),
        })
    }

    pub fn finish(self) -> io::Result<()> {
        let file = match self {
            Self::Plain(file) => file,
            Self::Gz(encoder) => encoder.finish()?,
            Self::Xz(encoder) => encoder.finish()?,
            Self::Zst(encoder) => encoder.finish()?,
            Self::Bz2(encoder) => encoder.finish()?,
        };
        file.into_file()?.sync_all()
    }
}

impl Write for TarEncoder {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(file) => file.write(buffer),
            Self::Gz(encoder) => encoder.write(buffer),
            Self::Xz(encoder) => encoder.write(buffer),
            Self::Zst(encoder) => encoder.write(buffer),
            Self::Bz2(encoder) => encoder.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(file) => file.flush(),
            Self::Gz(encoder) => encoder.flush(),
            Self::Xz(encoder) => encoder.flush(),
            Self::Zst(encoder) => encoder.flush(),
            Self::Bz2(encoder) => encoder.flush(),
        }
    }
}
