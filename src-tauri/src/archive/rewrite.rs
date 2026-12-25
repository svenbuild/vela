// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! Changes to an archive. Vela writes the changed archive into a temporary file next to it
//! and moves that over the original only when everything worked, so an error or a cancel
//! leaves the original untouched. Zip entries that stay are copied without compressing
//! them again; tar and 7z data is written again.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use crate::file_operations::{copy_stamp, CopyStamp, WrittenDrives};
use crate::smb_share::{self, HashedWriter, Original};
use crate::utils::{current_metadata, normalize_path, unique_path_where};

use super::block_io::BlockWriter;
use super::browse::{
    ensure_unique_names, extract_entries, group_by_folder, index_of, locate, locate_selection,
    session_folder, ArchiveIndex, Location,
};
use super::compress::{
    build_named_entries, sevenz_writer, tar_builder, write_entries, ArchiveBuilder,
};
use super::extract::{copy_with_periodic_cancel, get_entry_path, open_archive};
use super::extract_output::{path_key, safe_entry_path, ConflictResolutions};
use super::format::ArchiveFormat;
use super::jobs::{
    ProgressSink, ARCHIVE_ERROR_ENCRYPTED, ARCHIVE_ERROR_MOVE_INEXACT, ARCHIVE_ERROR_READ_ONLY,
};
use super::tar_archive::PlanKey;
use super::{sevenz_archive, tar_archive};

const ARCHIVE_CHANGED: &str = "The archive changed while Vela was writing it";
const TEMP_RANDOM_LENGTH: usize = 6;
/// A temporary file this old is no longer written by a running change.
const STALE_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Where an entry goes, see `Edit::new_path`.
pub(super) type NewPath<'a> = dyn Fn(&Path, bool) -> Result<Option<PathBuf>, String> + 'a;

/// Removes temporary files that a crash left from an earlier change of the same archive:
/// named for it, regular files, older than an hour and (on Unix) owned by this user.
fn remove_stale_temp_files(parent: &Path, prefix: &str) {
    let Ok(items) = fs::read_dir(parent) else {
        return;
    };
    for item in items.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        let is_named_for_archive = name
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == TEMP_RANDOM_LENGTH + 4 && rest.ends_with(".tmp"));
        // `DirEntry::metadata` does not follow links.
        let is_stale = is_named_for_archive
            && item.metadata().is_ok_and(|metadata| {
                metadata.is_file()
                    && is_own(&metadata)
                    && metadata
                        .modified()
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|age| age > STALE_TEMP_AGE)
            });
        if is_stale {
            let _ = fs::remove_file(item.path());
        }
    }
}

#[cfg(unix)]
fn is_own(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid has no preconditions and cannot fail.
    metadata.uid() == unsafe { libc::getuid() }
}

#[cfg(not(unix))]
fn is_own(_metadata: &fs::Metadata) -> bool {
    true
}

pub(super) enum Edit {
    Delete(Vec<PathBuf>),
    /// Like `Delete`, for entries that were extracted from the archive at `version`: fails
    /// when the archive changed since, or when an entry is a link or a special file, which the
    /// extraction did not reproduce as it is.
    MoveOut {
        paths: Vec<PathBuf>,
        version: PlanKey,
        extracted: Extracted,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    /// Files and folders from disk, added to `folder` with "Keep both" names.
    Add {
        folder: PathBuf,
        sources: Vec<PathBuf>,
    },
}

/// The files that were unpacked, and their drive.
#[derive(Default)]
pub(super) struct Extracted {
    files: HashMap<PathBuf, CopyStamp>,
    drives: WrittenDrives,
}

impl Extracted {
    /// Waits until the drive has the files, then checks that they are still as they were written.
    /// The archive may lose them only after that.
    fn check(&self, sink: &ProgressSink) -> Result<(), String> {
        let kept = |path: &Path, reason: &dyn std::fmt::Display| {
            format!("{}: {reason}. It was kept in the archive", path.display())
        };
        let Some(first) = self.files.keys().next() else {
            return Ok(());
        };
        let paths: Vec<PathBuf> = self.files.keys().cloned().collect();
        let unconfirmed = {
            let _scope = sink.cancel_scope();
            self.drives.sync(&paths)
        };
        sink.check_cancelled()?;
        let unconfirmed = unconfirmed.map_err(|error| kept(first, &error))?;
        if let Some((path, error)) = unconfirmed.iter().next() {
            return Err(kept(path, error));
        }
        for (path, stamp) in &self.files {
            let found = copy_stamp(path).map_err(|error| kept(path, &error))?;
            if found != *stamp {
                return Err(kept(path, &"it changed after it was unpacked"));
            }
        }
        sink.check_cancelled()
    }
}

fn is_within(path: &Path, folder: &Path) -> bool {
    path_key(path).starts_with(path_key(folder))
}

impl Edit {
    fn check_extracted(&self, sink: &ProgressSink) -> Result<(), String> {
        match self {
            Edit::MoveOut { extracted, .. } => extracted.check(sink),
            _ => Ok(()),
        }
    }

    /// Where an entry goes; `None` when it is removed. `exact` says whether an extraction
    /// reproduces the entry as it is (files and folders, not links or special files).
    fn new_path(&self, path: &Path, exact: bool) -> Result<Option<PathBuf>, String> {
        Ok(match self {
            Edit::Delete(removed) | Edit::MoveOut { paths: removed, .. } => {
                let is_removed = removed.iter().any(|folder| is_within(path, folder));
                if is_removed && !exact && matches!(self, Edit::MoveOut { .. }) {
                    return Err(ARCHIVE_ERROR_MOVE_INEXACT.to_string());
                }
                (!is_removed).then(|| path.to_path_buf())
            }
            Edit::Rename { from, to } if is_within(path, from) => {
                let rest: PathBuf = path.components().skip(from.components().count()).collect();
                // Joining an empty path would add a trailing `/` and turn a file into a folder.
                Some(if rest.as_os_str().is_empty() {
                    to.clone()
                } else {
                    to.join(rest)
                })
            }
            _ => Some(path.to_path_buf()),
        })
    }

    /// Fails when an entry to change is missing or a new name is taken.
    fn check(&self, index: &ArchiveIndex) -> Result<(), String> {
        let missing = |path: &PathBuf| {
            index
                .get(path)
                .is_none()
                .then(|| format!("{} is not in the archive", path.display()))
        };
        match self {
            Edit::Delete(paths) | Edit::MoveOut { paths, .. } => {
                paths.iter().find_map(missing).map_or(Ok(()), Err)
            }
            Edit::Rename { from, to } => {
                if let Some(error) = missing(from) {
                    return Err(error);
                }
                if path_key(from) != path_key(to) && index.get(to).is_some() {
                    return Err(format!("{} already exists", to.display()));
                }
                safe_entry_path(to).map(|_| ())
            }
            Edit::Add { folder, .. } => match index.get(folder) {
                Some(entry) if !entry.is_dir => {
                    Err(format!("{} is not a folder", folder.display()))
                }
                None if !folder.as_os_str().is_empty() => {
                    Err(format!("{} is not in the archive", folder.display()))
                }
                _ => Ok(()),
            },
        }
    }
}

/// `name` as the single new name of an entry in `folder`.
pub fn renamed_path(inner: &Path, name: &str) -> Result<PathBuf, String> {
    let mut components = Path::new(name).components();
    if name.contains(['/', '\\'])
        || !matches!(
            (components.next(), components.next()),
            (Some(Component::Normal(_)), None)
        )
    {
        return Err(format!("Invalid name: {}", name));
    }
    Ok(inner.with_file_name(name))
}

/// The sources with their entry names in `folder`, "name (2).ext" when a name is taken.
fn named_sources(
    index: &ArchiveIndex,
    folder: &Path,
    sources: &[PathBuf],
) -> Result<Vec<(PathBuf, String)>, String> {
    let mut taken: HashSet<PathBuf> = index
        .children(folder)
        .map(|entry| path_key(&entry.path).into_owned())
        .collect();
    let mut named = Vec::with_capacity(sources.len());
    for given in sources {
        let source = dunce::canonicalize(given)
            .map_err(|error| format!("Failed to resolve path: {}", error))?;
        // A link keeps its own name, like in Compress.
        let name = given
            .file_name()
            .or_else(|| source.file_name())
            .ok_or("Invalid file name")?
            .to_string_lossy()
            .to_string();
        let path = unique_path_where(&folder.join(&name), 2, &name, None, None, |candidate| {
            taken.contains(&*path_key(candidate))
        });
        taken.insert(path_key(&path).into_owned());
        named.push((source, normalize_path(&path.to_string_lossy())));
    }
    Ok(named)
}

/// One change at a time, so two changes never start from the same original.
static CHANGES: Mutex<()> = Mutex::new(());

/// The real path of the archive file, the same form for every check (on Windows also without
/// short 8.3 names).
fn resolve_archive(file: &Path) -> Result<PathBuf, String> {
    dunce::canonicalize(file).map_err(|error| {
        smb_share::explain_missing(file)
            .unwrap_or_else(|| format!("Failed to resolve archive: {}", error))
    })
}

/// The state of the archive file that `Edit::MoveOut` compares under the rewrite lock.
fn version_of(file: &Path) -> Result<PlanKey, String> {
    PlanKey::of(&resolve_archive(file)?).ok_or_else(|| "Failed to read archive".to_string())
}

/// Applies `edit` to the archive of `location`.
/// Returns the entry paths of added items.
pub(super) fn rewrite(
    location: &Location,
    edit: &Edit,
    sink: &ProgressSink,
) -> Result<Vec<String>, String> {
    match location.read_only_reason() {
        Some("encrypted") => return Err(ARCHIVE_ERROR_ENCRYPTED.to_string()),
        Some(_) => return Err(ARCHIVE_ERROR_READ_ONLY.to_string()),
        None => {}
    }
    let _guard = CHANGES.lock().unwrap_or_else(|error| error.into_inner());
    let archive = resolve_archive(&location.file)?;
    let metadata =
        current_metadata(&archive).map_err(|error| format!("Failed to read archive: {}", error))?;
    // A file marked read-only stays as it is (on Windows it could not be replaced anyway).
    if metadata.permissions().readonly() {
        return Err(ARCHIVE_ERROR_READ_ONLY.to_string());
    }
    let original = smb_share::is_smb_share(&archive)
        .then(|| Original::version(&archive))
        .transpose()
        .map_err(|error| format!("Failed to read archive: {}", error))?;
    let before = PlanKey::of(&archive);
    if let Edit::MoveOut { version, .. } = edit {
        if before.as_ref() != Some(version) {
            return Err(ARCHIVE_CHANGED.to_string());
        }
    }
    let index = index_of(&archive)?;
    edit.check(&index)?;
    // Listed before the temporary file exists, so adding the archive's own folder never
    // adds the new archive to itself.
    let named = match edit {
        Edit::Add { folder, sources } => named_sources(&index, folder, sources)?,
        _ => Vec::new(),
    };
    let added = build_named_entries(&named)?;

    let parent = archive.parent().ok_or("Invalid archive path")?;
    let file_name = archive.file_name().ok_or("Invalid archive path")?;
    // Room for the additions, as a share has to take the temporary name and the one of the original.
    let file_name = if original.is_some() {
        smb_share::shortened(file_name)
    } else {
        file_name.to_string_lossy().into_owned()
    };
    let prefix = format!(".vela-{}-", file_name);
    remove_stale_temp_files(parent, &prefix);
    let new_temp_file = |folder: &Path| {
        tempfile::Builder::new()
            .prefix(&prefix)
            .rand_bytes(TEMP_RANDOM_LENGTH)
            .suffix(".tmp")
            .tempfile_in(folder)
            .map_err(|error| format!("Failed to create temporary file: {}", error))
    };
    // For a share the new archive is built here, so its copy there can be compared with it.
    let temp = if original.is_some() {
        new_temp_file(&session_folder()?)?
    } else {
        new_temp_file(parent)?
    };
    let file = temp
        .as_file()
        .try_clone()
        .map_err(|error| format!("Failed to create temporary file: {}", error))?;
    let new_path = |path: &Path, exact: bool| edit.new_path(path, exact);

    let mut builder: Box<dyn ArchiveBuilder> = match index.format {
        ArchiveFormat::Zip => {
            let mut writer = zip::ZipWriter::new(BlockWriter::new(file));
            copy_zip(
                &archive,
                &mut writer,
                index.encoding.as_deref(),
                &new_path,
                sink,
            )?;
            Box::new(writer)
        }
        ArchiveFormat::SevenZip => {
            let mut writer = sevenz_writer(file)?;
            sevenz_archive::copy_into(&archive, &mut writer, &new_path, sink)?;
            Box::new(writer)
        }
        ArchiveFormat::Rar => return Err(ARCHIVE_ERROR_READ_ONLY.to_string()),
        tar_format => {
            let mut builder = tar_builder(file, tar_format)?;
            tar_archive::copy_into(&archive, tar_format, &mut builder, &new_path, sink)?;
            Box::new(builder)
        }
    };
    write_entries(builder.as_mut(), added, Some(sink))
        .and_then(|()| builder.finish())
        .map_err(|error| {
            sink.check_cancelled()
                .err()
                .unwrap_or_else(|| format!("Failed to write archive: {}", error))
        })?;
    sink.check_cancelled()?;

    let added_names = named.into_iter().map(|(_, name)| name).collect();
    if let Some(original) = original {
        let (uploaded, size) = upload(temp.path(), new_temp_file(parent)?, &metadata, sink)?;
        edit.check_extracted(sink)?;
        let _turn = smb_share::one_at_a_time();
        sink.check_cancelled()?;
        if !original.is_at(&archive).unwrap_or(false) {
            return Err(ARCHIVE_CHANGED.to_string());
        }
        if let Some(kept) = smb_share::replace_file(&uploaded, size, &archive, original)? {
            sink.notice(kept);
        }
        return Ok(added_names);
    }

    edit.check_extracted(sink)?;
    if current_metadata(&archive).is_err() || PlanKey::of(&archive) != before {
        return Err(ARCHIVE_CHANGED.to_string());
    }
    // Through the open handle, so a path swapped for a link is never followed.
    temp.as_file()
        .set_permissions(metadata.permissions())
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|error| format!("Failed to write archive: {}", error))?;
    temp.persist(&archive)
        .map_err(|error| format!("Failed to replace archive: {}", error.error))?;
    Ok(added_names)
}

/// Copies the finished archive `built` into `temp` on a share and checks that it arrived there.
/// Returns its place and size.
fn upload(
    built: &Path,
    temp: tempfile::NamedTempFile,
    original: &fs::Metadata,
    sink: &ProgressSink,
) -> Result<(tempfile::TempPath, u64), String> {
    let write_error = |error| format!("Failed to write archive: {}", error);
    let (file, path) = temp.into_parts();
    let mut writer = HashedWriter::new(&file);
    let mut source = fs::File::open(built).map_err(write_error)?;
    let size = source.metadata().map_err(write_error)?.len();
    copy_with_periodic_cancel(&mut source, &mut writer, Some(sink))?;
    let written = writer.finish();
    if written.size != size {
        return Err("Failed to write archive: its local copy was cut".to_string());
    }
    smb_share::keep_permissions(&file, original.permissions()).map_err(write_error)?;
    drop(file);
    smb_share::check_arrived(&path, &written, Some(sink))?;
    Ok((path, size))
}

fn not_in_archive(path: &str) -> String {
    smb_share::explain_missing(Path::new(path))
        .unwrap_or_else(|| format!("Not inside an archive: {}", path))
}

/// Adds files and folders from disk to the archive folder `folder`. Returns the folder.
pub fn add(folder: &str, sources: &[String], sink: &ProgressSink) -> Result<String, String> {
    let (location, _) = add_sources(folder, sources, sink)?;
    Ok(location.path_of(&location.inner))
}

fn add_sources(
    folder: &str,
    sources: &[String],
    sink: &ProgressSink,
) -> Result<(Location, Vec<String>), String> {
    let location = locate(folder, true)?.ok_or_else(|| not_in_archive(folder))?;
    let edit = Edit::Add {
        folder: location.inner.clone(),
        sources: sources
            .iter()
            .map(|path| PathBuf::from(normalize_path(path)))
            .collect(),
    };
    let added = rewrite(&location, &edit, sink)?;
    Ok((location, added))
}

/// Removes entries, once per archive folder. Returns the folder of the first entry.
pub fn delete(paths: &[String], sink: &ProgressSink) -> Result<String, String> {
    let mut first_folder = None;
    for group in group_by_folder(paths) {
        let (location, selection) = locate_selection(&group)?;
        rewrite(&location, &Edit::Delete(selection.items), sink)?;
        first_folder.get_or_insert(location.path_of(&selection.parent));
    }
    first_folder.ok_or_else(|| "No items selected".to_string())
}

/// Extracts entries into `destination`, then removes them from the archive when `remove` is
/// set (no item was skipped), once per archive folder. The removal fails when the archive
/// changed after the extraction. Returns the destination.
pub fn move_out(
    paths: &[String],
    destination: &Path,
    conflict_resolutions: Option<&ConflictResolutions>,
    remove: bool,
    sink: &ProgressSink,
) -> Result<String, String> {
    ensure_unique_names(paths, destination)?;
    for group in group_by_folder(paths) {
        move_folder_out(&group, destination, conflict_resolutions, remove, sink)?;
    }
    Ok(normalize_path(&destination.to_string_lossy()))
}

#[cfg(test)]
thread_local! {
    /// What another program does with an unpacked file before the archive is changed.
    static AFTER_UNPACKING: std::cell::RefCell<Option<(&'static str, PathBuf)>> =
        const { std::cell::RefCell::new(None) };
}

fn move_folder_out(
    paths: &[String],
    destination: &Path,
    conflict_resolutions: Option<&ConflictResolutions>,
    remove: bool,
    sink: &ProgressSink,
) -> Result<(), String> {
    let (location, selection) = locate_selection(paths)?;
    let version = version_of(&location.file)?;
    let mut extracted = Extracted::default();
    if remove {
        // The destination itself may not be there yet.
        let folder = destination.ancestors().find(|folder| folder.is_dir());
        extracted
            .drives
            .add(folder.unwrap_or(destination))
            .map_err(|error| format!("{}: {}", destination.display(), error))?;
        sink.note_written_files();
    }
    let unpacked = extract_entries(paths, destination, conflict_resolutions, sink);
    extracted.files = sink.take_written_files();
    unpacked?;
    // A folder below the destination can be another drive.
    let folders: HashSet<&Path> = extracted
        .files
        .keys()
        .filter_map(|path| path.parent())
        .collect();
    for folder in folders {
        extracted
            .drives
            .add(folder)
            .map_err(|error| format!("{}: {}", folder.display(), error))?;
    }
    #[cfg(test)]
    match AFTER_UNPACKING.take() {
        // The same size, as after an edit that only the time tells.
        Some(("edited", path)) => fs::write(path, "x").unwrap(),
        Some(("removed", path)) => fs::remove_file(path).unwrap(),
        _ => {}
    }
    if remove {
        let edit = Edit::MoveOut {
            paths: selection.items,
            version,
            extracted,
        };
        rewrite(&location, &edit, sink)?;
    }
    Ok(())
}

/// Gives the entry at `path` the name `new_name`. Returns its new path.
pub fn rename(path: &str, new_name: &str, sink: &ProgressSink) -> Result<String, String> {
    let location = locate(path, false)?.ok_or_else(|| not_in_archive(path))?;
    let to = renamed_path(&location.inner, new_name)?;
    let edit = Edit::Rename {
        from: location.inner.clone(),
        to: to.clone(),
    };
    rewrite(&location, &edit, sink)?;
    Ok(location.path_of(&to))
}

/// Adds an empty folder or file named `name` to the archive folder `folder`. Returns its
/// path, "name (2)" when the name is taken.
pub fn new_item(
    folder: &str,
    name: &str,
    is_directory: bool,
    sink: &ProgressSink,
) -> Result<String, String> {
    let item_path = renamed_path(Path::new("item"), name)?;
    let staging = tempfile::tempdir()
        .map_err(|error| format!("Failed to create temporary folder: {}", error))?;
    let item = staging.path().join(item_path);
    let created = if is_directory {
        fs::create_dir(&item)
    } else {
        fs::File::create(&item).map(|_| ())
    };
    created.map_err(|error| format!("Failed to create item: {}", error))?;
    let (location, added) = add_sources(folder, &[item.to_string_lossy().to_string()], sink)?;
    let name = added.first().ok_or("Failed to create item")?;
    Ok(location.path_of(Path::new(name)))
}

/// Whether the file starts with a zip entry or an empty zip's end record.
fn starts_like_zip(archive: &Path) -> Result<bool, String> {
    let mut start = [0u8; 4];
    fs::File::open(archive)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut start))
        .map_err(|error| format!("Failed to read archive: {}", error))?;
    Ok(start == *b"PK\x03\x04" || start == *b"PK\x05\x06")
}

/// Copies the zip entries that stay without unpacking them.
fn copy_zip(
    archive: &Path,
    writer: &mut zip::ZipWriter<BlockWriter>,
    encoding: Option<&str>,
    new_path: &NewPath,
    sink: &ProgressSink,
) -> Result<(), String> {
    let mut source = open_archive(archive)?;
    // Self-extracting zips have a program in front, which a rewrite would drop. Some store
    // offsets from the file start, so the reader reports no offset: check the first bytes.
    // Duplicate names would collapse into one entry.
    if source.offset() > 0 || !starts_like_zip(archive)? || source.has_duplicate_names() {
        return Err(ARCHIVE_ERROR_READ_ONLY.to_string());
    }
    writer
        .set_raw_comment(source.comment().into())
        .map_err(|error| format!("Failed to write zip comment: {}", error))?;
    let count = source.len().max(1);
    for archive_index in 0..source.len() {
        sink.check_cancelled()?;
        let entry = source
            .by_index_raw(archive_index)
            .map_err(|error| format!("Failed to read zip entry: {}", error))?;
        let path = get_entry_path(&entry, encoding)?;
        // Only plain files and folders are extracted as they are; the unix mode may also
        // mark a link, a FIFO or a device.
        let exact = !entry.is_symlink()
            && entry
                .unix_mode()
                .is_none_or(|mode| matches!(mode & 0o170000, 0 | 0o040000 | 0o100000));
        let Some(target_path) = new_path(&path, exact)? else {
            continue;
        };
        sink.report(
            (archive_index * 100 / count) as u32,
            normalize_path(&target_path.to_string_lossy()),
        );
        let copied = if target_path == path {
            writer.raw_copy_file(entry)
        } else {
            let mut name = normalize_path(&target_path.to_string_lossy());
            if entry.is_dir() {
                name.push('/');
            }
            writer.raw_copy_file_rename(entry, name)
        };
        copied.map_err(|error| format!("Failed to write zip entry: {}", error))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::browse::read_folder;
    use super::super::extract::tests::{list_files, owned};
    use super::*;
    use std::io::Write;

    fn sink() -> ProgressSink {
        ProgressSink::for_test().0
    }

    fn located(archive: &Path, inner: &str) -> Location {
        let path = format!("{}/{}", normalize_path(&archive.to_string_lossy()), inner);
        locate(path.trim_end_matches('/'), true).unwrap().unwrap()
    }

    /// Every item of the archive with its text, folders as `<folder>`.
    fn contents(archive: &Path) -> Vec<(String, String)> {
        let unpacked = tempfile::tempdir().unwrap();
        super::super::extract::extract_archive_to_directory_with_options(
            archive,
            unpacked.path(),
            super::super::extract::ExtractOptions {
                password: None,
                encoding: None,
                root_folder: super::super::extract::RootFolder::Keep,
                conflict_resolutions: None,
                sink: None,
            },
        )
        .unwrap();
        list_files(unpacked.path())
    }

    /// An archive of each writable format with `a.txt`, `docs/b.txt` and `docs/c/d.txt`.
    fn archives(folder: &Path) -> Vec<PathBuf> {
        let source = folder.join("source");
        fs::create_dir_all(source.join("docs/c")).unwrap();
        fs::write(source.join("a.txt"), "a").unwrap();
        fs::write(source.join("docs/b.txt"), "b").unwrap();
        fs::write(source.join("docs/c/d.txt"), "d").unwrap();
        [
            ".zip", ".7z", ".tar", ".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2",
        ]
        .iter()
        .map(|suffix| {
            let path = folder.join(format!("test{}", suffix));
            let format = ArchiveFormat::from_file_name(&path.to_string_lossy()).unwrap();
            super::super::compress::create_archive_from_sources_with_sink(
                &[source.join("a.txt"), source.join("docs")],
                &path,
                format,
                None,
            )
            .unwrap()
        })
        .collect()
    }

    #[cfg(unix)]
    #[test]
    fn archives_on_a_share_are_changed_and_leave_nothing_behind() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&share).unwrap();
        let extra = temp.path().join("extra.txt");
        fs::write(&extra, "extra").unwrap();
        let archives = archives(&share);
        fs::remove_dir_all(share.join("source")).unwrap();
        let items_on_share = || fs::read_dir(&share).unwrap().count();
        for (number, archive) in archives.iter().enumerate() {
            let root = normalize_path(&archive.to_string_lossy());
            let original = fs::read(archive).unwrap();

            let (cancelled, cancel) = ProgressSink::for_test();
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            let sources = [extra.to_string_lossy().to_string()];
            assert!(add(&root, &sources, &cancelled).is_err());
            assert!(fs::read(archive).unwrap() == original);
            assert_eq!(items_on_share(), archives.len());

            add(&root, &sources, &sink()).unwrap();
            rename(&format!("{root}/a.txt"), "z.txt", &sink()).unwrap();
            delete(&[format!("{root}/docs/c")], &sink()).unwrap();
            let out = share.join(format!("out{number}"));
            move_out(&[format!("{root}/docs")], &out, None, true, &sink()).unwrap();

            assert_eq!(
                list_files(&out),
                owned(&[("docs", "<folder>"), ("docs/b.txt", "b")])
            );
            fs::remove_dir_all(&out).unwrap();
            assert_eq!(
                contents(archive),
                owned(&[("extra.txt", "extra"), ("z.txt", "a")]),
                "{root}"
            );
            assert_eq!(items_on_share(), archives.len());
        }

        // Vela ended while the archive was replaced.
        let archive = &archives[0];
        fs::rename(archive, archive.with_extension("zip.vela-replaced")).unwrap();
        let entry = format!("{}/z.txt", normalize_path(&archive.to_string_lossy()));
        for error in [
            rename(&entry, "y.txt", &sink()),
            move_out(&[entry.clone()], &share.join("out"), None, true, &sink()),
        ] {
            let error = error.unwrap_err();
            assert!(error.ends_with(".zip.vela-replaced"), "{error}");
        }
    }

    #[test]
    fn every_change_works_in_every_writable_format() {
        let temp = tempfile::tempdir().unwrap();
        let new_file = temp.path().join("new.txt");
        fs::write(&new_file, "new").unwrap();
        let new_folder = temp.path().join("docs");
        fs::create_dir_all(new_folder.join("inner")).unwrap();
        fs::write(new_folder.join("inner/e.txt"), "e").unwrap();

        for archive in archives(temp.path()) {
            let name = archive.display().to_string();
            let edit = Edit::Rename {
                from: PathBuf::from("docs/c"),
                to: PathBuf::from("docs/renamed"),
            };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
            assert_eq!(
                contents(&archive),
                owned(&[
                    ("a.txt", "a"),
                    ("docs", "<folder>"),
                    ("docs/b.txt", "b"),
                    ("docs/renamed", "<folder>"),
                    ("docs/renamed/d.txt", "d"),
                ]),
                "{name}"
            );

            let edit = Edit::Delete(vec![PathBuf::from("docs/b.txt")]);
            rewrite(&located(&archive, "docs"), &edit, &sink()).unwrap();

            let edit = Edit::Add {
                folder: PathBuf::new(),
                sources: vec![new_file.clone(), new_folder.clone(), new_file.clone()],
            };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
            assert_eq!(
                contents(&archive),
                owned(&[
                    ("a.txt", "a"),
                    ("docs", "<folder>"),
                    ("docs (2)", "<folder>"),
                    ("docs (2)/inner", "<folder>"),
                    ("docs (2)/inner/e.txt", "e"),
                    ("docs/renamed", "<folder>"),
                    ("docs/renamed/d.txt", "d"),
                    ("new (2).txt", "new"),
                    ("new.txt", "new"),
                ]),
                "{name}"
            );
            let listed = read_folder(&archive.to_string_lossy()).unwrap().unwrap();
            assert_eq!(listed.entries.len(), 5, "{name}");
        }
    }

    #[test]
    fn a_failed_or_cancelled_change_leaves_the_original_untouched() {
        let temp = tempfile::tempdir().unwrap();
        for archive in archives(temp.path()) {
            let original = fs::read(&archive).unwrap();
            let location = located(&archive, "");

            let taken = Edit::Rename {
                from: PathBuf::from("a.txt"),
                to: PathBuf::from("docs"),
            };
            assert!(rewrite(&location, &taken, &sink()).is_err());
            let missing = Edit::Delete(vec![PathBuf::from("missing.txt")]);
            assert!(rewrite(&location, &missing, &sink()).is_err());
            let unreadable = Edit::Add {
                folder: PathBuf::new(),
                sources: vec![temp.path().join("does-not-exist")],
            };
            assert!(rewrite(&location, &unreadable, &sink()).is_err());

            let (cancelled, cancel) = ProgressSink::for_test();
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            let edit = Edit::Delete(vec![PathBuf::from("a.txt")]);
            assert_eq!(
                rewrite(&location, &edit, &cancelled).unwrap_err(),
                super::super::jobs::ARCHIVE_JOB_CANCELLED
            );

            assert_eq!(
                fs::read(&archive).unwrap(),
                original,
                "{}",
                archive.display()
            );
            let leftovers: Vec<_> = fs::read_dir(temp.path())
                .unwrap()
                .flatten()
                .filter(|item| item.file_name().to_string_lossy().starts_with(".vela-"))
                .collect();
            assert!(leftovers.is_empty());
        }
    }

    #[test]
    fn zip_entries_that_stay_are_not_compressed_again() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("raw.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        writer.start_file("keep.txt", stored).unwrap();
        writer.write_all(b"stored data").unwrap();
        writer.start_file("gone.txt", stored).unwrap();
        writer.write_all(b"x").unwrap();
        writer.add_directory("folder/", stored).unwrap();
        writer.finish().unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("gone.txt")]);
        rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        for (from, to) in [("keep.txt", "kept.txt"), ("folder", "renamed")] {
            let edit = Edit::Rename {
                from: from.into(),
                to: to.into(),
            };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        }

        let mut zip = open_archive(&archive).unwrap();
        let names: Vec<String> = zip
            .file_names()
            .map(|name| name.unwrap().to_string())
            .collect();
        assert_eq!(names, ["kept.txt", "renamed/"]);
        assert_eq!(
            zip.by_index_raw(0).unwrap().compression(),
            zip::CompressionMethod::Stored
        );
    }

    #[test]
    fn read_only_archives_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("secret.zip");
        super::super::browse::tests::write_encrypted_zip(&archive, b"password");
        let original = fs::read(&archive).unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("secret.txt")]);
        let error = rewrite(&located(&archive, ""), &edit, &sink()).unwrap_err();
        assert_eq!(error, ARCHIVE_ERROR_ENCRYPTED);
        assert_eq!(fs::read(&archive).unwrap(), original);
    }

    #[test]
    fn new_names_must_be_one_plain_name() {
        let inner = Path::new("docs/a.txt");
        assert_eq!(
            renamed_path(inner, "b.txt").unwrap(),
            Path::new("docs/b.txt")
        );
        for name in ["", ".", "..", "x/y", "x\\y"] {
            assert!(renamed_path(inner, name).is_err(), "{name}");
        }
    }

    #[test]
    fn utf8_names_stay_readable_in_legacy_encoded_zips() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("legacy.zip");
        super::super::browse::tests::write_zip(&archive, &[("ab.txt", b"a")]);
        // "ab" becomes the Shift-JIS bytes of "あ", without the UTF-8 flag.
        let mut bytes = fs::read(&archive).unwrap();
        let starts: Vec<usize> = (0..bytes.len() - 5)
            .filter(|&at| &bytes[at..at + 6] == b"ab.txt")
            .collect();
        for start in starts {
            bytes[start..start + 2].copy_from_slice(&[0x82, 0xa0]);
        }
        fs::write(&archive, bytes).unwrap();
        let source = temp.path().join("Übersicht.txt");
        fs::write(&source, "u").unwrap();

        let edit = Edit::Add {
            folder: PathBuf::new(),
            sources: vec![source],
        };
        rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        let listed = read_folder(&archive.to_string_lossy()).unwrap().unwrap();
        let mut names: Vec<String> = listed
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        names.sort();
        assert_eq!(names, ["Übersicht.txt", "あ.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn added_links_keep_their_own_name() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("links.zip");
        super::super::browse::tests::write_zip(&archive, &[("a.txt", b"a")]);
        fs::write(temp.path().join("target.txt"), "t").unwrap();
        std::os::unix::fs::symlink(temp.path().join("target.txt"), temp.path().join("link.txt"))
            .unwrap();

        let edit = Edit::Add {
            folder: PathBuf::new(),
            sources: vec![temp.path().join("link.txt")],
        };
        rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        assert_eq!(
            contents(&archive),
            owned(&[("a.txt", "a"), ("link.txt", "t")])
        );
    }

    #[test]
    fn zip_comments_stay_and_programs_in_front_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        writer.set_comment("kept").unwrap();
        writer
            .start_file("a.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"a").unwrap();
        writer
            .start_file("b.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"b").unwrap();
        writer.finish().unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("b.txt")]);
        rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        assert_eq!(open_archive(&archive).unwrap().comment(), b"kept");

        let program = temp.path().join("setup.zip");
        let mut bytes = b"MZ program in front".to_vec();
        bytes.extend(fs::read(&archive).unwrap());
        fs::write(&program, &bytes).unwrap();
        let edit = Edit::Delete(vec![PathBuf::from("a.txt")]);
        let error = rewrite(&located(&program, ""), &edit, &sink()).unwrap_err();
        assert_eq!(error, ARCHIVE_ERROR_READ_ONLY);
        assert_eq!(fs::read(&program).unwrap(), bytes);
    }

    #[test]
    fn moving_out_never_removes_links() {
        let temp = tempfile::tempdir().unwrap();
        let zip_path = temp.path().join("links.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("docs/a.txt", options).unwrap();
        writer.write_all(b"a").unwrap();
        writer.add_symlink("docs/link", "a.txt", options).unwrap();
        writer.finish().unwrap();
        let tar_path = temp.path().join("links.tar");
        super::super::format_tests::write_raw_tar(
            &tar_path,
            &[
                ("docs/a.txt", tar::EntryType::Regular, None, b"a"),
                ("docs/pipe", tar::EntryType::Fifo, None, b""),
            ],
        );

        let fifo_zip = temp.path().join("fifo.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&fifo_zip).unwrap());
        writer.start_file("docs/a.txt", options).unwrap();
        writer.write_all(b"a").unwrap();
        // Made on Unix, as the zip writer would mark it a DOS entry on Windows (whose unix
        // mode then reads as a plain file).
        let fifo_mode = options
            .system(zip::System::Unix)
            .external_attributes(0o010644 << 16);
        writer.start_file("docs/pipe", fifo_mode).unwrap();
        writer.finish().unwrap();

        for archive in [zip_path, tar_path, fifo_zip] {
            let original = fs::read(&archive).unwrap();
            let version = || version_of(&archive).unwrap();
            let edit = Edit::MoveOut {
                paths: vec![PathBuf::from("docs")],
                version: version(),
                extracted: Extracted::default(),
            };
            let error = rewrite(&located(&archive, ""), &edit, &sink()).unwrap_err();
            assert_eq!(error, ARCHIVE_ERROR_MOVE_INEXACT, "{}", archive.display());
            assert_eq!(fs::read(&archive).unwrap(), original);

            let edit = Edit::MoveOut {
                paths: vec![PathBuf::from("docs/a.txt")],
                version: version(),
                extracted: Extracted::default(),
            };
            rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
            assert!(index_of(&archive)
                .unwrap()
                .get(Path::new("docs/a.txt"))
                .is_none());
        }
    }

    /// The version is taken from the resolved path, like the check under the lock (on Windows
    /// a temp path can hold a short 8.3 name, here a link stands in for it).
    #[cfg(unix)]
    #[test]
    fn moving_out_works_through_a_path_that_resolves_elsewhere() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("real")).unwrap();
        std::os::unix::fs::symlink(temp.path().join("real"), temp.path().join("link")).unwrap();
        let archive = temp.path().join("link/a.zip");
        super::super::browse::tests::write_zip(&archive, &[("a.txt", b"a"), ("b.txt", b"b")]);

        let dest = temp.path().join("dest");
        fs::create_dir(&dest).unwrap();
        let path = format!("{}/a.txt", normalize_path(&archive.to_string_lossy()));
        move_out(&[path], &dest, None, true, &sink()).unwrap();
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"a");
        assert!(index_of(&archive)
            .unwrap()
            .get(Path::new("a.txt"))
            .is_none());
    }

    #[test]
    fn entries_of_several_archive_folders_move_out_and_delete_together() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        super::super::browse::tests::write_zip(
            &archive,
            &[
                ("x/report.txt", b"1"),
                ("y/report.pdf", b"2"),
                ("x/keep.txt", b"k"),
                ("y/gone.txt", b"g"),
                ("z/gone.txt", b"g"),
            ],
        );
        let inner = |name: &str| format!("{}/{}", normalize_path(&archive.to_string_lossy()), name);
        let dest = temp.path().join("dest");
        fs::create_dir(&dest).unwrap();

        move_out(
            &[inner("x/report.txt"), inner("y/report.pdf")],
            &dest,
            None,
            true,
            &sink(),
        )
        .unwrap();
        delete(&[inner("y/gone.txt"), inner("z/gone.txt")], &sink()).unwrap();

        assert_eq!(fs::read(dest.join("report.txt")).unwrap(), b"1");
        assert_eq!(fs::read(dest.join("report.pdf")).unwrap(), b"2");
        let files: Vec<String> = contents(&archive)
            .into_iter()
            .filter(|(_, text)| text != "<folder>")
            .map(|(name, _)| name)
            .collect();
        assert_eq!(files, ["x/keep.txt"]);
    }

    #[test]
    fn moving_out_two_entries_with_the_same_name_changes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        super::super::browse::tests::write_zip(
            &archive,
            &[("x/report.txt", b"1"), ("y/report.txt", b"2")],
        );
        let inner = |name: &str| format!("{}/{}", normalize_path(&archive.to_string_lossy()), name);
        let dest = temp.path().join("dest");
        fs::create_dir(&dest).unwrap();

        let result = move_out(
            &[inner("x/report.txt"), inner("y/report.txt")],
            &dest,
            None,
            true,
            &sink(),
        );

        assert_eq!(
            result.unwrap_err(),
            super::super::jobs::ARCHIVE_ERROR_SAME_NAME_SELECTED
        );
        assert!(!dest.join("report.txt").exists());
        assert_eq!(contents(&archive).len(), 4);
    }

    /// What can happen between the unpacking and the change of the archive.
    #[test]
    fn an_archive_keeps_entries_whose_unpacked_files_changed_or_are_gone() {
        for change in ["edited", "removed", "none"] {
            let temp = tempfile::tempdir().unwrap();
            let archive = temp.path().join("a.zip");
            super::super::browse::tests::write_zip(&archive, &[("a.txt", b"a"), ("b.txt", b"b")]);
            let dest = temp.path().join("dest");
            fs::create_dir(&dest).unwrap();
            AFTER_UNPACKING.set(Some((change, dest.join("a.txt"))));
            let path = format!("{}/a.txt", normalize_path(&archive.to_string_lossy()));

            let result = move_out(&[path], &dest, None, true, &sink());

            let names: Vec<_> = contents(&archive)
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            if change == "none" {
                result.unwrap();
                assert_eq!(names, ["b.txt"]);
            } else {
                let error = result.unwrap_err();
                assert!(error.contains("kept in the archive"), "{error}");
                assert_eq!(names, ["a.txt", "b.txt"], "{change}");
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_archive_keeps_an_entry_that_the_drive_did_not_take() {
        use crate::file_operations::{CLOSE_ERROR, SYNC_ERROR};

        for hook in [&CLOSE_ERROR, &SYNC_ERROR] {
            let temp = tempfile::tempdir().unwrap();
            let archive = temp.path().join("a.zip");
            super::super::browse::tests::write_zip(&archive, &[("a.txt", b"a"), ("b.txt", b"b")]);
            let dest = temp.path().join("dest");
            fs::create_dir(&dest).unwrap();
            let path = format!("{}/a.txt", normalize_path(&archive.to_string_lossy()));

            hook.set(Some(libc::ENOSPC));
            assert!(move_out(&[path], &dest, None, true, &sink()).is_err());
            assert_eq!(hook.take(), None);
            assert_eq!(contents(&archive).len(), 2);
        }
    }

    #[test]
    fn a_cancel_while_the_drive_writes_keeps_the_archive() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a.txt");
        fs::write(&file, "a").unwrap();
        let mut extracted = Extracted::default();
        let stamp = copy_stamp(&file).unwrap();
        extracted.files.insert(file, stamp);
        extracted.check(&sink()).unwrap();
        let (cancelled, cancel) = ProgressSink::for_test();
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        let error = extracted.check(&cancelled).unwrap_err();
        assert_eq!(error, super::super::jobs::ARCHIVE_JOB_CANCELLED);
    }

    #[test]
    fn moving_out_stops_when_the_archive_changed_after_the_extraction() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        super::super::browse::tests::write_zip(&archive, &[("a.txt", b"old")]);
        let extracted_version = version_of(&archive).unwrap();
        super::super::browse::tests::write_zip(&archive, &[("a.txt", b"newer and longer")]);
        let newer = fs::read(&archive).unwrap();

        let edit = Edit::MoveOut {
            paths: vec![PathBuf::from("a.txt")],
            version: extracted_version,
            extracted: Extracted::default(),
        };
        let error = rewrite(&located(&archive, ""), &edit, &sink()).unwrap_err();
        assert_eq!(error, ARCHIVE_CHANGED);
        assert_eq!(fs::read(&archive).unwrap(), newer);

        let dest = temp.path().join("dest");
        fs::create_dir(&dest).unwrap();
        let path = format!("{}/a.txt", normalize_path(&archive.to_string_lossy()));
        move_out(&[path], &dest, None, true, &sink()).unwrap();
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"newer and longer");
        assert!(index_of(&archive)
            .unwrap()
            .get(Path::new("a.txt"))
            .is_none());
    }

    #[test]
    fn zips_that_a_rewrite_would_damage_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        // Two central directory entries with the same name.
        let duplicates = temp.path().join("duplicates.zip");
        super::super::browse::tests::write_zip(&duplicates, &[("a1.txt", b"1"), ("a2.txt", b"2")]);
        let mut bytes = fs::read(&duplicates).unwrap();
        let starts: Vec<usize> = (0..bytes.len() - 5)
            .filter(|&at| &bytes[at..at + 6] == b"a2.txt")
            .collect();
        for start in starts {
            bytes[start + 1] = b'1';
        }
        fs::write(&duplicates, bytes).unwrap();
        // A program in front, with offsets counted from the file start.
        let program = temp.path().join("setup.zip");
        let mut file = fs::File::create(&program).unwrap();
        file.write_all(b"MZ program in front").unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file("a1.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"1").unwrap();
        writer.finish().unwrap();

        for archive in [duplicates, program] {
            let original = fs::read(&archive).unwrap();
            let edit = Edit::Delete(vec![PathBuf::from("a1.txt")]);
            let error = rewrite(&located(&archive, ""), &edit, &sink()).unwrap_err();
            assert_eq!(error, ARCHIVE_ERROR_READ_ONLY, "{}", archive.display());
            assert_eq!(fs::read(&archive).unwrap(), original);
        }
    }

    #[test]
    fn only_old_temp_files_of_the_same_archive_are_removed() {
        let temp = tempfile::tempdir().unwrap();
        let old = temp.path().join(".vela-a.zip-abcdef.tmp");
        let fresh = temp.path().join(".vela-a.zip-ghijkl.tmp");
        let other = temp.path().join(".vela-b.zip-abcdef.tmp");
        for path in [&old, &fresh, &other] {
            fs::write(path, "").unwrap();
        }
        let two_hours_ago =
            std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 60 * 60);
        for path in [&old, &other] {
            crate::file_operations::tests::set_modified(path, two_hours_ago);
        }

        remove_stale_temp_files(temp.path(), ".vela-a.zip-");
        assert!(!old.exists());
        assert!(fresh.exists());
        assert!(other.exists());
    }

    #[test]
    fn tar_sizes_from_pax_records_are_kept() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("pax.tar");
        let mut builder = tar::Builder::new(fs::File::create(&archive).unwrap());
        // The real size is only in the pax record, like for files over 8 GiB.
        let record = b"10 size=5\n30 SCHILY.xattr.user.tag=blue\n";
        let mut pax = tar::Header::new_ustar();
        pax.set_entry_type(tar::EntryType::XHeader);
        pax.set_path("pax").unwrap();
        pax.set_size(record.len() as u64);
        pax.set_cksum();
        builder.append(&pax, &record[..]).unwrap();
        let mut big = tar::Header::new_ustar();
        big.set_path("big.txt").unwrap();
        big.set_mode(0o644);
        big.set_size(0);
        big.set_cksum();
        builder.append(&big, &b"hello"[..]).unwrap();
        let mut small = tar::Header::new_ustar();
        small.set_path("gone.txt").unwrap();
        small.set_mode(0o644);
        small.set_size(1);
        small.set_cksum();
        builder.append(&small, &b"x"[..]).unwrap();
        builder.into_inner().unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("gone.txt")]);
        rewrite(&located(&archive, ""), &edit, &sink()).unwrap();
        assert_eq!(contents(&archive), owned(&[("big.txt", "hello")]));
        let mut copied = tar::Archive::new(fs::File::open(&archive).unwrap());
        let mut entry = copied.entries().unwrap().next().unwrap().unwrap();
        let records: Vec<(String, Vec<u8>)> = entry
            .pax_extensions()
            .unwrap()
            .unwrap()
            .map(|record| record.unwrap())
            .map(|record| {
                (
                    record.key().unwrap().to_string(),
                    record.value_bytes().to_vec(),
                )
            })
            .collect();
        assert_eq!(
            records,
            [("SCHILY.xattr.user.tag".to_string(), b"blue".to_vec())]
        );
    }

    #[test]
    fn new_items_report_the_name_they_got() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("items.zip");
        super::super::browse::tests::write_zip(&archive, &[("a.txt", b"a")]);
        let root = normalize_path(&archive.to_string_lossy());

        assert_eq!(
            new_item(&root, "New folder", true, &sink()).unwrap(),
            format!("{root}/New folder")
        );
        assert_eq!(
            new_item(&root, "New folder", true, &sink()).unwrap(),
            format!("{root}/New folder (2)")
        );
    }

    #[test]
    fn read_only_files_are_not_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("locked.zip");
        super::super::browse::tests::write_zip(&archive, &[("a.txt", b"a")]);
        let mut permissions = fs::metadata(&archive).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&archive, permissions).unwrap();

        let edit = Edit::Delete(vec![PathBuf::from("a.txt")]);
        let error = rewrite(&located(&archive, ""), &edit, &sink()).unwrap_err();
        assert_eq!(error, ARCHIVE_ERROR_READ_ONLY);
        assert_eq!(contents(&archive), owned(&[("a.txt", "a")]));
    }
}
