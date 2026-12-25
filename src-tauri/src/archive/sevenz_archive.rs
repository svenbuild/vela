// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::Read;
use std::path::Path;

use sevenz_rust2::{Archive, ArchiveEntry, ArchiveWriter, BlockDecoder, EncoderMethod, Password};

use super::block_io::BlockWriter;
use super::extract::{CancellableReader, ExtractOptions};
use super::extract_output::{
    finish_plan, safe_entry_path, EntryWriter, PlanBuilder, PlannedEntry, MAX_DECODER_MEMORY_KB,
};
use super::jobs::{
    ProgressSink, ARCHIVE_ERROR_TOO_LARGE, ARCHIVE_ERROR_TOO_MANY_ENTRIES,
    ARCHIVE_ERROR_WRONG_PASSWORD,
};

/// The 7z reader reserves one entry for each entry the header declares before Vela can count
/// them, and a header declares at most one entry per byte. Its size is therefore limited, so
/// that reservation stays below 1 GiB.
const MAX_HEADER_KB: usize = (1 << 30) / std::mem::size_of::<ArchiveEntry>() / 1024;

/// 7-Zip sets this attribute bit when the upper 16 bits hold a Unix file mode.
pub const UNIX_EXTENSION_ATTRIBUTE: u32 = 0x8000;
const UNIX_FILE_TYPE_MASK: u32 = 0o170000;
const UNIX_SYMLINK_TYPE: u32 = 0o120000;

fn to_password(password: Option<&[u8]>) -> Password {
    password.map_or_else(Password::empty, |bytes| {
        Password::from(String::from_utf8_lossy(bytes).as_ref())
    })
}

fn read_archive(path: &Path, password: &Password) -> Result<(fs::File, Archive), String> {
    let mut file =
        fs::File::open(path).map_err(|error| format!("Failed to open archive: {}", error))?;
    let archive =
        Archive::read_with_memory_limit(&mut file, password, MAX_HEADER_KB).map_err(|error| {
            match error {
                sevenz_rust2::Error::MaxMemLimited { .. } => {
                    ARCHIVE_ERROR_TOO_MANY_ENTRIES.to_string()
                }
                sevenz_rust2::Error::PasswordRequired if password.is_empty() => {
                    "Archive needs a password".to_string()
                }
                sevenz_rust2::Error::PasswordRequired
                | sevenz_rust2::Error::MaybeBadPassword(_) => {
                    ARCHIVE_ERROR_WRONG_PASSWORD.to_string()
                }
                _ if !password.is_empty() => ARCHIVE_ERROR_WRONG_PASSWORD.to_string(),
                other => format!("Failed to read 7z archive: {}", other),
            }
        })?;
    Ok((file, archive))
}

fn has_encrypted_blocks(archive: &Archive) -> bool {
    archive.blocks.iter().any(|block| {
        block
            .coders
            .iter()
            .any(|coder| coder.encoder_method_id() == EncoderMethod::ID_AES256_SHA256)
    })
}

pub fn is_encrypted(path: &Path) -> Result<bool, String> {
    let mut file =
        fs::File::open(path).map_err(|error| format!("Failed to open archive: {}", error))?;
    match Archive::read_with_memory_limit(&mut file, &Password::empty(), MAX_HEADER_KB) {
        Ok(archive) => Ok(has_encrypted_blocks(&archive)),
        Err(sevenz_rust2::Error::PasswordRequired) => Ok(true),
        Err(error) => Err(format!("Failed to read 7z archive: {}", error)),
    }
}

fn plan_entries(
    archive: &Archive,
    sink: Option<&ProgressSink>,
) -> Result<Vec<PlannedEntry>, String> {
    let mut plan = PlanBuilder::default();
    for (archive_index, entry) in archive.files.iter().enumerate() {
        if entry.is_anti_item() {
            continue;
        }
        let planned = PlannedEntry {
            relative_path: safe_entry_path(Path::new(entry.name()))?,
            is_dir: entry.is_directory(),
            size: entry.size(),
            archive_index,
            link_target: None,
            modified: entry
                .has_last_modified_date
                .then(|| std::time::SystemTime::from(entry.last_modified_date())),
        };
        plan.push(planned, sink)?;
    }
    plan.into_entries()
}

pub fn plan(
    path: &Path,
    password: Option<&[u8]>,
    sink: Option<&ProgressSink>,
) -> Result<Vec<PlannedEntry>, String> {
    let (_, archive) = read_archive(path, &to_password(password))?;
    plan_entries(&archive, sink)
}

/// Unix mode stored by 7-Zip, `None` for links and archives made on Windows.
fn entry_unix_mode(entry: &ArchiveEntry) -> Option<u32> {
    let attributes = entry.windows_attributes();
    if !entry.has_windows_attributes || attributes & UNIX_EXTENSION_ATTRIBUTE == 0 {
        return None;
    }
    let mode = attributes >> 16;
    (mode & UNIX_FILE_TYPE_MASK != UNIX_SYMLINK_TYPE).then_some(mode)
}

/// Whether an extraction reproduces the entry as it is: a file or folder, not a link or a
/// special file.
fn is_exact(entry: &ArchiveEntry) -> bool {
    let attributes = entry.windows_attributes();
    if !entry.has_windows_attributes || attributes & UNIX_EXTENSION_ATTRIBUTE == 0 {
        return true;
    }
    matches!(
        (attributes >> 16) & UNIX_FILE_TYPE_MASK,
        0 | 0o040000 | 0o100000
    )
}

pub fn extract(path: &Path, dest_dir: &Path, options: ExtractOptions<'_>) -> Result<(), String> {
    let password = to_password(options.password);
    let (mut file, archive) = read_archive(path, &password)?;
    let encrypted = !password.is_empty() && has_encrypted_blocks(&archive);
    let entries = finish_plan(plan_entries(&archive, options.sink)?, options.root_folder);
    let mut writer = EntryWriter::start(
        path,
        dest_dir,
        entries,
        options.conflict_resolutions,
        options.sink,
    )?;

    for block_index in 0..archive.blocks.len() {
        let first_index = archive.stream_map.block_first_file_index[block_index];
        let mut offset = 0;
        let mut failure = None;
        let decoder = BlockDecoder::new_with_memory_limit(
            1,
            MAX_DECODER_MEMORY_KB,
            block_index,
            &archive,
            &password,
            &mut file,
        );
        let result = decoder.for_each_entries(&mut |entry, reader| {
            let archive_index = first_index + offset;
            offset += 1;
            let written = writer.write(archive_index, reader, entry_unix_mode(entry), encrypted);
            match written {
                Ok(()) => Ok(true),
                Err(message) => {
                    failure = Some(message);
                    Ok(false)
                }
            }
        });
        if let Some(message) = failure {
            return Err(message);
        }
        result.map_err(|error| {
            if matches!(error, sevenz_rust2::Error::MaxMemLimited { .. }) {
                ARCHIVE_ERROR_TOO_LARGE.to_string()
            } else if encrypted {
                ARCHIVE_ERROR_WRONG_PASSWORD.to_string()
            } else {
                format!("Failed to read 7z archive: {}", error)
            }
        })?;
    }

    for (archive_index, entry) in archive.files.iter().enumerate() {
        if archive.stream_map.file_block_index[archive_index].is_none() {
            writer.write(
                archive_index,
                &mut std::io::empty(),
                entry_unix_mode(entry),
                false,
            )?;
        }
    }

    writer.commit()
}

/// Copies every entry that `new_path` keeps into `writer`, under its new path. 7z data is
/// compressed again.
pub(super) fn copy_into(
    path: &Path,
    writer: &mut ArchiveWriter<BlockWriter>,
    new_path: &super::rewrite::NewPath,
    sink: &ProgressSink,
) -> Result<(), String> {
    let password = Password::empty();
    let (mut file, archive) = read_archive(path, &password)?;
    let mut copy = |entry: &ArchiveEntry, reader: Option<&mut dyn Read>| -> Result<(), String> {
        sink.check_cancelled()?;
        if entry.is_anti_item() {
            return Ok(());
        }
        let Some(target_path) =
            new_path(&safe_entry_path(Path::new(entry.name()))?, is_exact(entry))?
        else {
            return Ok(());
        };
        let mut copied = entry.clone();
        copied.name = crate::utils::normalize_path(&target_path.to_string_lossy());
        let reader = reader
            .filter(|_| entry.has_stream && entry.size() > 0)
            .map(|inner| CancellableReader {
                inner,
                sink: Some(sink),
            });
        writer
            .push_archive_entry(copied, reader)
            .map(|_| ())
            .map_err(|error| format!("Failed to write 7z archive: {}", error))
    };

    for block_index in 0..archive.blocks.len() {
        let mut failure = None;
        let decoder = BlockDecoder::new_with_memory_limit(
            1,
            MAX_DECODER_MEMORY_KB,
            block_index,
            &archive,
            &password,
            &mut file,
        );
        let result =
            decoder.for_each_entries(&mut |entry, reader| match copy(entry, Some(reader)) {
                Ok(()) => Ok(true),
                Err(message) => {
                    failure = Some(message);
                    Ok(false)
                }
            });
        if let Some(message) = failure {
            return Err(message);
        }
        result.map_err(|error| format!("Failed to read 7z archive: {}", error))?;
    }
    for (archive_index, entry) in archive.files.iter().enumerate() {
        if archive.stream_map.file_block_index[archive_index].is_none() {
            copy(entry, None)?;
        }
    }
    Ok(())
}

/// Unix mode and file type bits in the form 7-Zip stores them.
#[cfg(unix)]
pub fn unix_attributes(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x20;
    let windows_attributes = if metadata.is_dir() {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_ARCHIVE
    };
    UNIX_EXTENSION_ATTRIBUTE | (metadata.mode() << 16) | windows_attributes
}
