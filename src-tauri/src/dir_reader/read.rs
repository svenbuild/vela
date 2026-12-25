// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::blocking_timeout::{with_blocking_timeout, BlockingTimeoutError};
use crate::utils::{
    disk_threads, is_hidden_from_metadata, listed_metadata, metadata_times_unix_ms, normalize_path,
    path_extension_lowercase,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;
use tokio_util::sync::CancellationToken;

use super::entry_table::serialize_entries;
use super::types::{
    DirContents, DirEntry, DirEntryItemCount, DirEntryLinkMetadata, DirEntryLinkStatus,
    DirEntryLinkType, OpenedDirectoryTimes,
};

#[derive(Debug, Clone, Copy)]
struct ReadEntryOptions {
    include_shortcut_targets: bool,
    include_hard_link_counts: bool,
    include_item_counts: bool,
    include_hidden: bool,
}

impl Default for ReadEntryOptions {
    fn default() -> Self {
        Self {
            include_shortcut_targets: false,
            include_hard_link_counts: false,
            include_item_counts: false,
            include_hidden: true,
        }
    }
}

impl ReadEntryOptions {
    fn full() -> Self {
        Self {
            include_shortcut_targets: true,
            include_hard_link_counts: true,
            include_item_counts: true,
            include_hidden: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirItemCountOptions {
    #[serde(default)]
    include_hidden: bool,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadDirOptions {
    include_shortcut_targets: bool,
    include_hard_link_counts: bool,
    include_item_counts: Option<bool>,
    include_hidden_item_counts: Option<bool>,
    directories_only: Option<bool>,
    /// A large folder may come with the metadata that Windows keeps in the folder itself, see
    /// `DirContents::from_directory`.
    from_directory: Option<bool>,
}

impl From<Option<ReadDirOptions>> for ReadEntryOptions {
    fn from(options: Option<ReadDirOptions>) -> Self {
        let options = options.unwrap_or_default();

        Self {
            include_shortcut_targets: options.include_shortcut_targets,
            include_hard_link_counts: options.include_hard_link_counts,
            include_item_counts: options.include_item_counts.unwrap_or(false),
            include_hidden: options.include_hidden_item_counts.unwrap_or(true),
        }
    }
}

fn get_mime_type(extension: &Option<String>) -> Option<String> {
    extension.as_ref().map(|ext| {
        match ext.as_str() {
            "txt" | "text" => "text/plain",
            "html" | "htm" => "text/html",
            "css" => "text/css",
            "js" | "mjs" => "text/javascript",
            "json" => "application/json",
            "xml" => "application/xml",
            "pdf" => "application/pdf",
            "zip" => "application/zip",
            "tar" => "application/x-tar",
            "gz" | "gzip" => "application/gzip",
            "rar" => "application/vnd.rar",
            "7z" => "application/x-7z-compressed",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "ico" => "image/x-icon",
            "mp3" => "audio/mpeg",
            "wav" => "audio/wav",
            "ogg" => "audio/ogg",
            "flac" => "audio/flac",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            "avi" => "video/x-msvideo",
            "mkv" => "video/x-matroska",
            "mov" => "video/quicktime",
            "doc" => "application/msword",
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "xls" => "application/vnd.ms-excel",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "ppt" => "application/vnd.ms-powerpoint",
            "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "rs" => "text/x-rust",
            "ts" | "tsx" => "text/typescript",
            "vue" => "text/x-vue",
            "py" => "text/x-python",
            "rb" => "text/x-ruby",
            "go" => "text/x-go",
            "java" => "text/x-java",
            "c" | "h" => "text/x-c",
            "cpp" | "hpp" | "cc" => "text/x-c++",
            "md" | "markdown" => "text/markdown",
            "yaml" | "yml" => "text/yaml",
            "toml" => "text/x-toml",
            "exe" => "application/x-msdownload",
            "dll" => "application/x-msdownload",
            "so" => "application/x-sharedlib",
            _ => "application/octet-stream",
        }
        .to_string()
    })
}

#[cfg(all(test, windows))]
pub(super) fn windows_system_drive_root() -> String {
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let trimmed_system_drive = system_drive.trim_end_matches('\\').trim_end_matches('/');
    normalize_path(&format!("{trimmed_system_drive}\\")).to_lowercase()
}

#[cfg(windows)]
fn is_windows_drive_root_path(path: &str) -> bool {
    let normalized = normalize_path(path);
    let bytes = normalized.as_bytes();

    bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/'
}

#[cfg(windows)]
pub(super) fn is_blacklisted_windows_system_path(path: &Path) -> bool {
    let parent_path = path
        .parent()
        .and_then(|parent| parent.to_str())
        .map(normalize_path);

    let Some(parent_path) = parent_path else {
        return false;
    };

    if !is_windows_drive_root_path(&parent_path) {
        return false;
    }

    let entry_name = match path.file_name().and_then(|name| name.to_str()) {
        Some(name) => name.to_lowercase(),
        None => return false,
    };

    matches!(
        entry_name.as_str(),
        "$recycle.bin"
            | "config.msi"
            | "system volume information"
            | "onedrivetemp"
            | "recovery"
            | "hiberfil.sys"
            | "pagefile.sys"
            | "swapfile.sys"
            | "dumpstack.log.tmp"
            | "documents and settings"
    )
}

fn should_skip_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        is_blacklisted_windows_system_path(path)
    }

    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

fn entry_name(path: &Path, normalized_path: &str) -> Option<String> {
    if let Some(name) = path.file_name().and_then(|value| value.to_str()) {
        return Some(name.to_string());
    }

    let trimmed_path = normalized_path.trim_end_matches('/');

    if trimmed_path.is_empty() {
        return Some("/".to_string());
    }

    trimmed_path
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .map(|segment| segment.to_string())
        .or_else(|| Some(normalized_path.to_string()))
}

fn resolve_target_path(source_path: &Path, target_path: PathBuf) -> PathBuf {
    if target_path.is_absolute() {
        return target_path;
    }

    source_path
        .parent()
        .map(|parent| parent.join(&target_path))
        .unwrap_or(target_path)
}

fn link_status_for_target(target_path: &Path) -> DirEntryLinkStatus {
    match target_path.try_exists() {
        Ok(true) => DirEntryLinkStatus::Valid,
        Ok(false) => DirEntryLinkStatus::Broken,
        Err(_) => DirEntryLinkStatus::Unknown,
    }
}

fn read_symlink_metadata(source_path: &Path) -> (Option<String>, DirEntryLinkStatus) {
    match fs::read_link(source_path) {
        Ok(target_path) => {
            let resolved_target_path = resolve_target_path(source_path, target_path);
            let link_status = link_status_for_target(&resolved_target_path);
            (
                Some(normalize_path(&resolved_target_path.to_string_lossy())),
                link_status,
            )
        }
        Err(_) => (None, DirEntryLinkStatus::Unknown),
    }
}

fn symlink_metadata_for_options(
    source_path: &Path,
    options: ReadEntryOptions,
) -> (Option<String>, Option<DirEntryLinkStatus>) {
    if !options.include_shortcut_targets {
        return (None, None);
    }

    let (target, status) = read_symlink_metadata(source_path);
    (target, Some(status))
}

#[cfg(windows)]
fn is_windows_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(windows)]
fn windows_reparse_tag(path: &Path, metadata: &fs::Metadata) -> Option<u32> {
    if !is_windows_reparse_point(metadata) {
        return None;
    }

    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileAttributeTagInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_TAG_INFO,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };

    // Only attribute access: system junctions such as "Application Data" deny reading their content
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let mut tag_info = FILE_ATTRIBUTE_TAG_INFO::default();

    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            &mut tag_info as *mut _ as *mut _,
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
        .ok()?;
    }

    Some(tag_info.ReparseTag)
}

#[cfg(windows)]
fn is_windows_junction_reparse_tag(reparse_tag: Option<u32>) -> bool {
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA0000003;

    reparse_tag == Some(IO_REPARSE_TAG_MOUNT_POINT)
}

#[cfg(not(windows))]
fn windows_reparse_tag(path: &Path, metadata: &fs::Metadata) -> Option<u32> {
    let _ = path;
    let _ = metadata;
    None
}

#[cfg(not(windows))]
fn is_windows_junction_reparse_tag(reparse_tag: Option<u32>) -> bool {
    let _ = reparse_tag;
    false
}

#[cfg(unix)]
fn hard_link_count(path: &Path, metadata: &fs::Metadata) -> Option<u64> {
    let _ = path;

    use std::os::unix::fs::MetadataExt;

    Some(metadata.nlink())
}

#[cfg(windows)]
fn hard_link_count(path: &Path, metadata: &fs::Metadata) -> Option<u64> {
    let _ = metadata;

    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let file = fs::File::open(path).ok()?;
    let mut file_info = BY_HANDLE_FILE_INFORMATION::default();

    unsafe {
        GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut file_info).ok()?;
    }

    Some(u64::from(file_info.nNumberOfLinks))
}

#[cfg(unix)]
fn parse_desktop_link_target(path: &Path) -> Option<String> {
    if path_extension_lowercase(path).as_deref() != Some("desktop") {
        return None;
    }

    let contents = fs::read_to_string(path).ok()?;
    let mut entry_type: Option<&str> = None;
    let mut url: Option<&str> = None;

    for line in contents.lines() {
        let trimmed = line.trim();

        if let Some(value) = trimmed.strip_prefix("Type=") {
            entry_type = Some(value.trim());
        } else if let Some(value) = trimmed.strip_prefix("URL=") {
            url = Some(value.trim());
        }
    }

    if entry_type != Some("Link") {
        return None;
    }

    let url = url?;

    if let Some(path_value) = url.strip_prefix("file://") {
        return urlencoding::decode(path_value)
            .ok()
            .map(|decoded| normalize_path(decoded.as_ref()));
    }

    Some(url.to_string())
}

fn shortcut_metadata(
    path: &Path,
    is_file: bool,
    include_target: bool,
) -> Option<(Option<String>, Option<DirEntryLinkStatus>)> {
    if !is_file {
        return None;
    }

    #[cfg(windows)]
    {
        if path_extension_lowercase(path).as_deref() != Some("lnk") {
            return None;
        }

        if !include_target {
            return Some((None, None));
        }

        let resolved_path = resolve_windows_shortcut_target(path, false)?;
        let link_status = link_status_for_target(Path::new(&resolved_path));

        return Some((Some(normalize_path(&resolved_path)), Some(link_status)));
    }

    #[cfg(unix)]
    {
        let target = parse_desktop_link_target(path)?;
        if !include_target {
            return Some((None, None));
        }

        let status = if let Some(file_path) = target.strip_prefix("file://") {
            link_status_for_target(Path::new(file_path))
        } else if target.contains("://") {
            DirEntryLinkStatus::Unsupported
        } else {
            link_status_for_target(Path::new(&target))
        };

        Some((Some(target), Some(status)))
    }
}

fn read_link_metadata_fields(
    path: &Path,
    symlink_metadata: &fs::Metadata,
    metadata: Option<&fs::Metadata>,
    options: ReadEntryOptions,
    reparse_tag: Option<u32>,
) -> (
    Option<DirEntryLinkType>,
    Option<String>,
    Option<DirEntryLinkStatus>,
    Option<u64>,
) {
    let is_symlink = symlink_metadata.is_symlink();
    let is_file = metadata.map(|metadata| metadata.is_file()).unwrap_or(false);

    let (mut link_type, link_target, link_status) = if is_windows_junction_reparse_tag(reparse_tag)
    {
        let (target, status) = symlink_metadata_for_options(path, options);
        (Some(DirEntryLinkType::Junction), target, status)
    } else if is_symlink {
        let (target, status) = symlink_metadata_for_options(path, options);
        (Some(DirEntryLinkType::Symlink), target, status)
    } else if let Some((target, status)) =
        shortcut_metadata(path, is_file, options.include_shortcut_targets)
    {
        (Some(DirEntryLinkType::Shortcut), target, status)
    } else {
        (None, None, None)
    };
    let hard_link_count = if options.include_hard_link_counts
        && is_file
        && !is_symlink
        && link_type != Some(DirEntryLinkType::Shortcut)
    {
        metadata.and_then(|metadata| hard_link_count(path, metadata))
    } else {
        None
    };

    if link_type.is_none() && hard_link_count.unwrap_or(0) > 1 {
        link_type = Some(DirEntryLinkType::Hardlink);
    }
    let link_status = if link_type == Some(DirEntryLinkType::Hardlink) {
        Some(DirEntryLinkStatus::Valid)
    } else {
        link_status
    };

    (link_type, link_target, link_status, hard_link_count)
}

fn needs_followed_metadata(symlink_metadata: &fs::Metadata) -> bool {
    if symlink_metadata.is_symlink() {
        return true;
    }

    #[cfg(windows)]
    {
        return is_windows_reparse_point(symlink_metadata);
    }

    #[cfg(not(windows))]
    {
        false
    }
}

fn read_entry(path: &Path, options: ReadEntryOptions) -> Option<DirEntry> {
    if should_skip_path(path) {
        return None;
    }

    entry_from_metadata(path, fs::symlink_metadata(path).ok()?, options)
}

/// The entry for `path`, whose own metadata (links not followed) is already known.
fn entry_from_metadata(
    path: &Path,
    symlink_metadata: fs::Metadata,
    options: ReadEntryOptions,
) -> Option<DirEntry> {
    let is_symlink = symlink_metadata.is_symlink();
    let reparse_tag = windows_reparse_tag(path, &symlink_metadata);
    let is_windows_junction = is_windows_junction_reparse_tag(reparse_tag);
    let should_follow_metadata = needs_followed_metadata(&symlink_metadata);
    let followed_metadata = if should_follow_metadata {
        fs::metadata(path).ok()
    } else {
        None
    };

    if followed_metadata.is_none() && should_follow_metadata && !is_symlink && !is_windows_junction
    {
        return None;
    }

    let metadata_for_type = followed_metadata.as_ref().unwrap_or(&symlink_metadata);
    let path_string = normalize_path(path.to_str()?);
    let name = entry_name(path, &path_string)?;
    let extension = path_extension_lowercase(path);
    let is_dir = metadata_for_type.is_dir();
    let is_file = metadata_for_type.is_file();
    let (modified_time, accessed_time, created_time) = metadata_times_unix_ms(metadata_for_type);

    let size = if is_file { metadata_for_type.len() } else { 0 };

    let item_count = if is_dir && options.include_item_counts {
        count_listable_dir_entries(path, options)
    } else {
        None
    };

    let mime = if is_file {
        get_mime_type(&extension)
    } else {
        None
    };
    let (link_type, link_target, link_status, hard_link_count) = read_link_metadata_fields(
        path,
        &symlink_metadata,
        Some(metadata_for_type),
        options,
        reparse_tag,
    );

    Some(DirEntry {
        name,
        ext: extension,
        path: path_string,
        size,
        item_count,
        modified_time,
        accessed_time,
        created_time,
        mime,
        is_file,
        is_dir,
        is_symlink,
        is_hidden: is_hidden_from_metadata(path, metadata_for_type),
        link_type,
        link_target,
        link_status,
        hard_link_count,
    })
}

/// The entry at `path` with what a listing shows, without link details; item counts of folders
/// only when asked, since they read the folder.
pub fn read_basic_entry(path: &Path, item_counts: bool) -> Option<DirEntry> {
    read_entry(
        path,
        ReadEntryOptions {
            include_item_counts: item_counts,
            ..ReadEntryOptions::default()
        },
    )
}

/// An entry that is not on disk, such as one inside an archive. `path` uses `/`.
pub fn listed_entry(
    path: String,
    is_dir: bool,
    size: u64,
    modified_time: u64,
    item_count: Option<u32>,
) -> DirEntry {
    let name = path.rsplit('/').next().unwrap_or_default().to_string();
    let ext = path_extension_lowercase(Path::new(&name));
    DirEntry {
        mime: if is_dir { None } else { get_mime_type(&ext) },
        is_hidden: name.starts_with('.'),
        name,
        ext,
        path,
        size,
        item_count,
        modified_time,
        accessed_time: 0,
        created_time: 0,
        is_file: !is_dir,
        is_dir,
        is_symlink: false,
        link_type: None,
        link_target: None,
        link_status: None,
        hard_link_count: None,
    }
}

fn is_entry_hidden(entry: &DirEntry) -> bool {
    entry.is_hidden || entry.name.starts_with('.')
}

/// Counts by name alone, without reading the metadata of every file. Folders are still looked at,
/// because one with a dead mount on it is not listed, and so is the first file, because a folder
/// without search permission lists nothing. `None` when this cannot tell what a listing shows.
#[cfg(target_os = "linux")]
fn count_entries_by_name(path: &Path, include_hidden: bool) -> Option<u32> {
    use nix::{dir, fcntl::OFlag, sys::stat::Mode, sys::statfs};

    // A healthy file system of these can also look at every file it lists. Network and FUSE file
    // systems do not promise that.
    let is_common_disk = [
        statfs::EXT4_SUPER_MAGIC,
        statfs::BTRFS_SUPER_MAGIC,
        statfs::XFS_SUPER_MAGIC,
        statfs::F2FS_SUPER_MAGIC,
        statfs::TMPFS_MAGIC,
    ]
    .contains(&statfs::statfs(path).ok()?.filesystem_type());
    if !is_common_disk {
        return None;
    }

    let flags = OFlag::O_RDONLY | OFlag::O_DIRECTORY | OFlag::O_CLOEXEC;
    let mut folder = dir::Dir::open(path, flags, Mode::empty()).ok()?;
    let mut count = 0;
    let mut first_file = true;
    for entry in folder.iter() {
        let entry = entry.ok()?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let is_file = entry.file_type() == Some(dir::Type::File);
        if !is_file || std::mem::take(&mut first_file) {
            use std::os::unix::ffi::OsStrExt;
            let name = std::ffi::OsStr::from_bytes(name.to_bytes());
            fs::symlink_metadata(path.join(name)).ok()?;
        }
        if name
            .to_str()
            .is_ok_and(|name| include_hidden || !name.starts_with('.'))
        {
            count += 1;
        }
    }
    Some(count)
}

/// How many entries of a folder a listing would show. The metadata comes with the folder on
/// Windows, so only links and other reparse points are opened.
fn count_listable_dir_entries(path: &Path, options: ReadEntryOptions) -> Option<u32> {
    #[cfg(target_os = "linux")]
    if let Some(count) = count_entries_by_name(path, options.include_hidden) {
        return Some(count);
    }

    let directory_entries = fs::read_dir(path).ok()?;
    let child_options = ReadEntryOptions {
        include_hidden: options.include_hidden,
        ..Default::default()
    };
    let is_counted = |entry: &fs::DirEntry| {
        let path = entry.path();
        let Ok(metadata) = listed_metadata(entry) else {
            return false;
        };

        if needs_followed_metadata(&metadata) {
            return read_entry(&path, child_options)
                .is_some_and(|entry| options.include_hidden || !is_entry_hidden(&entry));
        }

        !should_skip_path(&path)
            && path.to_str().is_some()
            && (options.include_hidden
                || !(is_hidden_from_metadata(&path, &metadata)
                    || entry.file_name().as_encoded_bytes().starts_with(b".")))
    };

    Some(directory_entries.flatten().filter(is_counted).count() as u32)
}

fn read_dir_item_count(path: &Path, include_hidden: bool) -> Option<DirEntryItemCount> {
    if should_skip_path(path) {
        return None;
    }

    let metadata = fs::metadata(path).ok()?;

    if !metadata.is_dir() {
        return None;
    }

    let item_count = count_listable_dir_entries(
        path,
        ReadEntryOptions {
            include_hidden,
            ..Default::default()
        },
    )?;

    Some(DirEntryItemCount {
        path: normalize_path(path.to_str()?),
        item_count,
    })
}

fn read_link_metadata(path: &Path, options: ReadEntryOptions) -> Option<DirEntryLinkMetadata> {
    if should_skip_path(path) {
        return None;
    }

    let symlink_metadata = fs::symlink_metadata(path).ok()?;
    let reparse_tag = windows_reparse_tag(path, &symlink_metadata);
    let followed_metadata = if needs_followed_metadata(&symlink_metadata) {
        fs::metadata(path).ok()
    } else {
        None
    };
    let metadata_for_type = followed_metadata.as_ref().unwrap_or(&symlink_metadata);
    let path_string = normalize_path(path.to_str()?);
    let (link_type, link_target, link_status, hard_link_count) = read_link_metadata_fields(
        path,
        &symlink_metadata,
        Some(metadata_for_type),
        options,
        reparse_tag,
    );

    Some(DirEntryLinkMetadata {
        path: path_string,
        link_type,
        link_target,
        link_status,
        hard_link_count,
    })
}

#[cfg(windows)]
fn resolve_windows_shortcut_target(path: &Path, plain_file_link_only: bool) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        IShellLinkDataList, IShellLinkW, ShellLink, SLDF_HAS_ARGS, SLDF_HAS_DARWINID, SLGP_RAWPATH,
    };

    unsafe {
        let coinit_result = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let needs_uninitialize = coinit_result.is_ok();

        let resolved_path = (|| {
            let shell_link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist_file: IPersistFile = shell_link.cast().ok()?;
            let shortcut_path: Vec<u16> = path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            persist_file
                .Load(
                    PCWSTR(shortcut_path.as_ptr()),
                    windows::Win32::System::Com::STGM(0),
                )
                .ok()?;

            if plain_file_link_only {
                let flags = shell_link
                    .cast::<IShellLinkDataList>()
                    .ok()?
                    .GetFlags()
                    .ok()?;
                // Windows handles advertised installer shortcuts and launchers with arguments.
                if flags & (SLDF_HAS_DARWINID.0 | SLDF_HAS_ARGS.0) as u32 != 0 {
                    return None;
                }
            }

            let mut target_path_buffer = vec![0u16; 32_768];
            shell_link
                .GetPath(
                    &mut target_path_buffer,
                    std::ptr::null_mut(),
                    SLGP_RAWPATH.0 as u32,
                )
                .ok()?;

            let target_path_length = target_path_buffer
                .iter()
                .position(|character| *character == 0)?;

            if target_path_length == 0 {
                return None;
            }

            Some(String::from_utf16_lossy(
                &target_path_buffer[..target_path_length],
            ))
        })();

        if needs_uninitialize {
            CoUninitialize();
        }

        resolved_path
    }
}

#[cfg(windows)]
fn is_plain_local_file(path: &str) -> bool {
    use std::path::{Component, Prefix};

    let file = Path::new(path);
    let Some(Component::Prefix(prefix)) = file.components().next() else {
        return false;
    };
    if !file.is_absolute()
        || !matches!(prefix.kind(), Prefix::Disk(_))
        || super::path_volume::path_is_on_network_volume(path)
    {
        return false;
    }

    // A junction in a local path can lead to a network share. Check parents before children.
    for part in file.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let Ok(metadata) = fs::symlink_metadata(part) else {
            return false;
        };
        if is_windows_reparse_point(&metadata) || should_skip_path(part) {
            return false;
        }
        if part == file {
            return metadata.is_file();
        }
    }
    false
}

#[cfg(windows)]
pub fn resolve_windows_local_file_shortcut(path: String) -> Option<String> {
    let shortcut = Path::new(&path);
    if path_extension_lowercase(shortcut).as_deref() != Some("lnk") || !is_plain_local_file(&path) {
        return None;
    }
    let target = resolve_windows_shortcut_target(shortcut, true)?;
    if !is_plain_local_file(&target) {
        return None;
    }
    // Select the name shown in the folder even when the link stores an 8.3 alias.
    let full_path = dunce::canonicalize(target).ok()?;
    Some(normalize_path(full_path.to_str()?))
}

#[cfg(not(windows))]
pub fn resolve_windows_local_file_shortcut(_path: String) -> Option<String> {
    None
}

#[cfg(windows)]
pub fn resolve_windows_directory_shortcut(path: String) -> Result<Option<String>, String> {
    let shortcut_path = Path::new(&path);

    if !shortcut_path.exists() || !shortcut_path.is_file() {
        return Ok(None);
    }

    if path_extension_lowercase(shortcut_path).as_deref() != Some("lnk") {
        return Ok(None);
    }

    let Some(resolved_path) = resolve_windows_shortcut_target(shortcut_path, false) else {
        return Ok(None);
    };

    if !Path::new(&resolved_path).is_dir() {
        return Ok(None);
    }

    Ok(Some(normalize_path(&resolved_path)))
}

#[cfg(not(windows))]
pub fn resolve_windows_directory_shortcut(path: String) -> Result<Option<String>, String> {
    let _ = path;
    Ok(None)
}

const MAX_GALLERY_ITEMS_PER_SOURCE: usize = 50_000;

#[derive(Serialize)]
pub struct GalleryListing {
    #[serde(serialize_with = "serialize_entries")]
    entries: Vec<DirEntry>,
    truncated: bool,
}

impl GalleryListing {
    fn take(entries: &Mutex<Vec<DirEntry>>, truncated: bool) -> Self {
        let mut entries = std::mem::take(&mut *entries.lock().unwrap());
        entries.sort_unstable_by(|a, b| {
            b.modified_time
                .cmp(&a.modified_time)
                .then_with(|| a.path.cmp(&b.path))
        });
        Self { entries, truncated }
    }

    pub(super) fn take_partial(entries: &Mutex<Vec<DirEntry>>) -> Option<Self> {
        let listing = Self::take(entries, true);
        (!listing.entries.is_empty()).then_some(listing)
    }
}

fn gallery_hidden_or_system(path: &Path, metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM;
        if metadata.file_attributes() & FILE_ATTRIBUTE_SYSTEM.0 != 0 {
            return true;
        }
    }

    is_hidden_from_metadata(path, metadata)
}

fn gallery_walk_entry(entry: &walkdir::DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    if name.starts_with('.')
        || name.eq_ignore_ascii_case("$RECYCLE.BIN")
        || name.eq_ignore_ascii_case("@eaDir")
    {
        return false;
    }

    #[cfg(windows)]
    if entry.file_type().is_dir() {
        return entry.metadata().is_ok_and(|metadata| {
            !gallery_hidden_or_system(entry.path(), &metadata)
                && !is_windows_junction_reparse_tag(windows_reparse_tag(entry.path(), &metadata))
        });
    }

    true
}

pub fn read_gallery_folder(
    path: String,
    extensions: Vec<String>,
    token: &CancellationToken,
    deadline: Instant,
    entries: &Mutex<Vec<DirEntry>>,
) -> Result<GalleryListing, String> {
    let path = Path::new(&path);
    if !path.is_absolute() {
        return Err("Gallery folder must be an absolute path".into());
    }

    let mut truncated = false;
    let finished = || token.is_cancelled() || Instant::now() >= deadline;
    if !finished() {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err("Gallery folder is not a directory".into()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(GalleryListing::take(entries, false));
            }
            Err(error) => return Err(error.to_string()),
        }
    }

    let extensions: HashSet<_> = extensions.into_iter().collect();
    let mut walker = walkdir::WalkDir::new(path)
        .follow_root_links(true)
        .min_depth(1)
        .into_iter()
        // Yield control even if the remaining entries would all be filtered out.
        .filter_entry(|entry| finished() || gallery_walk_entry(entry));

    while !finished() {
        let Some(result) = walker.next() else {
            break;
        };
        if finished() {
            break;
        }
        let entry = match result {
            Ok(entry) => entry,
            Err(error) if error.depth() == 0 => return Err(error.to_string()),
            Err(_) => continue,
        };

        if !entry.file_type().is_file() {
            continue;
        }

        let ext = path_extension_lowercase(entry.path());
        if !ext.as_ref().is_some_and(|ext| extensions.contains(ext)) {
            continue;
        }

        let (Some(path), Some(name), Ok(metadata)) = (
            entry.path().to_str(),
            entry.file_name().to_str(),
            entry.metadata(),
        ) else {
            continue;
        };
        if gallery_hidden_or_system(entry.path(), &metadata) {
            continue;
        }
        let mut entries = entries.lock().unwrap();
        if finished() {
            break;
        }
        if entries.len() == MAX_GALLERY_ITEMS_PER_SOURCE {
            truncated = true;
            break;
        }

        let (modified_time, accessed_time, created_time) = metadata_times_unix_ms(&metadata);
        entries.push(DirEntry {
            name: name.into(),
            path: normalize_path(path),
            mime: get_mime_type(&ext),
            ext,
            size: metadata.len(),
            item_count: None,
            modified_time,
            accessed_time,
            created_time,
            is_file: true,
            is_dir: false,
            is_hidden: false,
            is_symlink: false,
            link_type: None,
            link_target: None,
            link_status: None,
            hard_link_count: None,
        });
    }

    if token.is_cancelled() {
        return Err("Gallery scan cancelled".into());
    }

    Ok(GalleryListing::take(
        entries,
        truncated || Instant::now() >= deadline,
    ))
}

pub fn get_dir_entry(path: String) -> Result<DirEntry, String> {
    let entry_path = Path::new(&path);

    match entry_path.try_exists() {
        Ok(true) => {}
        Ok(false) => {
            if let Some(entry) = crate::archive::browse::read_entry(&path)? {
                return Ok(entry);
            }
            let is_link_without_target = fs::symlink_metadata(entry_path)
                .map(|metadata| {
                    metadata.is_symlink()
                        || is_windows_junction_reparse_tag(windows_reparse_tag(
                            entry_path, &metadata,
                        ))
                })
                .unwrap_or(false);

            if !is_link_without_target {
                return Err(crate::smb_share::missing_path(&path));
            }
        }
        Err(io_error) => {
            if let Some(entry) = crate::archive::browse::read_entry(&path)? {
                return Ok(entry);
            }
            return Err(format!("Failed to access path: {}: {}", path, io_error));
        }
    }

    read_entry(entry_path, ReadEntryOptions::full())
        .ok_or_else(|| format!("Failed to read path: {}", path))
}

pub fn get_link_metadata_batch(
    paths: Vec<String>,
    options: Option<ReadDirOptions>,
) -> Vec<DirEntryLinkMetadata> {
    let read_entry_options = ReadEntryOptions::from(options);
    let mut seen_paths = HashSet::new();
    let mut metadata_items = Vec::new();

    for path in paths {
        let normalized_path = normalize_path(&path);

        if !seen_paths.insert(normalized_path) {
            continue;
        }

        if let Some(metadata) = read_link_metadata(Path::new(&path), read_entry_options) {
            metadata_items.push(metadata);
        }
    }

    metadata_items
}

pub fn get_dir_item_counts_batch(
    paths: Vec<String>,
    options: Option<DirItemCountOptions>,
) -> Vec<DirEntryItemCount> {
    let include_hidden = options.unwrap_or_default().include_hidden;
    let mut seen_paths = HashSet::new();
    let mut item_counts = Vec::new();

    for path in paths {
        let normalized_path = normalize_path(&path);

        if !seen_paths.insert(normalized_path) {
            continue;
        }

        if let Some(item_count) = read_dir_item_count(Path::new(&path), include_hidden) {
            item_counts.push(item_count);
        }
    }

    item_counts
}

pub async fn get_dir_entry_with_timeout(path: String, timeout_ms: u64) -> Result<DirEntry, String> {
    match with_blocking_timeout(timeout_ms, move || get_dir_entry(path)).await {
        Ok(result) => result,
        Err(BlockingTimeoutError::JoinError(join_error)) => {
            Err(format!("Failed to read path: {}", join_error))
        }
        Err(BlockingTimeoutError::TimedOut(timeout_ms)) => {
            Err(format!("Reading path timed out after {} ms", timeout_ms))
        }
    }
}

fn may_be_directory(entry: &fs::DirEntry) -> bool {
    entry
        .file_type()
        .map(|file_type| !file_type.is_file())
        .unwrap_or(true)
}

/// The entries of a folder. On an SMB share of the desktop with their metadata: asked for during
/// the listing it comes along with the names, afterwards it takes requests for every file.
fn list_entries(
    directory: &Path,
    directories_only: bool,
) -> std::io::Result<Vec<(fs::DirEntry, Option<Box<fs::Metadata>>)>> {
    let with_metadata = crate::smb_share::is_smb_share(directory);
    Ok(fs::read_dir(directory)?
        .flatten()
        .filter(|entry| !directories_only || may_be_directory(entry))
        .map(|entry| {
            let metadata = with_metadata.then(|| entry.metadata().ok()).flatten();
            (entry, metadata.map(Box::new))
        })
        .collect())
}

pub fn read_dir(path: String, options: Option<ReadDirOptions>) -> Result<DirContents, String> {
    let directory = Path::new(&path);
    let read_entry_options = ReadEntryOptions::from(options);
    let directories_only = options
        .and_then(|options| options.directories_only)
        .unwrap_or(false);

    let self_metadata = match fs::metadata(directory) {
        Ok(metadata) if metadata.is_dir() => metadata,
        result => {
            if let Some(mut contents) = crate::archive::browse::read_folder(&path)? {
                if directories_only {
                    contents.entries.retain(|entry| entry.is_dir);
                    contents.total_count = contents.entries.len();
                }
                return Ok(contents);
            }
            return Err(match result {
                Ok(_) => format!("Path is not a directory: {}", path),
                Err(io_error) if io_error.kind() == std::io::ErrorKind::NotFound => {
                    crate::smb_share::missing_path(&path)
                }
                Err(io_error) => format!("Failed to access path: {}: {}", path, io_error),
            });
        }
    };

    let (self_modified, self_accessed, self_created) = metadata_times_unix_ms(&self_metadata);

    let listed = list_entries(directory, directories_only).map_err(|error| error.to_string())?;
    let from_directory = cfg!(windows)
        && listed.len() >= MIN_ENTRIES_FROM_DIRECTORY
        && options
            .and_then(|options| options.from_directory)
            .unwrap_or(false);
    let read_listed = |(listed, metadata): (fs::DirEntry, Option<Box<fs::Metadata>>)| {
        let entry = if let Some(metadata) = metadata {
            entry_from_metadata(&listed.path(), *metadata, read_entry_options)
        } else if from_directory {
            read_entry_from_directory(&listed, read_entry_options)
        } else {
            read_entry(&listed.path(), read_entry_options)
        };
        entry.filter(|entry| !directories_only || entry.is_dir)
    };

    const PARALLEL_READ_THRESHOLD: usize = 64;
    let mut entries: Vec<DirEntry> = if listed.len() >= PARALLEL_READ_THRESHOLD {
        listed.into_par_iter().filter_map(read_listed).collect()
    } else {
        listed.into_iter().filter_map(read_listed).collect()
    };

    // A small folder does not wait for the shared pool, which a slow network drive can keep busy.
    let sort_key = |entry: &DirEntry| (!entry.is_dir, entry.name.to_lowercase());
    if entries.len() >= PARALLEL_READ_THRESHOLD {
        entries.par_sort_by_cached_key(sort_key);
    } else {
        entries.sort_by_cached_key(sort_key);
    }

    // Without pipes, sockets and devices.
    let total_count = entries
        .iter()
        .filter(|entry| entry.is_dir || entry.is_file)
        .count();

    Ok(DirContents {
        path: normalize_path(&path),
        entries,
        total_count,
        opened_directory_times: OpenedDirectoryTimes {
            modified_time: self_modified,
            accessed_time: self_accessed,
            created_time: self_created,
        },
        from_directory,
        archive: None,
    })
}

/// Below this, opening every entry takes only a few milliseconds.
const MIN_ENTRIES_FROM_DIRECTORY: usize = 1000;

/// The entry with the metadata that Windows returned with the folder, without opening the file.
/// Links and other reparse points are read as usual.
fn read_entry_from_directory(listed: &fs::DirEntry, options: ReadEntryOptions) -> Option<DirEntry> {
    let path = listed.path();
    match listed_metadata(listed) {
        Ok(metadata) if !needs_followed_metadata(&metadata) => {
            if should_skip_path(&path) {
                return None;
            }
            entry_from_metadata(&path, metadata, options)
        }
        _ => read_entry(&path, options),
    }
}

/// The entries of a folder read with `from_directory` whose real metadata differs. NTFS updates
/// the copy in the folder when a file is closed, and only for the name it was opened by, so the
/// size and times of a file that is being written or that has hard links can lag behind. A file
/// changed since `read_at_ms`, when the folder was read, is returned in any case.
pub fn get_outdated_dir_entries(
    path: String,
    options: Option<ReadDirOptions>,
    read_at_ms: Option<u64>,
) -> Result<Vec<DirEntry>, String> {
    let read_entry_options = ReadEntryOptions::from(options);
    let listed: Vec<fs::DirEntry> = fs::read_dir(&path)
        .map_err(|error| error.to_string())?
        .flatten()
        .collect();
    // FAT keeps times in steps of two seconds.
    const CLOCK_STEP_MS: u64 = 2000;
    let read_outdated = |listed: &fs::DirEntry| {
        let in_directory = listed_metadata(listed).ok()?;
        if needs_followed_metadata(&in_directory) {
            return None;
        }
        let path = listed.path();
        let current = fs::symlink_metadata(&path).ok()?;
        let changed_since = read_at_ms
            .is_some_and(|read_at| metadata_times_unix_ms(&current).0 + CLOCK_STEP_MS >= read_at);
        if (has_same_details(&in_directory, &current) && !changed_since) || should_skip_path(&path)
        {
            return None;
        }
        entry_from_metadata(&path, current, read_entry_options)
    };

    // Not on the shared pool: the next folder would wait there until this check is done.
    const CHECK_THREADS: usize = 4;
    let threads = disk_threads(CHECK_THREADS)?;
    Ok(threads.install(|| listed.par_iter().filter_map(read_outdated).collect()))
}

fn has_same_details(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    // The length of a folder differs between the two sources and is never shown.
    (left.is_dir() || left.len() == right.len())
        && metadata_times_unix_ms(left) == metadata_times_unix_ms(right)
        && left.file_type() == right.file_type()
        && is_hidden_from_metadata(Path::new(""), left)
            == is_hidden_from_metadata(Path::new(""), right)
}

/// Fails when `path` is no folder that `read_dir` can open; a folder inside an archive counts.
pub fn check_readable_dir(path: &str) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::read_dir(path)
            .map(|_| ())
            .map_err(|error| error.to_string()),
        _ => crate::archive::browse::read_folder(path)?
            .map(|_| ())
            .ok_or_else(|| format!("Path is not a directory: {path}")),
    }
}

pub async fn read_dir_with_timeout(
    path: String,
    timeout_ms: u64,
    options: Option<ReadDirOptions>,
) -> Result<DirContents, String> {
    match with_blocking_timeout(timeout_ms, move || read_dir(path, options)).await {
        Ok(result) => result,
        Err(BlockingTimeoutError::JoinError(join_error)) => {
            Err(format!("Failed to read directory: {}", join_error))
        }
        Err(BlockingTimeoutError::TimedOut(timeout_ms)) => Err(format!(
            "Reading directory timed out after {} ms",
            timeout_ms
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_options(from_directory: bool) -> Option<ReadDirOptions> {
        Some(ReadDirOptions {
            from_directory: Some(from_directory),
            ..Default::default()
        })
    }

    #[cfg(windows)]
    fn hide(path: &Path) {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN};
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe { SetFileAttributesW(windows::core::PCWSTR(path.as_ptr()), FILE_ATTRIBUTE_HIDDEN) }
            .unwrap();
    }

    #[test]
    fn a_listing_from_the_directory_has_the_same_entries() {
        let temp_dir = tempfile::tempdir().unwrap();
        let root = temp_dir.path();
        for index in 0..MIN_ENTRIES_FROM_DIRECTORY {
            fs::write(
                root.join(format!("Datei {index}.TXT")),
                "x".repeat(index % 50),
            )
            .unwrap();
        }
        fs::create_dir(root.join("Übersicht.dir")).unwrap();
        fs::write(root.join(".dotfile"), "").unwrap();
        #[cfg(windows)]
        hide(&root.join("Datei 7.TXT"));
        let path = root.to_str().unwrap().to_string();

        let exact = read_dir(path.clone(), read_options(false)).unwrap();
        let from_directory = read_dir(path.clone(), read_options(true)).unwrap();

        assert!(!exact.from_directory);
        assert_eq!(from_directory.from_directory, cfg!(windows));
        assert_eq!(exact.entries.len(), MIN_ENTRIES_FROM_DIRECTORY + 2);
        assert_eq!(
            serde_json::to_value(&exact.entries).unwrap(),
            serde_json::to_value(&from_directory.entries).unwrap()
        );
        assert!(get_outdated_dir_entries(path, None, None)
            .unwrap()
            .is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_listing_of_an_smb_share_has_the_same_entries() {
        use std::os::unix::fs::symlink;
        let temp_dir = tempfile::tempdir().unwrap();
        let folder = temp_dir.path().join("sftp:host=test");
        fs::create_dir_all(folder.join("sub/inner")).unwrap();
        fs::create_dir(folder.join(".hidden-sub")).unwrap();
        fs::write(folder.join(".hidden"), "1").unwrap();
        fs::write(
            folder.join("link.desktop"),
            "[Desktop Entry]\nType=Link\nURL=file:///tmp\n",
        )
        .unwrap();
        fs::hard_link(folder.join(".hidden"), folder.join("hard link")).unwrap();
        symlink("Datei 1.TXT", folder.join("link")).unwrap();
        symlink("sub", folder.join("folder link")).unwrap();
        symlink("missing", folder.join("broken")).unwrap();
        // The same folder under a name that counts as a share.
        let share = temp_dir.path().join(crate::smb_share::TEST_SHARE);
        symlink(&folder, &share).unwrap();

        let list = |folder: &Path, directories_only| {
            let options = ReadDirOptions {
                include_item_counts: Some(true),
                include_shortcut_targets: true,
                include_hard_link_counts: true,
                directories_only: Some(directories_only),
                ..Default::default()
            };
            let path = folder.to_str().unwrap().to_string();
            let mut entries = read_dir(path.clone(), Some(options)).unwrap().entries;
            for entry in &mut entries {
                // Reading a link file changes it.
                entry.accessed_time = 0;
            }
            let json = serde_json::to_string(&entries).unwrap();
            (entries.len(), json.replace(&path, ""))
        };
        // Below and above the number of entries that are read in several threads.
        for files in [2, 100] {
            for index in 0..files {
                fs::write(folder.join(format!("Datei {index}.TXT")), "x".repeat(index)).unwrap();
            }
            for directories_only in [false, true] {
                let expected = list(&folder, directories_only);
                assert_eq!(list(&share, directories_only), expected);
                let count = if directories_only { 3 } else { files + 8 };
                assert_eq!(expected.0, count);

                let with_metadata = |folder: &Path| {
                    let listed = list_entries(folder, directories_only).unwrap();
                    listed
                        .iter()
                        .filter(|(_, metadata)| metadata.is_some())
                        .count()
                };
                assert_eq!(with_metadata(&folder), 0);
                assert!(with_metadata(&share) >= count);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_is_being_written_is_reported_as_outdated() {
        use std::io::Write;
        let temp_dir = tempfile::tempdir().unwrap();
        let root = temp_dir.path();
        fs::write(root.join("done.txt"), "done").unwrap();
        fs::write(root.join("linked.txt"), "").unwrap();
        let elsewhere = tempfile::tempdir_in(root).unwrap();
        fs::hard_link(root.join("linked.txt"), elsewhere.path().join("other.txt")).unwrap();
        fs::write(elsewhere.path().join("other.txt"), "through the other name").unwrap();
        let mut growing = fs::File::create(root.join("growing.txt")).unwrap();
        growing.write_all(b"not closed yet").unwrap();

        let mut outdated =
            get_outdated_dir_entries(root.to_str().unwrap().to_string(), None, None).unwrap();
        outdated.retain(|entry| entry.is_file);
        outdated.sort_by(|left, right| left.name.cmp(&right.name));

        let sizes: Vec<_> = outdated
            .iter()
            .map(|entry| (entry.name.as_str(), entry.size))
            .collect();
        assert_eq!(sizes, [("growing.txt", 14), ("linked.txt", 22)]);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_finished_after_the_folder_was_read_counts_as_outdated() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().to_str().unwrap().to_string();
        let old = fs::File::create(temp_dir.path().join("old.txt")).unwrap();
        old.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60))
            .unwrap();
        drop(old);
        let read_at = crate::utils::system_time_unix_ms(Ok(std::time::SystemTime::now()));
        fs::write(temp_dir.path().join("finished.txt"), "all of it").unwrap();

        let outdated = get_outdated_dir_entries(path, None, Some(read_at)).unwrap();

        let names: Vec<_> = outdated.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["finished.txt"]);
    }

    #[test]
    fn a_small_folder_opens_while_the_shared_threads_are_busy() {
        use std::sync::mpsc;
        let temp_dir = tempfile::tempdir().unwrap();
        for name in ["b.txt", "a.txt", "c.txt"] {
            fs::write(temp_dir.path().join(name), "").unwrap();
        }
        let path = temp_dir.path().to_str().unwrap().to_string();
        let (sender, listing) = mpsc::channel();
        let mut releases = Vec::new();
        for _ in 0..rayon::current_num_threads() {
            let (release, blocked) = mpsc::channel::<()>();
            rayon::spawn(move || {
                let _ = blocked.recv();
            });
            releases.push(release);
        }

        std::thread::spawn(move || sender.send(read_dir(path, None).unwrap().entries.len()));

        let opened = listing.recv_timeout(std::time::Duration::from_secs(5));
        drop(releases);
        assert_eq!(opened, Ok(3));
    }

    #[test]
    fn item_counts_leave_out_hidden_items_only_when_asked() {
        let temp_dir = tempfile::tempdir().unwrap();
        let root = temp_dir.path();
        fs::create_dir(root.join("folder")).unwrap();
        fs::write(root.join("file.txt"), "").unwrap();
        fs::write(root.join(".hidden"), "").unwrap();
        #[cfg(windows)]
        {
            fs::write(root.join("attribute.txt"), "").unwrap();
            hide(&root.join("attribute.txt"));
        }
        let count = |include_hidden| {
            let options = Some(DirItemCountOptions { include_hidden });
            get_dir_item_counts_batch(vec![root.to_str().unwrap().to_string()], options)[0]
                .item_count
        };

        assert_eq!(count(true), if cfg!(windows) { 4 } else { 3 });
        assert_eq!(count(false), 2);
    }

    #[test]
    fn only_folders_are_readable_as_a_folder() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file = temp_dir.path().join("file.txt");
        fs::write(&file, "").unwrap();

        let is_readable = |path: &Path| check_readable_dir(path.to_str().unwrap()).is_ok();

        assert!(is_readable(temp_dir.path()));
        assert!(!is_readable(&file));
        assert!(!is_readable(&temp_dir.path().join("missing")));
    }

    #[test]
    fn gallery_lists_matching_media_below_the_source() {
        let temp_dir = tempfile::tempdir().expect("create gallery source");
        let root = temp_dir.path();
        let nested = root.join("folder.jpg");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("photo.JPG"), b"photo").unwrap();
        fs::write(root.join("movie.webm"), b"movie").unwrap();
        fs::write(root.join("notes.txt"), b"notes").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root, nested.join("loop")).unwrap();

        for excluded in [".hidden", "$RECYCLE.BIN", "@eaDir", ".Trash-1000"] {
            let folder = root.join(excluded);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("hidden.jpg"), b"hidden").unwrap();
        }

        let mut entries = read_gallery_folder(
            root.to_str().unwrap().to_string(),
            vec!["jpg".into(), "webm".into()],
            &CancellationToken::new(),
            Instant::now() + std::time::Duration::from_secs(30),
            &Mutex::default(),
        )
        .unwrap()
        .entries;
        entries.sort_unstable_by(|left, right| left.name.cmp(&right.name));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "movie.webm");
        assert_eq!(entries[1].name, "photo.JPG");
    }

    #[cfg(unix)]
    #[test]
    fn gallery_follows_only_the_selected_root_link() {
        let source = tempfile::tempdir().unwrap();
        let pictures = source.path().join("Pictures");
        let outside = source.path().join("outside");
        let root_link = source.path().join("gallery");
        fs::create_dir(&pictures).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(pictures.join("visible.jpg"), b"photo").unwrap();
        fs::write(outside.join("hidden.jpg"), b"photo").unwrap();
        std::os::unix::fs::symlink(&pictures, &root_link).unwrap();
        std::os::unix::fs::symlink(&outside, pictures.join("outside")).unwrap();

        let listing = read_gallery_folder(
            root_link.to_str().unwrap().into(),
            vec!["jpg".into()],
            &CancellationToken::new(),
            Instant::now() + std::time::Duration::from_secs(30),
            &Mutex::default(),
        )
        .unwrap();

        assert_eq!(listing.entries.len(), 1);
        assert_eq!(
            listing.entries[0].path,
            root_link.join("visible.jpg").to_str().unwrap()
        );
    }

    #[test]
    fn gallery_deadline_returns_a_truncated_listing() {
        let source = tempfile::tempdir().unwrap();
        let listing = read_gallery_folder(
            source.path().to_str().unwrap().into(),
            vec!["jpg".into()],
            &CancellationToken::new(),
            Instant::now(),
            &Mutex::default(),
        )
        .unwrap();

        assert!(listing.truncated);
    }

    #[test]
    fn cancelled_gallery_scan_does_not_open_its_source() {
        let source = tempfile::tempdir().unwrap();
        let token = CancellationToken::new();
        token.cancel();

        let result = read_gallery_folder(
            source.path().to_str().unwrap().into(),
            vec!["jpg".into()],
            &token,
            Instant::now() + std::time::Duration::from_secs(30),
            &Mutex::default(),
        );
        assert!(result.is_err());
    }

    #[test]
    fn read_entry_marks_hard_linked_files() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let source_path = temp_dir.path().join("source.txt");
        let link_path = temp_dir.path().join("link.txt");

        fs::write(&source_path, b"contents").expect("write source file");
        fs::hard_link(&source_path, &link_path).expect("create hard link");

        let source_entry =
            read_entry(&source_path, ReadEntryOptions::full()).expect("read source entry");
        let link_entry = read_entry(&link_path, ReadEntryOptions::full()).expect("read link entry");

        assert_eq!(source_entry.link_type, Some(DirEntryLinkType::Hardlink));
        assert_eq!(source_entry.link_status, Some(DirEntryLinkStatus::Valid));
        assert!(source_entry.hard_link_count.unwrap_or(0) >= 2);
        assert_eq!(link_entry.link_type, Some(DirEntryLinkType::Hardlink));
        assert!(link_entry.hard_link_count.unwrap_or(0) >= 2);
    }

    #[test]
    fn link_metadata_batch_reports_hard_links_and_skips_missing_paths() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let source_path = temp_dir.path().join("source.txt");
        let link_path = temp_dir.path().join("link.txt");
        let missing_path = temp_dir.path().join("missing.txt");

        fs::write(&source_path, b"contents").expect("write source file");
        fs::hard_link(&source_path, &link_path).expect("create hard link");

        let results = get_link_metadata_batch(
            vec![
                source_path.to_string_lossy().to_string(),
                missing_path.to_string_lossy().to_string(),
            ],
            Some(ReadDirOptions {
                include_shortcut_targets: true,
                include_hard_link_counts: true,
                include_item_counts: None,
                include_hidden_item_counts: None,
                directories_only: None,
                from_directory: None,
            }),
        );

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].link_type, Some(DirEntryLinkType::Hardlink));
        assert_eq!(results[0].link_status, Some(DirEntryLinkStatus::Valid));
        assert!(results[0].hard_link_count.unwrap_or(0) >= 2);
    }

    #[test]
    fn read_dir_defaults_to_skipping_item_counts() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let child_dir_path = temp_dir.path().join("child");
        fs::create_dir(&child_dir_path).expect("create child dir");
        fs::write(child_dir_path.join("nested.txt"), b"contents").expect("write nested file");

        let contents =
            read_dir(temp_dir.path().to_string_lossy().to_string(), None).expect("read dir");
        let child_entry = contents
            .entries
            .iter()
            .find(|entry| entry.name == "child")
            .expect("child entry");

        assert_eq!(child_entry.item_count, None);
    }

    #[test]
    fn read_dir_can_list_only_directories() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        fs::create_dir(temp_dir.path().join("child")).expect("create child dir");
        fs::create_dir(temp_dir.path().join(".hidden-child")).expect("create hidden child dir");
        fs::write(temp_dir.path().join("file.txt"), b"contents").expect("write file");

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                temp_dir.path().join("child"),
                temp_dir.path().join("child-link"),
            )
            .expect("create directory symlink");
            std::os::unix::fs::symlink(
                temp_dir.path().join("file.txt"),
                temp_dir.path().join("file-link"),
            )
            .expect("create file symlink");
        }

        let contents = read_dir(
            temp_dir.path().to_string_lossy().to_string(),
            Some(ReadDirOptions {
                include_shortcut_targets: false,
                include_hard_link_counts: false,
                include_item_counts: Some(false),
                include_hidden_item_counts: None,
                directories_only: Some(true),
                from_directory: None,
            }),
        )
        .expect("read dir");
        let mut names: Vec<&str> = contents
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        names.sort_unstable();

        #[cfg(unix)]
        assert_eq!(names, vec![".hidden-child", "child", "child-link"]);
        #[cfg(not(unix))]
        assert_eq!(names, vec![".hidden-child", "child"]);
        assert_eq!(contents.total_count, names.len());
        assert!(contents
            .entries
            .iter()
            .all(|entry| entry.is_dir && !entry.is_file));
    }

    #[test]
    fn read_dir_item_counts_can_exclude_hidden_entries() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let child_dir_path = temp_dir.path().join("child");
        fs::create_dir(&child_dir_path).expect("create child dir");
        fs::write(child_dir_path.join("visible.txt"), b"contents").expect("write visible file");
        fs::write(child_dir_path.join(".hidden.txt"), b"contents").expect("write hidden file");

        let contents = read_dir(
            temp_dir.path().to_string_lossy().to_string(),
            Some(ReadDirOptions {
                include_shortcut_targets: false,
                include_hard_link_counts: false,
                include_item_counts: Some(true),
                include_hidden_item_counts: Some(false),
                directories_only: None,
                from_directory: None,
            }),
        )
        .expect("read dir");
        let child_entry = contents
            .entries
            .iter()
            .find(|entry| entry.name == "child")
            .expect("child entry");

        assert_eq!(child_entry.item_count, Some(1));
    }

    #[test]
    fn item_count_batch_counts_directories_and_skips_files() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let child_dir_path = temp_dir.path().join("child");
        let file_path = temp_dir.path().join("file.txt");
        fs::create_dir(&child_dir_path).expect("create child dir");
        fs::write(child_dir_path.join("one.txt"), b"contents").expect("write child file");
        fs::write(&file_path, b"contents").expect("write file");

        let results = get_dir_item_counts_batch(
            vec![
                child_dir_path.to_string_lossy().to_string(),
                file_path.to_string_lossy().to_string(),
                child_dir_path.to_string_lossy().to_string(),
            ],
            None,
        );

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].item_count, 1);
    }

    #[test]
    fn item_count_batch_can_exclude_hidden_entries() {
        let temp_dir = tempfile::tempdir().expect("create temp dir");
        let visible_dir_path = temp_dir.path().join("visible");
        let hidden_dir_path = temp_dir.path().join(".hidden");
        fs::create_dir(&visible_dir_path).expect("create visible dir");
        fs::create_dir(&hidden_dir_path).expect("create hidden dir");

        let with_hidden = get_dir_item_counts_batch(
            vec![temp_dir.path().to_string_lossy().to_string()],
            Some(DirItemCountOptions {
                include_hidden: true,
            }),
        );
        let without_hidden = get_dir_item_counts_batch(
            vec![temp_dir.path().to_string_lossy().to_string()],
            Some(DirItemCountOptions {
                include_hidden: false,
            }),
        );

        assert_eq!(with_hidden[0].item_count, 2);
        assert_eq!(without_hidden[0].item_count, 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn item_counts_are_the_entries_a_listing_shows() {
        use std::os::unix::{ffi::OsStrExt, fs::symlink, fs::PermissionsExt};

        let temp_dir = tempfile::tempdir().unwrap();
        let folder = temp_dir.path().join("folder");
        fs::create_dir_all(folder.join("sub")).unwrap();
        for name in ["a.txt", "b.desktop", ".hidden", "ü.md", "back\\slash"] {
            fs::write(folder.join(name), "[Desktop Entry]\nType=Link\nURL=x\n").unwrap();
        }
        fs::create_dir(folder.join(".hidden-sub")).unwrap();
        fs::write(folder.join(std::ffi::OsStr::from_bytes(b"\xff.txt")), "").unwrap();
        symlink("missing", folder.join("broken")).unwrap();
        symlink(&folder, folder.join("loop")).unwrap();
        drop(std::os::unix::net::UnixListener::bind(folder.join("socket")).unwrap());

        let path = folder.to_str().unwrap().to_string();
        let count = |include_hidden| {
            let options = DirItemCountOptions { include_hidden };
            get_dir_item_counts_batch(vec![path.clone()], Some(options))[0].item_count
        };
        let listed = read_dir(path.clone(), None).unwrap().entries;
        let visible = listed.iter().filter(|entry| !entry.is_hidden).count();
        assert_eq!(listed.len(), 10);
        assert_eq!(count(true) as usize, listed.len());
        assert_eq!(count(false) as usize, visible);

        // Without search permission the names can be read, but a listing shows nothing.
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o444)).unwrap();
        let listed = read_dir(path.clone(), None).unwrap().entries.len();
        let counted = count(true) as usize;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(counted, listed);
    }
}
