// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};

#[cfg(windows)]
const DRIVE_REMOTE: u32 = 4;

#[cfg(windows)]
pub fn normalize_path(path: &str) -> String {
    path.replace('\\', "/")
}

#[cfg(not(windows))]
pub fn normalize_path(path: &str) -> String {
    path.to_string()
}

#[cfg(target_os = "linux")]
pub(crate) fn local_path_from_uri(uri: &str) -> Option<String> {
    let (path, host) = gtk::glib::filename_from_uri(uri).ok()?;
    if host.is_some_and(|name| !name.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    path.into_os_string().into_string().ok()
}

pub fn path_is_descendant_of(child: &str, ancestor: &str) -> bool {
    if child == ancestor {
        return false;
    }
    if ancestor == "/" {
        return child.starts_with('/') && child != "/";
    }
    let ancestor = ancestor.trim_end_matches('/');
    if ancestor.is_empty() {
        return false;
    }
    let prefix = format!("{}/", ancestor);
    child.starts_with(&prefix)
}

/// The paths without duplicates and without paths inside another of them, longest first.
/// Same result as checking each pair with `path_is_descendant_of`, but each path only looks up
/// its own parent prefixes.
pub fn minimize_delete_paths(paths: Vec<String>) -> Vec<String> {
    let mut unique: Vec<String> = paths
        .into_iter()
        .map(|path| normalize_path(&path))
        .filter(|path| !path.trim().is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    unique.sort();

    let has_root = unique.iter().any(|path| path == "/");
    let mut ancestors: HashMap<&str, usize> = HashMap::new();
    for path in &unique {
        let trimmed = path.trim_end_matches('/');
        if path != "/" && !trimmed.is_empty() {
            *ancestors.entry(trimmed).or_default() += 1;
        }
    }

    let has_ancestor = |path: &str| {
        if has_root && path.starts_with('/') && path != "/" {
            return true;
        }
        let own_trimmed = path.trim_end_matches('/');
        path.match_indices('/').any(|(index, _)| {
            let prefix = &path[..index];
            let others = ancestors.get(prefix).copied().unwrap_or(0);
            others > usize::from(prefix == own_trimmed && path != "/")
        })
    };

    let mut kept: Vec<String> = unique
        .iter()
        .filter(|path| !has_ancestor(path.as_str()))
        .cloned()
        .collect();
    kept.sort_by(|left, right| right.len().cmp(&left.len()));
    kept
}

pub fn path_extension_lowercase(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_lowercase())
}

pub fn is_hidden_from_metadata(path: &Path, metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        let _ = path;
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        (metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN) != 0
    }

    #[cfg(not(windows))]
    {
        let _ = metadata;
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.starts_with('.'))
            .unwrap_or(false)
    }
}

/// Threads for work that mostly waits for a disk or a network share. Each job has its own, so a
/// slow or paused one does not hold up the others. Near the thread limit of the system it gets
/// fewer than `count`.
pub(crate) fn disk_threads(count: usize) -> Result<rayon::ThreadPool, String> {
    match rayon::ThreadPoolBuilder::new().num_threads(count).build() {
        Err(_) if count > 1 => disk_threads(count / 2),
        threads => threads.map_err(|error| error.to_string()),
    }
}

/// The metadata of a listed entry, links not followed. Windows returns it with the folder, so no
/// file is opened. Names that a Windows path cannot reach, like `file.` or `nul`, fail as they do
/// when they are opened. The size and times can lag behind for a file that is being written.
pub(crate) fn listed_metadata(entry: &fs::DirEntry) -> std::io::Result<Metadata> {
    #[cfg(windows)]
    if entry
        .file_name()
        .to_str()
        .is_none_or(|name| crate::folder_compare_copy::validate_name(name).is_err())
    {
        return fs::symlink_metadata(entry.path());
    }
    entry.metadata()
}

/// Details of what is at `path`, or of the open file `folder` with `AT_EMPTY_PATH`, links not
/// followed. A plain stat gives what the kernel knew: up to a second old for a network folder.
#[cfg(target_os = "linux")]
pub(crate) fn server_statx(
    folder: std::os::fd::RawFd,
    path: &Path,
    flags: libc::c_int,
) -> std::io::Result<libc::statx> {
    use std::os::unix::ffi::OsStrExt;

    #[cfg(test)]
    {
        let asked = if path.as_os_str().is_empty() {
            fs::read_link(format!("/proc/self/fd/{folder}"))?
        } else {
            path.to_path_buf()
        };
        let away = SERVERS_AWAY.lock().unwrap();
        if away.iter().any(|folder| asked.starts_with(folder)) {
            return Err(ErrorKind::TimedOut.into());
        }
    }
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let mut found: libc::statx = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string and `found` can be written, both for the whole call.
    let result = unsafe {
        libc::statx(
            folder,
            path.as_ptr(),
            flags | libc::AT_SYMLINK_NOFOLLOW | libc::AT_STATX_FORCE_SYNC,
            libc::STATX_BASIC_STATS,
            &mut found,
        )
    };
    if result == 0 {
        Ok(found)
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Folders whose server does not answer in a test.
#[cfg(all(test, target_os = "linux"))]
pub(crate) static SERVERS_AWAY: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// Gets the details of an open file from its server. The kernel reads only up to the size it
/// knows, so without this the end of a file that just grew is missing.
pub(crate) fn refresh_file(file: &File) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        server_statx(file.as_raw_fd(), Path::new(""), libc::AT_EMPTY_PATH)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = file;
    Ok(())
}

/// `symlink_metadata` as the server has it now. For every decision to delete or replace something
/// that depends on it being unchanged; after an error nothing may be deleted.
pub(crate) fn current_metadata(path: &Path) -> std::io::Result<Metadata> {
    #[cfg(target_os = "linux")]
    {
        let mut server = server_statx(libc::AT_FDCWD, path, 0)?;
        let is_file = u32::from(server.stx_mode) & libc::S_IFMT == libc::S_IFREG;
        let device = (server.stx_dev_major, server.stx_dev_minor);
        if is_file && crate::dir_reader::mount::is_sshfs_device(device)? {
            server = opened_statx(path)?;
        }
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() && !has_details(&metadata, &server) {
            return Err(std::io::Error::other("it changed while it was checked"));
        }
        Ok(metadata)
    }
    #[cfg(not(target_os = "linux"))]
    fs::symlink_metadata(path)
}

/// The details of a file as they are after opening it. SSHFS answers for up to 20 seconds from what
/// it knows, but asks the server when a file is opened. Not for other FUSE drives: opening a file
/// can download it there.
#[cfg(target_os = "linux")]
fn opened_statx(path: &Path) -> std::io::Result<libc::statx> {
    use std::os::fd::AsRawFd;

    let file = open_regular_file(path, false)?;
    server_statx(file.as_raw_fd(), Path::new(""), libc::AT_EMPTY_PATH)
}

/// False when the kernel knows something else than the server just said.
#[cfg(target_os = "linux")]
fn has_details(metadata: &Metadata, server: &libc::statx) -> bool {
    use std::os::unix::fs::MetadataExt;

    let modified = (server.stx_mtime.tv_sec, i64::from(server.stx_mtime.tv_nsec));
    metadata.ino() == server.stx_ino
        && metadata.len() == server.stx_size
        && (metadata.mtime(), metadata.mtime_nsec()) == modified
}

pub fn is_hidden_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        match std::fs::metadata(path) {
            Ok(metadata) => is_hidden_from_metadata(path, &metadata),
            Err(_) => false,
        }
    }

    #[cfg(not(windows))]
    {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name.starts_with('.'))
            .unwrap_or(false)
    }
}

pub fn system_time_unix_ms(value: Result<SystemTime, std::io::Error>) -> u64 {
    value
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub fn metadata_modified_time_unix_ms(metadata: &Metadata) -> u64 {
    system_time_unix_ms(metadata.modified())
}

pub fn metadata_times_unix_ms(metadata: &Metadata) -> (u64, u64, u64) {
    (
        metadata_modified_time_unix_ms(metadata),
        system_time_unix_ms(metadata.accessed()),
        system_time_unix_ms(metadata.created()),
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn allocated_file_bytes(metadata: &Metadata) -> u64 {
    use std::os::linux::fs::MetadataExt;

    // Linux st_blocks reports allocation in 512-byte units regardless of filesystem block size.
    metadata.st_blocks() * 512
}

pub fn source_and_destination_same_directory(source: &Path, destination: &Path) -> bool {
    source
        .parent()
        .map(|parent| normalize_path(&parent.to_string_lossy()))
        .map(|parent| parent == normalize_path(&destination.to_string_lossy()))
        .unwrap_or(false)
}

/// Opens a regular file for reading. A FIFO or device fails instead of blocking, and with
/// `follow_links` false so does a link.
pub fn open_regular_file(path: &Path, follow_links: bool) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let no_follow = if follow_links { 0 } else { libc::O_NOFOLLOW };
        options.custom_flags(libc::O_NONBLOCK | no_follow);
    }
    #[cfg(windows)]
    if !follow_links {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("Not a regular file"));
    }
    Ok(file)
}

pub fn path_entry_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn remove_symlink(path: &Path, metadata: &Metadata) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTypeExt;

        if metadata.file_type().is_symlink_dir() {
            return std::fs::remove_dir(path);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
    }

    std::fs::remove_file(path)
}

/// Deletes a file or a link. Never a folder, also when the item turned into one a moment ago.
pub(crate) fn remove_non_folder(path: &Path) -> std::io::Result<()> {
    let metadata = std::fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        remove_symlink(path, &metadata)
    } else {
        std::fs::remove_file(path)
    }
}

pub fn remove_dir_or_file(path: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    let result = if metadata.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        remove_non_folder(path)
    };
    result.map_err(|error| error.to_string())
}

static ATOMIC_WRITE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn create_atomic_write_file(parent: &Path, file_name: &str) -> Result<(File, PathBuf), String> {
    loop {
        let sequence = ATOMIC_WRITE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary_path = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            sequence
        ));

        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)
        {
            Ok(file) => return Ok((file, temporary_path)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(format!(
                    "Failed to create temporary file \"{}\": {error}",
                    temporary_path.display()
                ));
            }
        }
    }
}

#[cfg(windows)]
fn replace_file_with_temporary_file(temporary_path: &Path, path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    let temporary_path_wide = temporary_path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let destination_path_wide = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();

    unsafe {
        MoveFileExW(
            PCWSTR(temporary_path_wide.as_ptr()),
            PCWSTR(destination_path_wide.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|error| error.to_string())
}

#[cfg(not(windows))]
fn replace_file_with_temporary_file(temporary_path: &Path, path: &Path) -> Result<(), String> {
    fs::rename(temporary_path, path).map_err(|error| error.to_string())
}

pub fn write_file_atomically(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Path \"{}\" has no parent directory", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| {
        format!(
            "Failed to create parent directory \"{}\": {error}",
            parent.display()
        )
    })?;

    let file_name = path
        .file_name()
        .and_then(|file_name| file_name.to_str())
        .ok_or_else(|| format!("Path \"{}\" has no valid file name", path.display()))?;
    let (mut temporary_file, temporary_path) = create_atomic_write_file(parent, file_name)?;

    let write_result = (|| {
        temporary_file.write_all(contents).map_err(|error| {
            format!(
                "Failed to write temporary file \"{}\": {error}",
                temporary_path.display()
            )
        })?;
        temporary_file.sync_all().map_err(|error| {
            format!(
                "Failed to flush temporary file \"{}\": {error}",
                temporary_path.display()
            )
        })?;
        drop(temporary_file);

        replace_file_with_temporary_file(&temporary_path, path).map_err(|error| {
            format!(
                "Failed to atomically replace \"{}\" with \"{}\": {error}",
                path.display(),
                temporary_path.display()
            )
        })
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }

    write_result
}

pub fn unique_path_with_index(
    path: &Path,
    start_index: u32,
    default_stem: &str,
    default_extension: Option<&str>,
    max_index_exclusive: Option<u32>,
) -> std::path::PathBuf {
    unique_path_where(
        path,
        start_index,
        default_stem,
        default_extension,
        max_index_exclusive,
        path_entry_exists,
    )
}

/// The same with `exists` deciding which names are taken.
pub fn unique_path_where(
    path: &Path,
    start_index: u32,
    default_stem: &str,
    default_extension: Option<&str>,
    max_index_exclusive: Option<u32>,
    exists: impl Fn(&Path) -> bool,
) -> std::path::PathBuf {
    if !exists(path) {
        return path.to_path_buf();
    }

    let parent = path.parent().unwrap_or(Path::new(""));
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(default_stem);
    let extension = path
        .extension()
        .map(|value| format!(".{}", value.to_string_lossy()))
        .or_else(|| default_extension.map(|value| format!(".{}", value)))
        .unwrap_or_default();

    if let Some(max_index) = max_index_exclusive {
        for index in start_index..max_index {
            let candidate = parent.join(format!("{} ({}){}", stem, index, extension));
            if !exists(&candidate) {
                return candidate;
            }
        }
        return path.to_path_buf();
    }

    let mut index = start_index;
    loop {
        let candidate = parent.join(format!("{} ({}){}", stem, index, extension));
        if !exists(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

pub fn is_unc_recycle_path(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();

    if has_extended_unc_prefix(&lower) {
        return true;
    }

    if lower.starts_with("//?/") || lower.starts_with("//./") {
        return false;
    }

    lower.starts_with("//") && !lower.starts_with("///")
}

fn has_extended_unc_prefix(lower: &str) -> bool {
    for prefix in ["//?/unc", "//./unc"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return rest.is_empty() || rest.starts_with('/');
        }
    }

    false
}

pub fn windows_drive_letter(path: &str) -> Option<char> {
    if is_unc_recycle_path(path) {
        return None;
    }

    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("//?/")
        .or_else(|| lower.strip_prefix("//./"))
        .unwrap_or(lower.as_str());
    let mut chars = rest.chars();
    let letter = chars.next()?;

    if !letter.is_ascii_alphabetic() || chars.next() != Some(':') {
        return None;
    }

    Some(letter.to_ascii_uppercase())
}

#[cfg(windows)]
fn windows_drive_letter_is_remote(letter: char) -> bool {
    let root = format!("{}:\\", letter.to_ascii_uppercase());
    let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) == DRIVE_REMOTE }
}

#[cfg(not(windows))]
fn windows_drive_letter_is_remote(_letter: char) -> bool {
    false
}

fn can_use_recycle_bin(path: &str, drive_is_remote: impl FnOnce(char) -> bool) -> bool {
    !is_unc_recycle_path(path) && !windows_drive_letter(path).is_some_and(drive_is_remote)
}

pub fn path_can_use_recycle_bin(path: &str) -> bool {
    can_use_recycle_bin(path, windows_drive_letter_is_remote)
}

/// Asks the drive type once per drive letter, not once per path.
pub fn recycle_bin_unavailable_paths(paths: Vec<String>) -> Vec<String> {
    let mut remote_drives: HashMap<char, bool> = HashMap::new();
    paths
        .into_iter()
        .filter(|path| {
            !can_use_recycle_bin(path, |letter| {
                *remote_drives
                    .entry(letter)
                    .or_insert_with(|| windows_drive_letter_is_remote(letter))
            })
        })
        .collect()
}

pub fn delete_path_to_trash(path: &Path, path_text: &str) -> Result<(), String> {
    if !path_can_use_recycle_bin(path_text) {
        return Err("Recycle Bin is not available for this location".to_string());
    }

    #[cfg(target_os = "linux")]
    return crate::system_integration::delete_to_trash(path);
    #[cfg(not(target_os = "linux"))]
    trash::delete(path).map_err(format_trash_error)
}

pub fn format_trash_error(error: trash::Error) -> String {
    match error {
        trash::Error::Unknown { description } => description,
        trash::Error::Os { description, .. } => description,
        #[cfg(all(unix, not(target_os = "ios"), not(target_os = "android")))]
        trash::Error::FileSystem { path, source } => {
            format!("{}: {}", path.display(), source)
        }
        trash::Error::TargetedRoot => "Cannot move a root folder to the trash.".to_string(),
        trash::Error::CouldNotAccess { target } => format!("Could not access: {target}"),
        trash::Error::CanonicalizePath { original } => {
            format!("Could not resolve path: {}", original.display())
        }
        trash::Error::ConvertOsString { original } => original.to_string_lossy().into_owned(),
        trash::Error::RestoreCollision { path, .. } => {
            format!(
                "Could not complete the trash operation (collision at {}).",
                path.display()
            )
        }
        trash::Error::RestoreTwins { path, .. } => {
            format!(
                "Could not complete the trash operation (duplicate item at {}).",
                path.display()
            )
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod server_details_tests {
    use super::*;

    #[test]
    fn details_that_differ_from_the_answer_of_the_server_are_noticed() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.txt");
        fs::write(&path, b"").unwrap();
        let known = fs::symlink_metadata(&path).unwrap();
        let ask = || server_statx(libc::AT_FDCWD, &path, 0).unwrap();
        assert!(has_details(&known, &ask()));

        // The same time, but it was empty before.
        fs::write(&path, b"filled").unwrap();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(known.modified().unwrap()).unwrap();
        assert!(!has_details(&known, &ask()));
        let known = current_metadata(&path).unwrap();
        assert_eq!(known.len(), 6);

        // The same size, but a nanosecond later.
        let later = known.modified().unwrap() + std::time::Duration::from_nanos(1);
        file.set_modified(later).unwrap();
        assert!(!has_details(&known, &ask()));

        // Another file with the same size and time.
        let other = temp.path().join("b.txt");
        fs::write(&other, b"filled").unwrap();
        let file = OpenOptions::new().write(true).open(&other).unwrap();
        file.set_modified(later).unwrap();
        let known = current_metadata(&path).unwrap();
        fs::rename(&other, &path).unwrap();
        assert!(!has_details(&known, &ask()));
    }

    #[test]
    fn an_opened_file_gives_the_same_details_and_a_link_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.txt");
        fs::write(&path, b"text").unwrap();
        let known = fs::symlink_metadata(&path).unwrap();
        assert!(has_details(&known, &opened_statx(&path).unwrap()));

        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(opened_statx(&link).is_err());

        SERVERS_AWAY.lock().unwrap().push(temp.path().to_path_buf());
        assert!(opened_statx(&path).is_err());
        assert!(current_metadata(&path).is_err());
    }

    #[test]
    fn links_are_not_followed_and_a_missing_item_is_told() {
        let temp = tempfile::tempdir().unwrap();
        let link = temp.path().join("link");
        std::os::unix::fs::symlink("missing", &link).unwrap();
        assert!(current_metadata(&link).unwrap().is_symlink());
        assert!(current_metadata(temp.path()).unwrap().is_dir());
        let missing = current_metadata(&temp.path().join("missing")).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
    }
}

#[cfg(test)]
mod atomic_write_tests {
    use super::write_file_atomically;

    #[test]
    fn atomic_file_write_replaces_existing_content() {
        let temporary_directory = tempfile::tempdir().expect("temporary directory");
        let path = temporary_directory.path().join("state.txt");
        std::fs::write(&path, b"old").expect("initial file");

        write_file_atomically(&path, b"new").expect("atomic replacement");

        assert_eq!(std::fs::read(&path).expect("replaced file"), b"new");
        assert_eq!(
            std::fs::read_dir(temporary_directory.path())
                .expect("directory listing")
                .count(),
            1
        );
    }
}

#[cfg(test)]
mod path_minimize_tests {
    use super::{minimize_delete_paths, path_is_descendant_of};

    #[test]
    fn descendant_under_root() {
        assert!(path_is_descendant_of("/a/b", "/"));
        assert!(!path_is_descendant_of("/", "/"));
    }

    #[test]
    fn descendant_nested() {
        assert!(path_is_descendant_of("/a/b/c", "/a/b"));
        assert!(!path_is_descendant_of("/a/b", "/a/b"));
        assert!(!path_is_descendant_of("/a/b2", "/a/b"));
    }

    #[test]
    fn descendant_windows_drive_prefix() {
        assert!(path_is_descendant_of("C:/foo/bar", "C:/foo"));
        assert!(!path_is_descendant_of("C:/foobar", "C:/foo"));
    }

    #[test]
    fn minimize_drops_child_when_parent_selected() {
        let result =
            minimize_delete_paths(vec!["/project/a".to_string(), "/project/a/b".to_string()]);
        assert_eq!(result, vec!["/project/a"]);
    }

    #[test]
    fn minimize_keeps_siblings() {
        let mut result =
            minimize_delete_paths(vec!["/project/a/x".to_string(), "/project/b/y".to_string()]);
        result.sort();
        assert_eq!(result, vec!["/project/a/x", "/project/b/y"]);
    }

    #[test]
    fn minimize_dedupes() {
        let result = minimize_delete_paths(vec!["/x".to_string(), "/x".to_string()]);
        assert_eq!(result, vec!["/x"]);
    }

    /// The former pairwise version, to check that the fast one keeps the same paths.
    fn minimize_pairwise(paths: &[&str]) -> Vec<String> {
        let unique: std::collections::HashSet<String> = paths
            .iter()
            .map(|path| super::normalize_path(path))
            .filter(|path| !path.trim().is_empty())
            .collect();
        let mut kept: Vec<String> = unique
            .iter()
            .filter(|candidate| {
                !unique
                    .iter()
                    .any(|other| path_is_descendant_of(candidate, other))
            })
            .cloned()
            .collect();
        kept.sort();
        kept
    }

    #[test]
    fn minimize_matches_the_pairwise_check() {
        let cases: &[&[&str]] = &[
            &["/a", "/a/b", "/a/b/c", "/ab", "/a b", "/b/a"],
            &["/", "/a", "//", "/a/b"],
            &["//", "///", "/a"],
            &["/a/", "/a//", "/a", "/a/b"],
            &["/a/", "/a/b"],
            &["C:/", "C:/foo", "C:/foobar", "C:", "D:/x"],
            &["C:", "C:/"],
            &["notes.txt", "notes.txt/x", " ", "", "a"],
            &["/x/y/", "/x/y/z", "/x/yz"],
        ];
        for case in cases {
            let mut fast =
                minimize_delete_paths(case.iter().map(|path| path.to_string()).collect());
            fast.sort();
            assert_eq!(fast, minimize_pairwise(case), "{case:?}");
        }
    }

    #[test]
    fn minimize_returns_longest_first_in_a_stable_order() {
        let result = minimize_delete_paths(
            ["/b", "/a", "/ccc", "/a/x/y"]
                .iter()
                .map(|path| path.to_string())
                .collect(),
        );
        assert_eq!(result, vec!["/ccc", "/a", "/b"]);
    }

    #[test]
    fn minimize_handles_many_paths_quickly() {
        let mut paths: Vec<String> = (0..20_000)
            .map(|index| format!("/data/folder{}/file{}", index % 200, index))
            .collect();
        paths.extend((0..100).map(|index| format!("/data/folder{}", index)));
        let result = minimize_delete_paths(paths);
        assert_eq!(result.len(), 100 + 10_000);
    }
}

#[cfg(test)]
mod recycle_bin_tests {
    use super::{
        delete_path_to_trash, is_unc_recycle_path, path_can_use_recycle_bin,
        recycle_bin_unavailable_paths, windows_drive_letter,
    };
    use std::path::Path;

    #[test]
    fn unc_paths_cannot_use_the_recycle_bin() {
        let unc_paths = [
            r"\\server\share\file.txt",
            "//server/share/file.txt",
            r"\\?\UNC\server\share\file.txt",
            "//?/UNC/server/share/file.txt",
            r"\\.\UNC\server\share\file.txt",
            "//./unc/server/share/file.txt",
        ];

        for path in unc_paths {
            assert!(is_unc_recycle_path(path), "{path}");
            assert!(!path_can_use_recycle_bin(path), "{path}");
        }
    }

    #[test]
    fn local_paths_are_not_unc() {
        let local_paths = [
            r"C:\Users\file.txt",
            "C:/Users/file.txt",
            r"\\?\C:\Users\file.txt",
            "//?/C:/Users/file.txt",
            "/home/user/file.txt",
            "notes.txt",
        ];

        for path in local_paths {
            assert!(!is_unc_recycle_path(path), "{path}");
        }

        assert!(path_can_use_recycle_bin("/home/user/file.txt"));
        assert!(path_can_use_recycle_bin("notes.txt"));
    }

    #[cfg(not(windows))]
    #[test]
    fn drive_letter_paths_stay_recyclable_without_drive_type_api() {
        assert!(path_can_use_recycle_bin(r"C:\Users\file.txt"));
        assert!(path_can_use_recycle_bin("C:/Users/file.txt"));
        assert!(path_can_use_recycle_bin(r"\\?\C:\Users\file.txt"));
        assert!(path_can_use_recycle_bin("//?/C:/Users/file.txt"));
    }

    #[test]
    fn drive_letter_parser_ignores_unc_and_keeps_local_drives() {
        assert_eq!(windows_drive_letter("Z:/nas/file.txt"), Some('Z'));
        assert_eq!(windows_drive_letter(r"\\?\D:\data\file.txt"), Some('D'));
        assert_eq!(windows_drive_letter(r"\\server\share\file.txt"), None);
        assert_eq!(windows_drive_letter("/home/user/file.txt"), None);
        assert_eq!(windows_drive_letter("notes.txt"), None);
    }

    #[test]
    fn unavailable_path_list_keeps_only_unc_paths() {
        let unavailable = recycle_bin_unavailable_paths(vec![
            "/home/user/file.txt".to_string(),
            r"\\server\share\file.txt".to_string(),
            "//nas/docs/a.txt".to_string(),
            "notes.txt".to_string(),
        ]);

        assert_eq!(
            unavailable,
            vec![
                r"\\server\share\file.txt".to_string(),
                "//nas/docs/a.txt".to_string(),
            ]
        );
    }

    #[test]
    fn trash_rejects_unc_path_without_deleting() {
        let temp = tempfile::tempdir().unwrap();
        let file_path = temp.path().join("notes.txt");
        std::fs::write(&file_path, b"data").unwrap();

        let error = delete_path_to_trash(&file_path, r"\\server\share\notes.txt").unwrap_err();

        assert_eq!(error, "Recycle Bin is not available for this location");
        assert_eq!(std::fs::read(&file_path).unwrap(), b"data");
        assert!(delete_path_to_trash(
            Path::new(r"\\server\share\file.txt"),
            r"\\server\share\file.txt",
        )
        .is_err());
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn unescape_mount_field(bytes: &[u8]) -> Vec<u8> {
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        let octal_digits = bytes.get(index + 1..index + 4);
        let octal_value = octal_digits
            .filter(|digits| {
                bytes[index] == b'\\' && digits.iter().all(|digit| (b'0'..=b'7').contains(digit))
            })
            .and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok());

        match octal_value {
            Some(value) => {
                decoded.push(value);
                index += 4;
            }
            None => {
                decoded.push(bytes[index]);
                index += 1;
            }
        }
    }

    decoded
}
