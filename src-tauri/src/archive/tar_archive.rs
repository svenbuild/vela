// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use super::extract::{CancellableReader, ExtractOptions};
use super::extract_output::{
    finish_plan, push_planned, safe_entry_path, EntryWriter, PlannedEntry,
};
use super::format::ArchiveFormat;
use super::jobs::ProgressSink;

pub(super) fn decompressed<R: Read + 'static>(
    file: R,
    format: ArchiveFormat,
) -> Result<Box<dyn Read>, String> {
    let reader = BufReader::new(file);
    Ok(match format {
        ArchiveFormat::Tar => Box::new(reader),
        ArchiveFormat::TarGz => Box::new(flate2::bufread::MultiGzDecoder::new(reader)),
        ArchiveFormat::TarXz => Box::new(xz2::bufread::XzDecoder::new_multi_decoder(reader)),
        ArchiveFormat::TarZst => Box::new(
            zstd::stream::read::Decoder::with_buffer(reader)
                .map_err(|error| format!("Failed to read zstd stream: {}", error))?,
        ),
        ArchiveFormat::TarBz2 => Box::new(bzip2::bufread::MultiBzDecoder::new(reader)),
        _ => return Err("Not a tar archive".to_string()),
    })
}

type TarReader<'a> = CancellableReader<'a, Box<dyn Read>>;

/// A read error, or the cancel that caused it.
fn read_error(sink: Option<&ProgressSink>, what: &str, error: io::Error) -> String {
    if let Some(Err(cancelled)) = sink.map(ProgressSink::check_cancelled) {
        return cancelled;
    }
    format!("Failed to read {}: {}", what, error)
}

/// Calls `visit` with the archive index of every tar entry, in archive order. Reading stops
/// as soon as the job is cancelled, also inside a long entry.
fn for_each_entry<'s>(
    path: &Path,
    format: ArchiveFormat,
    sink: Option<&'s ProgressSink>,
    mut visit: impl FnMut(usize, &mut tar::Entry<'_, TarReader<'s>>) -> Result<(), String>,
) -> Result<(), String> {
    let file =
        fs::File::open(path).map_err(|error| format!("Failed to open archive: {}", error))?;
    let mut archive = tar::Archive::new(CancellableReader {
        inner: decompressed(file, format)?,
        sink,
    });
    let entries = archive
        .entries()
        .map_err(|error| read_error(sink, "tar entries", error))?;
    for (archive_index, entry) in entries.enumerate() {
        let mut entry = entry.map_err(|error| read_error(sink, "tar entry", error))?;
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

fn is_extracted_type(entry_type: tar::EntryType) -> bool {
    entry_type.is_dir()
        || entry_type.is_file()
        || entry_type.is_symlink()
        || entry_type.is_hard_link()
}

/// Identifies one version of an archive file.
#[derive(PartialEq)]
struct PlanKey {
    path: PathBuf,
    length: u64,
    modified: Option<SystemTime>,
}

impl PlanKey {
    fn of(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_path_buf(),
            length: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// The plan of the last conflict check. Reading a compressed tar means decompressing all of
/// it, so the extraction that follows the check reuses this instead of reading it again.
static REMEMBERED_PLAN: Mutex<Option<(PlanKey, Vec<PlannedEntry>)>> = Mutex::new(None);

fn take_remembered_plan(key: &PlanKey) -> Option<Vec<PlannedEntry>> {
    let mut remembered = REMEMBERED_PLAN.lock().ok()?;
    match remembered.take() {
        Some((remembered_key, entries)) if remembered_key == *key => Some(entries),
        _ => None,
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
            let mut entries = Vec::new();
            for_each_entry(path, format, sink, |archive_index, entry| {
                let entry_type = entry.header().entry_type();
                if !is_extracted_type(entry_type) {
                    return Ok(());
                }
                let planned = PlannedEntry {
                    relative_path: entry_path(entry)?,
                    is_dir: entry_type.is_dir(),
                    size: entry.size(),
                    archive_index,
                };
                push_planned(&mut entries, planned, sink)
            })?;
            entries
        }
    };
    if let (true, Some(key), Ok(mut remembered)) = (remember, key, REMEMBERED_PLAN.lock()) {
        *remembered = Some((key, entries.clone()));
    }
    Ok(entries)
}

pub fn extract(
    path: &Path,
    format: ArchiveFormat,
    dest_dir: &Path,
    options: ExtractOptions<'_>,
) -> Result<(), String> {
    let entries = finish_plan(
        plan(path, format, options.sink, false)?,
        options.root_folder,
    )?;
    let mut writer = EntryWriter::start(
        path,
        dest_dir,
        entries,
        options.conflict_resolutions,
        options.sink,
    )?;
    let mut indexes_by_path: HashMap<PathBuf, usize> = HashMap::new();

    for_each_entry(path, format, options.sink, |archive_index, entry| {
        if writer.planned(archive_index).is_none() {
            return Ok(());
        }
        let entry_type = entry.header().entry_type();
        let relative_path = entry_path(entry)?;

        let written = if entry_type.is_symlink() {
            // Like zip: a link becomes a regular file that holds the link target.
            let target = entry.link_name_bytes().unwrap_or_default().into_owned();
            writer.write(archive_index, &mut target.as_slice(), None, false)
        } else if entry_type.is_hard_link() {
            let target = entry
                .link_name()
                .map_err(|error| format!("Failed to read tar link: {}", error))?
                .unwrap_or_default();
            let target_index = indexes_by_path
                .get(&safe_entry_path(&target)?)
                .ok_or_else(|| format!("Tar link target is missing: {}", target.display()))?;
            // A link to a file the user chose to skip is skipped as well.
            let Some(target_output) = writer.output_of(*target_index) else {
                return Ok(());
            };
            let mut target_file = fs::File::open(target_output)
                .map_err(|error| format!("Failed to read tar link target: {}", error))?;
            let mode = entry.header().mode().ok();
            writer.write(archive_index, &mut target_file, mode, false)
        } else {
            let mode = entry.header().mode().ok();
            writer.write(archive_index, entry, mode, false)
        };
        indexes_by_path.insert(relative_path, archive_index);
        written
    })?;

    writer.commit();
    Ok(())
}

pub enum TarEncoder {
    Plain(fs::File),
    Gz(flate2::write::GzEncoder<fs::File>),
    Xz(xz2::write::XzEncoder<fs::File>),
    Zst(zstd::stream::write::Encoder<'static, fs::File>),
    Bz2(bzip2::write::BzEncoder<fs::File>),
}

impl TarEncoder {
    pub fn new(file: fs::File, format: ArchiveFormat) -> Result<Self, String> {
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
        match self {
            Self::Plain(file) => file.sync_all(),
            Self::Gz(encoder) => encoder.finish()?.sync_all(),
            Self::Xz(encoder) => encoder.finish()?.sync_all(),
            Self::Zst(encoder) => encoder.finish()?.sync_all(),
            Self::Bz2(encoder) => encoder.finish()?.sync_all(),
        }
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
