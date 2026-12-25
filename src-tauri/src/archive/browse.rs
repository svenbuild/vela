// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Archives opened like folders. In a path such as `/home/a/photos.zip/2024/x.jpg` the
//! deepest part that exists on disk is the archive file and the rest is the path inside it.
//! An archive inside an archive is unpacked into the session folder and read from there.
//! Every entry is read with the same plan (names, limits) as an extraction.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dir_reader::{listed_entry, ArchiveFolder, DirContents, DirEntry, OpenedDirectoryTimes};
use crate::file_operations::ConflictItem;
use crate::smb_share;
use crate::utils::normalize_path;

use super::encoding::check_archive_path;
use super::extract::{
    extract_archive_to_directory_with_options, list_extract_conflicts, plan_archive,
    EntrySelection, ExtractOptions, RootFolder,
};
use super::extract_output::{path_key, ConflictResolutions};
use super::format::ArchiveFormat;
use super::jobs::{ProgressSink, ARCHIVE_ERROR_ENCRYPTED};
use super::tar_archive::PlanKey;

const MAX_CACHED_INDEXES: usize = 8;

pub struct IndexEntry {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Every entry of one archive version, with the folders that are only implied by the paths
/// of their entries.
pub struct ArchiveIndex {
    pub format: ArchiveFormat,
    pub encrypted: bool,
    pub encoding: Option<String>,
    entries: Vec<IndexEntry>,
    by_path: HashMap<PathBuf, usize>,
    children: HashMap<PathBuf, Vec<usize>>,
}

impl ArchiveIndex {
    fn build(file: &Path) -> Result<Self, String> {
        let format = ArchiveFormat::detect(file)?;
        let (encrypted, encoding) = match format {
            ArchiveFormat::Zip | ArchiveFormat::SevenZip => {
                let check = check_archive_path(&file.to_string_lossy())?;
                (check.encrypted, check.detected_encoding)
            }
            _ => (false, None),
        };
        let planned = plan_archive(
            file,
            format,
            encoding.as_deref(),
            None,
            RootFolder::Keep,
            &ProgressSink::detached(),
        )?;
        let mut index = Self {
            format,
            encrypted,
            encoding,
            entries: Vec::with_capacity(planned.len()),
            by_path: HashMap::with_capacity(planned.len()),
            children: HashMap::new(),
        };
        for entry in planned {
            index.insert(IndexEntry {
                path: entry.relative_path,
                is_dir: entry.is_dir,
                size: entry.size,
                modified: entry.modified,
            });
        }
        Ok(index)
    }

    /// Adds `entry` and the folders it is in. A later entry with the same path wins, as in
    /// an extraction.
    fn insert(&mut self, entry: IndexEntry) {
        let parent = entry.path.parent().unwrap_or(Path::new("")).to_path_buf();
        if !parent.as_os_str().is_empty() && self.get(&parent).is_none() {
            self.insert(IndexEntry {
                path: parent.clone(),
                is_dir: true,
                size: 0,
                modified: None,
            });
        }
        let key = path_key(&entry.path).into_owned();
        if let Some(&position) = self.by_path.get(&key) {
            self.entries[position] = entry;
            return;
        }
        let position = self.entries.len();
        self.by_path.insert(key, position);
        self.children
            .entry(path_key(&parent).into_owned())
            .or_default()
            .push(position);
        self.entries.push(entry);
    }

    pub fn get(&self, path: &Path) -> Option<&IndexEntry> {
        self.by_path
            .get(&*path_key(path))
            .map(|&position| &self.entries[position])
    }

    pub fn children<'a>(&'a self, folder: &Path) -> impl Iterator<Item = &'a IndexEntry> + 'a {
        self.children
            .get(&*path_key(folder))
            .into_iter()
            .flatten()
            .map(|&position| &self.entries[position])
    }
}

/// The indexes read last, so moving around in a big archive does not read it again.
static INDEXES: Mutex<Vec<(PlanKey, Arc<ArchiveIndex>)>> = Mutex::new(Vec::new());

pub fn index_of(file: &Path) -> Result<Arc<ArchiveIndex>, String> {
    let key = PlanKey::of(file).ok_or_else(|| format!("Failed to read {}", file.display()))?;
    if let Ok(mut indexes) = INDEXES.lock() {
        if let Some(position) = indexes.iter().position(|(cached, _)| *cached == key) {
            let cached = indexes.remove(position);
            let index = cached.1.clone();
            indexes.push(cached);
            return Ok(index);
        }
    }
    let index = Arc::new(ArchiveIndex::build(file)?);
    if let Ok(mut indexes) = INDEXES.lock() {
        if indexes.len() >= MAX_CACHED_INDEXES {
            indexes.remove(0);
        }
        indexes.push((key, index.clone()));
    }
    Ok(index)
}

/// Unpacked entries of this session live here; it is removed on exit and at the next start.
static SESSION_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Removes what earlier sessions left in `cache_dir` and starts a new session folder.
pub fn start_session(cache_dir: &Path) {
    let base = cache_dir.join("archive-entries");
    let _ = fs::remove_dir_all(&base);
    let folder = fs::create_dir_all(&base)
        .and_then(|()| crate::sandbox::private_folder(&base, "session-"))
        .map(tempfile::TempDir::keep);
    match folder {
        Ok(folder) => {
            *SESSION_FOLDER
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = Some(folder)
        }
        Err(error) => log::warn!("Failed to create the archive session folder: {}", error),
    }
}

pub fn end_session() {
    if let Some(folder) = SESSION_FOLDER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
    {
        let _ = fs::remove_dir_all(folder);
    }
}

/// The session folder; one in the system temp folder when the app did not start one.
pub(super) fn session_folder() -> Result<PathBuf, String> {
    let mut folder = SESSION_FOLDER
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if folder.as_ref().is_none_or(|path| !path.is_dir()) {
        let created =
            crate::sandbox::private_folder(&std::env::temp_dir(), "vela-archive-entries-")
                .map_err(|error| format!("Failed to create temporary folder: {}", error))?;
        *folder = Some(created.keep());
    }
    Ok(folder.clone().unwrap_or_default())
}

/// Whether Vela may write the archive file (on Windows: it is not marked read-only).
#[cfg(unix)]
fn is_writable(file: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(file.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` is a valid C string that lives for the call.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(not(unix))]
fn is_writable(file: &Path) -> bool {
    fs::metadata(file).is_ok_and(|metadata| !metadata.permissions().readonly())
}

/// A place inside an archive.
pub struct Location {
    /// The archive file on disk; for an archive inside an archive, its unpacked copy.
    pub file: PathBuf,
    /// The path of the archive as Vela shows it.
    pub root: String,
    /// The path inside the archive, empty for its top level.
    pub inner: PathBuf,
    pub index: Arc<ArchiveIndex>,
    pub nested: bool,
}

impl Location {
    /// The path Vela shows for `inner`.
    pub fn path_of(&self, inner: &Path) -> String {
        if inner.as_os_str().is_empty() {
            self.root.clone()
        } else {
            format!("{}/{}", self.root, normalize_path(&inner.to_string_lossy()))
        }
    }

    /// Why the archive cannot be changed, `None` when it can.
    pub fn read_only_reason(&self) -> Option<&'static str> {
        if self.index.format == ArchiveFormat::Rar {
            Some("rar")
        } else if self.nested {
            Some("nested")
        } else if self.index.encrypted {
            Some("encrypted")
        } else if !is_writable(&self.file) {
            Some("file")
        } else {
            None
        }
    }

    fn to_dir_entry(&self, entry: &IndexEntry) -> DirEntry {
        let item_count = entry
            .is_dir
            .then(|| u32::try_from(self.index.children(&entry.path).count()).unwrap_or(u32::MAX));
        listed_entry(
            self.path_of(&entry.path),
            entry.is_dir,
            entry.size,
            unix_ms(entry.modified),
            item_count,
        )
    }
}

fn unix_ms(time: Option<SystemTime>) -> u64 {
    time.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as u64)
}

/// The archive file `path` starts with and the rest of the path. An archive file itself
/// counts only with `include_archive`.
fn split_at_archive_file(path: &Path, include_archive: bool) -> Option<(PathBuf, PathBuf)> {
    let mut existing = path;
    while fs::symlink_metadata(existing).is_err() {
        existing = existing.parent()?;
    }
    if (existing == path && !include_archive) || !fs::metadata(existing).ok()?.is_file() {
        return None;
    }
    ArchiveFormat::detect(existing).ok()?;
    Some((
        existing.to_path_buf(),
        path.strip_prefix(existing).ok()?.to_path_buf(),
    ))
}

/// Where `path` is inside an archive; `None` when it is not inside one. With `open_last`,
/// a path that ends at an archive inside the archive is opened, so it can be listed.
pub fn locate(path: &str, open_last: bool) -> Result<Option<Location>, String> {
    let path = PathBuf::from(normalize_path(path));
    let Some((file, inner)) = split_at_archive_file(&path, open_last) else {
        return Ok(None);
    };
    let mut location = Location {
        root: normalize_path(&file.to_string_lossy()),
        index: index_of(&file)?,
        file,
        inner,
        nested: false,
    };
    while let Some(archive_entry) = archive_on_the_way(&location, open_last) {
        let file = unpacked(&location, &archive_entry)?;
        location = Location {
            root: location.path_of(&archive_entry),
            inner: location
                .inner
                .strip_prefix(&archive_entry)
                .unwrap_or(Path::new(""))
                .to_path_buf(),
            index: index_of(&file)?,
            file,
            nested: true,
        };
    }
    Ok(Some(location))
}

/// The first file entry on the way to `location.inner` that has more of the path after it,
/// or, with `open_last`, that ends it.
fn archive_on_the_way(location: &Location, open_last: bool) -> Option<PathBuf> {
    let mut prefix = PathBuf::new();
    for component in location.inner.components() {
        prefix.push(component);
        let entry = location.index.get(&prefix)?;
        if !entry.is_dir {
            return (prefix != location.inner || open_last).then_some(prefix);
        }
    }
    None
}

/// An entry unpacked into the session folder.
struct Unpacked {
    archive: PlanKey,
    inner: PathBuf,
    output: PathBuf,
    /// The copy as it was unpacked; an app may have changed it since.
    copy: PlanKey,
}

/// Unpacked files, reused while neither their archive nor the copy changed. Folders are
/// always unpacked again: an edit to a file inside one leaves the folder itself unchanged.
static UNPACKED: Mutex<Vec<Unpacked>> = Mutex::new(Vec::new());

/// The entry `inner` unpacked into the session folder.
pub fn unpacked(location: &Location, inner: &Path) -> Result<PathBuf, String> {
    let name = inner.file_name().ok_or("Invalid archive entry")?;
    let Some(entry) = location.index.get(inner) else {
        return Err(format!("Path does not exist: {}", location.path_of(inner)));
    };
    let is_dir = entry.is_dir;
    if location.index.encrypted {
        return Err(ARCHIVE_ERROR_ENCRYPTED.to_string());
    }
    let key = PlanKey::of(&location.file).filter(|_| !is_dir);
    if let Ok(mut unpacked) = UNPACKED.lock() {
        let same_entry =
            |entry: &Unpacked| Some(&entry.archive) == key.as_ref() && entry.inner == inner;
        let found = unpacked.iter().find(|entry| {
            same_entry(entry) && PlanKey::of(&entry.output).as_ref() == Some(&entry.copy)
        });
        if let Some(entry) = found {
            return Ok(entry.output.clone());
        }
        unpacked.retain(|entry| !same_entry(entry));
    }

    let folder = crate::sandbox::private_folder(&session_folder()?, "entry-")
        .map_err(|error| format!("Failed to create temporary folder: {}", error))?
        .keep();
    let selection = EntrySelection {
        parent: inner.parent().unwrap_or(Path::new("")).to_path_buf(),
        items: vec![inner.to_path_buf()],
    };
    let extracted = extract_archive_to_directory_with_options(
        &location.file,
        &folder,
        ExtractOptions {
            password: None,
            encoding: location.index.encoding.as_deref(),
            root_folder: RootFolder::Select(&selection),
            conflict_resolutions: None,
            sink: None,
        },
    );
    if let Err(error) = extracted {
        let _ = fs::remove_dir_all(&folder);
        return Err(error);
    }
    let output = folder.join(name);
    if let (Some(archive), Some(copy), Ok(mut unpacked)) =
        (key, PlanKey::of(&output), UNPACKED.lock())
    {
        unpacked.push(Unpacked {
            archive,
            inner: inner.to_path_buf(),
            output: output.clone(),
            copy,
        });
    }
    Ok(output)
}

fn not_found(path: &str) -> String {
    smb_share::missing_path(path)
}

/// The folder `path` inside an archive; `None` when `path` is not inside one.
pub fn read_folder(path: &str) -> Result<Option<DirContents>, String> {
    let Some(location) = locate(path, true)? else {
        return Ok(None);
    };
    let folder = if location.inner.as_os_str().is_empty() {
        None
    } else {
        Some(
            location
                .index
                .get(&location.inner)
                .filter(|entry| entry.is_dir)
                .ok_or_else(|| not_found(path))?,
        )
    };
    let mut entries: Vec<DirEntry> = location
        .index
        .children(&location.inner)
        .map(|entry| location.to_dir_entry(entry))
        .collect();
    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
    let modified_time = match folder {
        Some(folder) => unix_ms(folder.modified),
        None => unix_ms(
            fs::metadata(&location.file)
                .and_then(|metadata| metadata.modified())
                .ok(),
        ),
    };

    Ok(Some(DirContents {
        path: location.path_of(&location.inner),
        total_count: entries.len(),
        entries,
        opened_directory_times: OpenedDirectoryTimes {
            modified_time,
            accessed_time: 0,
            created_time: 0,
        },
        from_directory: false,
        archive: Some(ArchiveFolder {
            root: location.root.clone(),
            read_only: location.read_only_reason().map(str::to_string),
        }),
    }))
}

/// The entry at `path` inside an archive; `None` when `path` is not inside one.
pub fn read_entry(path: &str) -> Result<Option<DirEntry>, String> {
    let Some(location) = locate(path, false)? else {
        return Ok(None);
    };
    let entry = location
        .index
        .get(&location.inner)
        .ok_or_else(|| not_found(path))?;
    Ok(Some(location.to_dir_entry(entry)))
}

/// Size and counts of everything below a folder inside an archive.
#[derive(Debug, Default, PartialEq)]
pub struct FolderTotals {
    pub size: u64,
    pub file_count: u64,
    pub dir_count: u64,
}

/// The totals of the archive folder `path`; `None` when `path` is not inside an archive.
pub fn folder_totals(path: &str) -> Result<Option<FolderTotals>, String> {
    let Some(location) = locate(path, true)? else {
        return Ok(None);
    };
    let mut totals = FolderTotals::default();
    let mut folders = vec![location.inner.clone()];
    while let Some(folder) = folders.pop() {
        for entry in location.index.children(&folder) {
            if entry.is_dir {
                totals.dir_count += 1;
                folders.push(entry.path.clone());
            } else {
                totals.size += entry.size;
                totals.file_count += 1;
            }
        }
    }
    Ok(Some(totals))
}

/// Visits everything below the archive folder `path`, level by level, until `cancel_flag`
/// is set. Returns `false` when `path` is not inside an archive.
pub fn walk_folder(
    path: &str,
    cancel_flag: &AtomicBool,
    mut visit: impl FnMut(DirEntry),
) -> Result<bool, String> {
    let Some(location) = locate(path, true)? else {
        return Ok(false);
    };
    let mut folders = VecDeque::from([location.inner.clone()]);
    while let Some(folder) = folders.pop_front() {
        for entry in location.index.children(&folder) {
            if cancel_flag.load(Ordering::SeqCst) {
                return Ok(true);
            }
            if entry.is_dir {
                folders.push_back(entry.path.clone());
            }
            visit(location.to_dir_entry(entry));
        }
    }
    Ok(true)
}

/// The archive and selection of `paths`, which must all be in the same archive folder.
pub fn locate_selection(paths: &[String]) -> Result<(Location, EntrySelection), String> {
    let mut first: Option<Location> = None;
    let mut items = Vec::with_capacity(paths.len());
    for path in paths {
        let location = locate(path, false)?.ok_or_else(|| not_found(path))?;
        if location.inner.as_os_str().is_empty() || location.index.get(&location.inner).is_none() {
            return Err(not_found(path));
        }
        if let Some(first) = &first {
            if first.file != location.file || first.inner.parent() != location.inner.parent() {
                return Err("The items are not in the same archive folder".to_string());
            }
        }
        items.push(location.inner.clone());
        first.get_or_insert(location);
    }
    let location = first.ok_or("No items selected")?;
    let parent = location
        .inner
        .parent()
        .unwrap_or(Path::new(""))
        .to_path_buf();
    Ok((location, EntrySelection { parent, items }))
}

/// The selected paths without those inside another selected folder: a subfolder search can
/// list a folder and its own contents, and the folder already brings them along.
fn top_level(paths: &[String]) -> Vec<&String> {
    paths
        .iter()
        .filter(|path| {
            !paths
                .iter()
                .any(|other| Path::new(path.as_str()).starts_with(other) && other != *path)
        })
        .collect()
}

/// Splits the top-level `paths` into groups that share a folder, in their first order. A
/// subfolder search can select entries of several archive folders; each action runs once per
/// folder.
pub fn group_by_folder(paths: &[String]) -> Vec<Vec<String>> {
    let mut groups: Vec<(Option<&Path>, Vec<String>)> = Vec::new();
    for path in top_level(paths) {
        let parent = Path::new(path).parent();
        match groups.iter_mut().find(|(folder, _)| *folder == parent) {
            Some((_, group)) => group.push(path.clone()),
            None => groups.push((parent, vec![path.clone()])),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

/// Entries of several folders land side by side in one destination, so two of them must not
/// share a name. Checked before anything is written, so a move never stops half done.
pub fn ensure_unique_names(paths: &[String], destination: &Path) -> Result<(), String> {
    let ignores_case = smb_share::will_be_on_share(destination);
    let mut names = std::collections::HashSet::new();
    for group in group_by_folder(paths) {
        // An extraction gives the second of two names in one folder a new name.
        let folded: std::collections::HashSet<String> = group
            .iter()
            .map(|path| {
                let name = Path::new(path).file_name().unwrap_or_default();
                let name = name.to_string_lossy();
                if ignores_case {
                    name.to_lowercase()
                } else {
                    name.into_owned()
                }
            })
            .collect();
        if !names.is_disjoint(&folded) {
            return Err(super::jobs::ARCHIVE_ERROR_SAME_NAME_SELECTED.to_string());
        }
        names.extend(folded);
    }
    Ok(())
}

/// Unpacks the entries at `paths` into `destination` like an extraction.
pub fn extract_entries(
    paths: &[String],
    destination: &Path,
    conflict_resolutions: Option<&ConflictResolutions>,
    sink: &ProgressSink,
) -> Result<(), String> {
    ensure_unique_names(paths, destination)?;
    for group in group_by_folder(paths) {
        extract_folder_entries(&group, destination, conflict_resolutions, sink)?;
    }
    Ok(())
}

fn extract_folder_entries(
    paths: &[String],
    destination: &Path,
    conflict_resolutions: Option<&ConflictResolutions>,
    sink: &ProgressSink,
) -> Result<(), String> {
    let (location, selection) = locate_selection(paths)?;
    if location.index.encrypted {
        return Err(ARCHIVE_ERROR_ENCRYPTED.to_string());
    }
    extract_archive_to_directory_with_options(
        &location.file,
        destination,
        ExtractOptions {
            password: None,
            encoding: location.index.encoding.as_deref(),
            root_folder: RootFolder::Select(&selection),
            conflict_resolutions,
            sink: Some(sink),
        },
    )
}

pub fn list_entry_conflicts(
    paths: &[String],
    destination: &Path,
    sink: &ProgressSink,
) -> Result<Vec<ConflictItem>, String> {
    ensure_unique_names(paths, destination)?;
    let mut conflicts = Vec::new();
    for group in group_by_folder(paths) {
        conflicts.extend(list_folder_entry_conflicts(&group, destination, sink)?);
    }
    Ok(conflicts)
}

fn list_folder_entry_conflicts(
    paths: &[String],
    destination: &Path,
    sink: &ProgressSink,
) -> Result<Vec<ConflictItem>, String> {
    let (location, selection) = locate_selection(paths)?;
    list_extract_conflicts(
        &location.file,
        Path::new(&location.path_of(&selection.parent)),
        destination,
        location.index.encoding.as_deref(),
        None,
        RootFolder::Select(&selection),
        sink,
    )
}

/// The paths other apps can open: entries inside archives are unpacked first.
#[tauri::command]
pub async fn prepare_paths_for_opening(paths: Vec<String>) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| match locate(&path, false)? {
                Some(location) => Ok(normalize_path(
                    &unpacked(&location, &location.inner)?.to_string_lossy(),
                )),
                None => Ok(path),
            })
            .collect()
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Whether the file at `path` can be opened as a folder. Files on disk are checked by their
/// content, entries inside archives by their name.
#[tauri::command]
pub async fn can_browse_archive(path: String) -> bool {
    tokio::task::spawn_blocking(move || {
        let normalized = PathBuf::from(normalize_path(&path));
        if fs::symlink_metadata(&normalized).is_ok() {
            return ArchiveFormat::detect(&normalized).is_ok();
        }
        let named_like_archive = normalized
            .file_name()
            .is_some_and(|name| ArchiveFormat::from_file_name(&name.to_string_lossy()).is_some());
        named_like_archive && matches!(locate(&path, false), Ok(Some(_)))
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use zip::unstable::write::FileOptionsExt;

    pub(crate) fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in files {
            if name.ends_with('/') {
                writer
                    .add_directory(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
            } else {
                writer
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(data).unwrap();
            }
        }
        writer.finish().unwrap();
    }

    /// Holds `secret.txt` with the text "hidden".
    pub(crate) fn write_encrypted_zip(path: &Path, password: &[u8]) {
        let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .with_deprecated_encryption(password)
            .unwrap();
        writer.start_file("secret.txt", options).unwrap();
        writer.write_all(b"hidden").unwrap();
        writer.finish().unwrap();
    }

    fn names(contents: &DirContents) -> Vec<(&str, bool)> {
        contents
            .entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.is_dir))
            .collect()
    }

    fn path_in(base: &Path, inner: &str) -> String {
        format!("{}/{}", normalize_path(&base.to_string_lossy()), inner)
    }

    #[test]
    fn lists_each_folder_level_with_implied_folders() {
        let temp = tempfile::tempdir().unwrap();
        let zip = temp.path().join("photos.zip");
        write_zip(
            &zip,
            &[
                ("readme.txt", b"hi"),
                ("2024/may/a.jpg", b"jpg"),
                ("empty/", b""),
            ],
        );

        let top = read_folder(&zip.to_string_lossy()).unwrap().unwrap();
        assert_eq!(
            names(&top),
            [("2024", true), ("empty", true), ("readme.txt", false)]
        );
        assert_eq!(top.archive.as_ref().unwrap().read_only, None);
        assert_eq!(top.entries[0].item_count, Some(1));
        assert_eq!(top.entries[2].size, 2);
        assert_eq!(top.entries[2].path, path_in(&zip, "readme.txt"));
        assert!(top.entries[2].modified_time > 0);

        let may = read_folder(&path_in(&zip, "2024/may")).unwrap().unwrap();
        assert_eq!(names(&may), [("a.jpg", false)]);
        assert_eq!(may.path, path_in(&zip, "2024/may"));

        assert!(read_folder(&path_in(&zip, "missing")).is_err());
        assert!(read_folder(&path_in(&zip, "readme.txt")).is_err());
        assert!(
            read_folder(&temp.path().join("nothing/here").to_string_lossy())
                .unwrap()
                .is_none()
        );
        assert!(read_folder(&temp.path().to_string_lossy())
            .unwrap()
            .is_none());

        let entry = read_entry(&path_in(&zip, "2024/may/a.jpg"))
            .unwrap()
            .unwrap();
        assert!(entry.is_file);
        assert_eq!(entry.ext.as_deref(), Some("jpg"));
        assert!(read_entry(&zip.to_string_lossy()).unwrap().is_none());

        let totals = FolderTotals {
            size: 5,
            file_count: 2,
            dir_count: 3,
        };
        assert_eq!(folder_totals(&zip.to_string_lossy()), Ok(Some(totals)));
        let may_totals = FolderTotals {
            size: 3,
            file_count: 1,
            dir_count: 0,
        };
        assert_eq!(
            folder_totals(&path_in(&zip, "2024/may")),
            Ok(Some(may_totals))
        );
        assert_eq!(folder_totals(&temp.path().to_string_lossy()), Ok(None));
    }

    #[test]
    fn opens_entries_and_archives_inside_archives() {
        let temp = tempfile::tempdir().unwrap();
        let inner_zip = temp.path().join("inner.zip");
        write_zip(&inner_zip, &[("deep/note.txt", b"deep note")]);
        let outer = temp.path().join("outer.zip");
        write_zip(
            &outer,
            &[
                ("docs/inner.zip", &fs::read(&inner_zip).unwrap()),
                ("a.txt", b"alpha"),
            ],
        );

        let opened = block_on(prepare_paths_for_opening(vec![path_in(&outer, "a.txt")]));
        let opened = opened.unwrap();
        assert_eq!(fs::read(&opened[0]).unwrap(), b"alpha");
        assert!(!opened[0].contains("outer.zip"));
        let again = block_on(prepare_paths_for_opening(vec![path_in(&outer, "a.txt")])).unwrap();
        assert_eq!(again, opened);
        // An app changed the copy: the entry is unpacked again.
        fs::write(&opened[0], b"edited by an app").unwrap();
        let fresh = block_on(prepare_paths_for_opening(vec![path_in(&outer, "a.txt")])).unwrap();
        assert_eq!(fs::read(&fresh[0]).unwrap(), b"alpha");
        // A file inside an unpacked folder changed: the folder is unpacked again.
        let folder = block_on(prepare_paths_for_opening(vec![path_in(&outer, "docs")])).unwrap();
        fs::write(Path::new(&folder[0]).join("inner.zip"), b"edited by an app").unwrap();
        let folder = block_on(prepare_paths_for_opening(vec![path_in(&outer, "docs")])).unwrap();
        assert_eq!(
            fs::read(Path::new(&folder[0]).join("inner.zip")).unwrap(),
            fs::read(&inner_zip).unwrap()
        );

        let nested = read_folder(&path_in(&outer, "docs/inner.zip"))
            .unwrap()
            .unwrap();
        assert_eq!(names(&nested), [("deep", true)]);
        assert_eq!(nested.archive.unwrap().read_only.as_deref(), Some("nested"));
        let deep = read_folder(&path_in(&outer, "docs/inner.zip/deep"))
            .unwrap()
            .unwrap();
        assert_eq!(
            deep.entries[0].path,
            path_in(&outer, "docs/inner.zip/deep/note.txt")
        );

        let note = read_entry(&path_in(&outer, "docs/inner.zip"))
            .unwrap()
            .unwrap();
        assert!(note.is_file);
    }

    #[test]
    fn grouping_drops_entries_inside_a_selected_folder() {
        let paths = [
            "/a.zip/x",
            "/a.zip/x/report.txt",
            "/a.zip/y/report.txt",
            "/a.zip/xy",
        ]
        .map(String::from);

        assert_eq!(
            group_by_folder(&paths),
            [vec!["/a.zip/x", "/a.zip/xy"], vec!["/a.zip/y/report.txt"]]
        );
        assert!(ensure_unique_names(&paths, Path::new("/")).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn names_of_two_folders_that_differ_in_case_do_not_go_to_a_share_together() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&share).unwrap();
        let paths = ["/a.zip/x/report.txt", "/a.zip/y/Report.txt"].map(String::from);

        assert!(ensure_unique_names(&paths, &temp.path().join("new")).is_ok());
        assert!(ensure_unique_names(&paths, &share.join("new")).is_err());
        // The extraction of one folder gives the second one a new name.
        let paths = ["/a.zip/x/report.txt", "/a.zip/x/Report.txt"].map(String::from);
        assert!(ensure_unique_names(&paths, &share).is_ok());
    }

    #[test]
    fn copies_selected_entries_out_with_conflicts() {
        let temp = tempfile::tempdir().unwrap();
        let zip = temp.path().join("a.zip");
        write_zip(
            &zip,
            &[
                ("sub/x.txt", b"x"),
                ("sub/folder/y.txt", b"y"),
                ("sub/skip.txt", b"s"),
            ],
        );
        let dest = temp.path().join("dest");
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("x.txt"), b"old").unwrap();
        let paths = vec![path_in(&zip, "sub/x.txt"), path_in(&zip, "sub/folder")];
        let sink = ProgressSink::detached();

        let conflicts = list_entry_conflicts(&paths, &dest, &sink).unwrap();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(
            normalize_path(&conflicts[0].source_path),
            path_in(&zip, "sub/x.txt")
        );

        let resolutions = crate::file_operations::path_resolution_from_entries(vec![
            crate::file_operations::PathResolution {
                destination_path: dest.join("x.txt").to_string_lossy().to_string(),
                resolution: "auto-rename".to_string(),
            },
        ]);
        extract_entries(&paths, &dest, Some(&resolutions), &sink).unwrap();
        assert_eq!(fs::read(dest.join("x.txt")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("x (2).txt")).unwrap(), b"x");
        assert_eq!(fs::read(dest.join("folder/y.txt")).unwrap(), b"y");
        assert!(!dest.join("skip.txt").exists());

        let mixed = vec![
            path_in(&zip, "sub/x.txt"),
            path_in(&zip, "sub/folder/y.txt"),
        ];
        assert!(locate_selection(&mixed).is_err());
    }

    #[test]
    fn hard_links_are_copied_out_without_their_target() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("links.tar");
        super::super::format_tests::write_raw_tar(
            &archive,
            &[
                ("a/file", tar::EntryType::Regular, None, b"data"),
                ("b/file", tar::EntryType::Link, Some("a/file"), b""),
            ],
        );
        let dest = temp.path().join("dest");
        fs::create_dir(&dest).unwrap();

        extract_entries(
            &[path_in(&archive, "b/file")],
            &dest,
            None,
            &ProgressSink::detached(),
        )
        .unwrap();
        assert_eq!(fs::read(dest.join("file")).unwrap(), b"data");
    }

    #[test]
    fn write_protected_archive_files_are_listed_read_only() {
        let temp = tempfile::tempdir().unwrap();
        let zip = temp.path().join("locked.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let mut permissions = fs::metadata(&zip).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&zip, permissions).unwrap();

        let top = read_folder(&zip.to_string_lossy()).unwrap().unwrap();
        assert_eq!(top.archive.unwrap().read_only.as_deref(), Some("file"));
    }

    #[test]
    fn encrypted_entries_are_not_unpacked_without_extract() {
        let temp = tempfile::tempdir().unwrap();
        let zip = temp.path().join("secret.zip");
        write_encrypted_zip(&zip, b"password");

        let top = read_folder(&zip.to_string_lossy()).unwrap().unwrap();
        assert_eq!(top.archive.unwrap().read_only.as_deref(), Some("encrypted"));
        let error =
            block_on(prepare_paths_for_opening(vec![path_in(&zip, "secret.txt")])).unwrap_err();
        assert_eq!(error, ARCHIVE_ERROR_ENCRYPTED);
    }

    #[test]
    fn listings_are_cached_per_archive_version() {
        let temp = tempfile::tempdir().unwrap();
        let zip = temp.path().join("a.zip");
        write_zip(&zip, &[("one.txt", b"1")]);
        let first = index_of(&zip).unwrap();
        assert!(Arc::ptr_eq(&first, &index_of(&zip).unwrap()));

        write_zip(&zip, &[("one.txt", b"1"), ("two.txt", b"22")]);
        crate::file_operations::tests::set_modified(
            &zip,
            SystemTime::now() + std::time::Duration::from_secs(5),
        );
        let second = index_of(&zip).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(second.children(Path::new("")).count(), 2);
    }

    fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }
}
