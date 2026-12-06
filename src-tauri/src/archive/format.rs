// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::fs;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use crate::utils::{normalize_path, open_regular_file};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarZst,
    TarBz2,
    SevenZip,
    Rar,
}

const MAGIC_BYTES: &[(&[u8], ArchiveFormat)] = &[
    (b"PK\x03\x04", ArchiveFormat::Zip),
    (b"PK\x05\x06", ArchiveFormat::Zip),
    (b"PK\x07\x08", ArchiveFormat::Zip),
    (b"\x1f\x8b", ArchiveFormat::TarGz),
    (b"\xfd7zXZ\x00", ArchiveFormat::TarXz),
    (b"\x28\xb5\x2f\xfd", ArchiveFormat::TarZst),
    (b"BZh", ArchiveFormat::TarBz2),
    (b"7z\xbc\xaf\x27\x1c", ArchiveFormat::SevenZip),
    (b"Rar!\x1a\x07", ArchiveFormat::Rar),
];

const TAR_MAGIC_OFFSET: usize = 257;
const TAR_MAGIC: &[u8] = b"ustar";

/// File name endings per format. The first one is used for new archives.
const FILE_NAME_SUFFIXES: &[(&str, ArchiveFormat)] = &[
    (".zip", ArchiveFormat::Zip),
    (".tar.gz", ArchiveFormat::TarGz),
    (".tgz", ArchiveFormat::TarGz),
    (".tar.xz", ArchiveFormat::TarXz),
    (".txz", ArchiveFormat::TarXz),
    (".tar.zst", ArchiveFormat::TarZst),
    (".tzst", ArchiveFormat::TarZst),
    (".tar.bz2", ArchiveFormat::TarBz2),
    (".tbz2", ArchiveFormat::TarBz2),
    (".tbz", ArchiveFormat::TarBz2),
    (".tar", ArchiveFormat::Tar),
    (".7z", ArchiveFormat::SevenZip),
    (".rar", ArchiveFormat::Rar),
];

fn matching_suffix(file_name: &str) -> Option<(&'static str, ArchiveFormat)> {
    let lower_name = file_name.to_lowercase();
    FILE_NAME_SUFFIXES
        .iter()
        .find(|(suffix, _)| lower_name.len() > suffix.len() && lower_name.ends_with(suffix))
        .copied()
}

impl ArchiveFormat {
    pub fn suffix(self) -> &'static str {
        FILE_NAME_SUFFIXES
            .iter()
            .find(|(_, format)| *format == self)
            .map(|(suffix, _)| *suffix)
            .unwrap_or(".zip")
    }

    pub fn from_file_name(file_name: &str) -> Option<Self> {
        matching_suffix(file_name).map(|(_, format)| format)
    }

    /// Detects the format from the first bytes of the file. A compressed stream counts as a
    /// compressed tar archive when it holds a tar header or is named like one. Zips with data
    /// in front (self-extracting) are found by their central directory. Old tar files without
    /// the "ustar" marker fall back to the name.
    pub fn detect(path: &Path) -> Result<Self, String> {
        // A FIFO or device fails here instead of blocking.
        let file = open_regular_file(path, true)
            .map_err(|error| format!("Failed to open archive: {}", error))?;
        let header =
            read_tar_header(&file).map_err(|error| format!("Failed to read archive: {}", error))?;
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let named = Self::from_file_name(&file_name);

        if let Some((_, format)) = MAGIC_BYTES
            .iter()
            .find(|(magic, _)| header.starts_with(magic))
        {
            let is_tar_stream = !format.is_compressed_tar()
                || named == Some(*format)
                || holds_tar_header(&file, *format);
            return if is_tar_stream {
                Ok(*format)
            } else {
                Err("Unsupported archive format".to_string())
            };
        }

        if is_tar_header(&header) || named == Some(ArchiveFormat::Tar) {
            return Ok(ArchiveFormat::Tar);
        }

        if zip::ZipArchive::new(file).is_ok() {
            return Ok(ArchiveFormat::Zip);
        }

        Err("Unsupported archive format".to_string())
    }

    fn is_compressed_tar(self) -> bool {
        matches!(
            self,
            ArchiveFormat::TarGz
                | ArchiveFormat::TarXz
                | ArchiveFormat::TarZst
                | ArchiveFormat::TarBz2
        )
    }
}

fn read_tar_header(reader: impl Read) -> std::io::Result<Vec<u8>> {
    let mut header = Vec::with_capacity(TAR_MAGIC_OFFSET + TAR_MAGIC.len());
    reader
        .take((TAR_MAGIC_OFFSET + TAR_MAGIC.len()) as u64)
        .read_to_end(&mut header)?;
    Ok(header)
}

fn is_tar_header(header: &[u8]) -> bool {
    header.get(TAR_MAGIC_OFFSET..) == Some(TAR_MAGIC)
}

/// Whether the decompressed stream starts with a tar header, so a plain `notes.txt.gz` is
/// not offered for extraction.
fn holds_tar_header(file: &fs::File, format: ArchiveFormat) -> bool {
    file.try_clone()
        .ok()
        .filter(|mut file| file.rewind().is_ok())
        .and_then(|file| super::tar_archive::decompressed(file, format).ok())
        .and_then(|stream| read_tar_header(stream).ok())
        .is_some_and(|header| is_tar_header(&header))
}

/// The folder name for "Extract to …" when `path` is an archive Vela can extract.
fn folder_name_if_archive(path: &str) -> Option<String> {
    let path = PathBuf::from(normalize_path(path));
    ArchiveFormat::detect(&path).ok()?;
    archive_stem(&path)
}

#[tauri::command]
pub async fn extract_folder_name(path: String) -> Option<String> {
    tokio::task::spawn_blocking(move || folder_name_if_archive(&path))
        .await
        .ok()
        .flatten()
}

/// The archive name without its archive ending, e.g. "photos" for "photos.tar.gz".
pub fn archive_stem(archive: &Path) -> Option<String> {
    let file_name = archive.file_name()?.to_string_lossy().to_string();
    match matching_suffix(&file_name) {
        Some((suffix, _)) => Some(file_name[..file_name.len() - suffix.len()].to_string()),
        None => archive
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string()),
    }
}

/// Gives `path` the ending of `format` unless it already has it.
pub fn with_format_suffix(path: &Path, format: ArchiveFormat) -> PathBuf {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    if ArchiveFormat::from_file_name(&file_name) == Some(format) {
        return path.to_path_buf();
    }
    path.with_file_name(format!("{}{}", file_name, format.suffix()))
}

const MAX_NAME_ATTEMPTS: u32 = 10_000;

/// Creates a new, empty archive file at `path`, or at "name (1).ending", "name (2).ending" …
/// when that is taken. The file is created with `create_new`, so two jobs never get the same.
pub fn create_unique_archive_file(path: &Path) -> Result<(PathBuf, fs::File), String> {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let suffix_length = matching_suffix(&file_name).map_or(0, |(suffix, _)| suffix.len());
    let (stem, suffix) = file_name.split_at(file_name.len() - suffix_length);

    for index in 0..MAX_NAME_ATTEMPTS {
        let candidate = if index == 0 {
            path.to_path_buf()
        } else {
            path.with_file_name(format!("{} ({}){}", stem, index, suffix))
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Failed to create archive: {}", error)),
        }
    }
    Err(format!(
        "Failed to create archive: {} is taken",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_by_magic_bytes_not_name() {
        let temp = tempfile::tempdir().unwrap();
        for (magic, format) in MAGIC_BYTES {
            let path = temp.path().join("renamed.bin");
            fs::write(&path, magic).unwrap();
            if format.is_compressed_tar() {
                // A compressed stream needs a tar inside or a tar name.
                assert!(ArchiveFormat::detect(&path).is_err());
                let named = temp.path().join(format!("named{}", format.suffix()));
                fs::write(&named, magic).unwrap();
                assert_eq!(ArchiveFormat::detect(&named).unwrap(), *format);
            } else {
                assert_eq!(ArchiveFormat::detect(&path).unwrap(), *format);
            }
        }

        let mut tar_header = vec![0u8; 512];
        tar_header[TAR_MAGIC_OFFSET..TAR_MAGIC_OFFSET + 5].copy_from_slice(TAR_MAGIC);
        let tar_path = temp.path().join("no-extension");
        fs::write(&tar_path, &tar_header).unwrap();
        assert_eq!(
            ArchiveFormat::detect(&tar_path).unwrap(),
            ArchiveFormat::Tar
        );

        let text_path = temp.path().join("notes.zip");
        fs::write(&text_path, b"just text").unwrap();
        assert!(ArchiveFormat::detect(&text_path).is_err());
    }

    #[test]
    fn names_and_stems_use_the_full_archive_ending() {
        assert_eq!(
            ArchiveFormat::from_file_name("Photos.TAR.GZ"),
            Some(ArchiveFormat::TarGz)
        );
        assert_eq!(
            ArchiveFormat::from_file_name("a.tbz2"),
            Some(ArchiveFormat::TarBz2)
        );
        assert_eq!(ArchiveFormat::from_file_name("a.gz"), None);
        assert_eq!(ArchiveFormat::from_file_name(".zip"), None);
        assert_eq!(
            archive_stem(Path::new("/x/photos.tar.zst")).as_deref(),
            Some("photos")
        );
        assert_eq!(archive_stem(Path::new("/x/a.b.7z")).as_deref(), Some("a.b"));
        assert_eq!(
            with_format_suffix(Path::new("/x/backup"), ArchiveFormat::TarXz),
            Path::new("/x/backup.tar.xz")
        );
        assert_eq!(
            with_format_suffix(Path::new("/x/backup.7z"), ArchiveFormat::SevenZip),
            Path::new("/x/backup.7z")
        );
    }

    #[test]
    fn unique_archive_file_keeps_the_double_ending_and_never_reuses_a_name() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.tar.gz");
        assert_eq!(create_unique_archive_file(&path).unwrap().0, path);
        assert_eq!(
            create_unique_archive_file(&path).unwrap().0,
            temp.path().join("a (1).tar.gz")
        );
        assert_eq!(
            create_unique_archive_file(&path).unwrap().0,
            temp.path().join("a (2).tar.gz")
        );
    }

    #[test]
    fn gzip_without_a_tar_inside_is_not_an_archive_but_a_renamed_tar_gz_is() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let gzip = |path: &Path, data: &[u8]| {
            let mut encoder = flate2::write::GzEncoder::new(
                fs::File::create(path).unwrap(),
                flate2::Compression::default(),
            );
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap();
        };

        let notes = temp.path().join("notes.txt.gz");
        gzip(&notes, b"just text");
        assert!(ArchiveFormat::detect(&notes).is_err());
        assert_eq!(folder_name_if_archive(&notes.to_string_lossy()), None);

        let mut tar_bytes = Vec::new();
        {
            let mut builder = tar::Builder::new(&mut tar_bytes);
            let mut header = tar::Header::new_ustar();
            header.set_size(1);
            header.set_cksum();
            builder
                .append_data(&mut header, "a.txt", &b"a"[..])
                .unwrap();
            builder.finish().unwrap();
        }
        let renamed = temp.path().join("backup.bin");
        gzip(&renamed, &tar_bytes);
        assert_eq!(
            ArchiveFormat::detect(&renamed).unwrap(),
            ArchiveFormat::TarGz
        );
        assert_eq!(
            folder_name_if_archive(&renamed.to_string_lossy()).as_deref(),
            Some("backup")
        );
    }

    #[test]
    fn self_extracting_zip_with_data_in_front_is_found() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let mut zip_bytes = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut zip_bytes);
            writer
                .start_file("a.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"alpha").unwrap();
            writer.finish().unwrap();
        }
        let mut sfx = b"MZ fake program stub".repeat(20);
        sfx.extend_from_slice(zip_bytes.get_ref());
        let path = temp.path().join("setup.exe");
        fs::write(&path, &sfx).unwrap();

        assert_eq!(ArchiveFormat::detect(&path).unwrap(), ArchiveFormat::Zip);
        let dest = temp.path().join("dest");
        super::super::extract::extract_zip_to_directory(&path, &dest, None, None).unwrap();
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"alpha");
    }
}
