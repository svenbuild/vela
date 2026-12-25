// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

#[cfg(target_os = "linux")]
use crate::file_operations::close_written;
use crate::file_operations::{
    copy_stamp, ensure_replace_keeps_source, get_path_resolution, keeps_file_numbers,
    path_resolution_key, rename_exclusive, unique_sibling_path, ConflictResolution, CopyStamp,
};
use crate::smb_share::{self, HashedWriter, Original, Replacement};
use crate::utils::{open_regular_file, remove_dir_or_file, unique_path_with_index};

#[cfg(unix)]
use super::extract::safe_unix_mode;
use super::extract::{
    copy_with_periodic_cancel, is_safe_archive_relative_path, shared_root_directory, RootFolder,
};
use super::jobs::{
    ProgressSink, ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS, ARCHIVE_ERROR_PATH_TOO_LONG,
    ARCHIVE_ERROR_TOO_LARGE, ARCHIVE_ERROR_TOO_MANY_ENTRIES, ARCHIVE_ERROR_WRONG_PASSWORD,
    ARCHIVE_JOB_CANCELLED,
};

pub type ConflictResolutions = HashMap<String, ConflictResolution>;

/// Limits that stop archive bombs before they use up memory, disk or time.
pub const MAX_ARCHIVE_ENTRIES: usize = 1_000_000;
pub const MAX_EXPANDED_BYTES: u64 = 1 << 40;
/// Largest dictionary or model a 7z or xz decoder may allocate.
pub const MAX_DECODER_MEMORY_KB: usize = 1 << 20;
/// Memory for the entry names of one plan.
const MAX_PLAN_NAME_BYTES: usize = 256 * 1024 * 1024;
/// Deepest and longest entry path.
pub const MAX_PATH_COMPONENTS: usize = 256;
pub const MAX_PATH_BYTES: usize = 4096;
const UNSAFE_OUTPUT_PATH: &str = "Extraction blocked due to unsafe output path";

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedEntry {
    pub relative_path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub archive_index: usize,
    /// For a tar hard link, the archive index of the file it points to.
    pub link_target: Option<usize>,
    pub modified: Option<std::time::SystemTime>,
}

pub struct OutputConflict {
    pub relative_path: PathBuf,
    pub source_is_dir: bool,
    pub source_size: Option<u64>,
}

pub fn find_output_conflicts(
    entries: &[PlannedEntry],
    dest_dir: &Path,
    sink: Option<&ProgressSink>,
) -> Result<Vec<OutputConflict>, String> {
    let mut existing_directories = HashSet::new();
    // Looked up once: in a network folder each lookup is several round trips.
    let mut missing_directories = HashSet::new();
    let mut reported_paths = HashSet::new();
    let mut conflicts = Vec::new();

    for entry in entries {
        if let Some(progress_sink) = sink {
            progress_sink.check_cancelled()?;
        }
        let component_count = entry.relative_path.components().count();
        let mut relative_path = PathBuf::new();

        for (component_index, component) in entry.relative_path.components().enumerate() {
            relative_path.push(component);

            if existing_directories.contains(&relative_path) {
                continue;
            }
            if missing_directories.contains(&relative_path) {
                break;
            }

            let is_entry = component_index + 1 == component_count;
            let needs_directory = !is_entry || entry.is_dir;
            let output_path = dest_dir.join(&relative_path);

            let metadata = match fs::symlink_metadata(&output_path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    if needs_directory && error.kind() == io::ErrorKind::NotFound {
                        missing_directories.insert(relative_path);
                    }
                    break;
                }
            };

            if needs_directory && metadata.is_dir() {
                existing_directories.insert(relative_path.clone());
                continue;
            }

            if reported_paths.insert(relative_path.clone()) {
                conflicts.push(OutputConflict {
                    relative_path: relative_path.clone(),
                    source_is_dir: needs_directory,
                    source_size: (!needs_directory).then_some(entry.size),
                });
            }
            break;
        }
    }

    Ok(conflicts)
}

/// Volume, file number and, where the file system records it, creation time; a freed inode
/// number is soon used again. A rollback removes only files that still have the identity
/// they had when this job made them.
type FileId = (u64, u64, Option<std::time::SystemTime>);

/// Identity and link count of an open file.
#[cfg(unix)]
fn handle_identity(file: &fs::File) -> io::Result<(FileId, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata()?;
    Ok((
        (metadata.dev(), metadata.ino(), metadata.created().ok()),
        metadata.nlink(),
    ))
}

#[cfg(windows)]
fn handle_identity(file: &fs::File) -> io::Result<(FileId, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|error| io::Error::other(error.message()))?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((
        (u64::from(info.dwVolumeSerialNumber), index, None),
        u64::from(info.nNumberOfLinks),
    ))
}

/// Identity of what is at `path`, without following a link.
#[cfg(unix)]
fn identity_at(path: &Path) -> io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path)?;
    Ok((metadata.dev(), metadata.ino(), metadata.created().ok()))
}

#[cfg(windows)]
fn identity_at(path: &Path) -> io::Result<FileId> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let file = fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    Ok(handle_identity(&file)?.0)
}

#[cfg(unix)]
fn unix_mode_of(metadata: &fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode())
}

#[cfg(not(unix))]
fn unix_mode_of(_metadata: &fs::Metadata) -> Option<u32> {
    None
}

/// Sets the mode through the open file, never by path. On Linux it goes through
/// `/proc/self/fd`, which also works for an `O_PATH` handle.
fn set_mode(file: &fs::File, unix_mode: Option<u32>) -> Result<(), String> {
    #[cfg(unix)]
    if let Some(mode) = unix_mode {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::Permissions::from_mode(safe_unix_mode(mode));
        #[cfg(target_os = "linux")]
        let result = {
            use std::os::fd::AsRawFd;
            fs::set_permissions(format!("/proc/self/fd/{}", file.as_raw_fd()), permissions)
        };
        #[cfg(not(target_os = "linux"))]
        let result = file.set_permissions(permissions);
        result.map_err(|error| format!("Failed to set file permissions: {}", error))?;
    }
    #[cfg(not(unix))]
    let _ = (file, unix_mode);
    Ok(())
}

/// A share of the desktop (GVfs) refuses to set a mode, so a file there keeps the one it has.
fn ensure_no_special_mode(file: &fs::File) -> Result<(), String> {
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if unix_mode_of(&metadata).is_some_and(|mode| mode & 0o7000 != 0) {
        return Err("Failed to set file permissions".to_string());
    }
    Ok(())
}

/// Opens a staged regular file for its identity and mode only. On Linux this needs no read
/// permission, so a file unpacked with mode 000 can still be moved into place.
fn open_staged_file(path: &Path) -> io::Result<fs::File> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("Not a regular file"));
        }
        Ok(file)
    }
    #[cfg(not(target_os = "linux"))]
    open_regular_file(path, false)
}

fn remove_folders(folders: &[PathBuf]) {
    for folder in folders.iter().rev() {
        let _ = fs::remove_dir(folder);
    }
}

/// The destination of one extraction. Output paths are relative to it and are reached only
/// through real folders below it, never through a link, also when a folder is swapped for
/// a link while the job runs.
struct OutputRoot {
    path: PathBuf,
    #[cfg(target_os = "linux")]
    folder: fs::File,
}

/// An output path reached through its opened parent folder. The path is valid while this
/// lives.
struct Reached {
    path: PathBuf,
    #[cfg(target_os = "linux")]
    _parent: fs::File,
}

impl OutputRoot {
    fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            path: path.to_path_buf(),
            #[cfg(target_os = "linux")]
            folder: {
                use std::os::unix::fs::OpenOptionsExt;
                fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY)
                    .open(path)?
            },
        })
    }

    fn reach(&self, relative_path: &Path) -> Result<Reached, String> {
        let name = relative_path.file_name().ok_or(UNSAFE_OUTPUT_PATH)?;
        let parent = relative_path.parent().unwrap_or(Path::new(""));
        self.open_parent(parent, name)
            .map_err(|error| format!("{}: {}", UNSAFE_OUTPUT_PATH, error))
    }

    /// The parent is opened below the root without following links (`openat2`), and the
    /// path goes through that open folder.
    #[cfg(target_os = "linux")]
    fn open_parent(&self, parent: &Path, name: &std::ffi::OsStr) -> io::Result<Reached> {
        use std::os::fd::AsRawFd;
        let parent = beneath::open_folder(&self.folder, parent)?;
        Ok(Reached {
            path: Path::new("/proc/self/fd")
                .join(parent.as_raw_fd().to_string())
                .join(name),
            _parent: parent,
        })
    }

    /// Every folder below the root on the way must be a real folder, not a link, junction
    /// or other reparse point.
    #[cfg(not(target_os = "linux"))]
    fn open_parent(&self, parent: &Path, name: &std::ffi::OsStr) -> io::Result<Reached> {
        let mut folder = self.path.clone();
        for component in parent.components() {
            let Component::Normal(component) = component else {
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            };
            folder.push(component);
            let metadata = fs::symlink_metadata(&folder)?;
            if !metadata.is_dir() || is_reparse_point(&metadata) {
                return Err(io::Error::other("not a plain folder"));
            }
        }
        Ok(Reached {
            path: folder.join(name),
        })
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(any(windows, target_os = "linux")))]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(target_os = "linux")]
mod beneath {
    use std::ffi::CString;
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Component, Path};

    const FOLDER_FLAGS: libc::c_int = libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC;

    fn c_path(path: &Path) -> io::Result<CString> {
        CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    }

    fn opened(fd: i64) -> io::Result<File> {
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(fd as libc::c_int) })
    }

    /// Opens the folder `relative` below `root`. Fails when a part of it is a link or not
    /// a folder.
    pub fn open_folder(root: &File, relative: &Path) -> io::Result<File> {
        let path = c_path(if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        })?;
        let mut how: libc::open_how = unsafe { std::mem::zeroed() };
        how.flags = FOLDER_FLAGS as u64;
        how.resolve = libc::RESOLVE_BENEATH | libc::RESOLVE_NO_SYMLINKS;
        let fd = unsafe {
            libc::syscall(
                libc::SYS_openat2,
                root.as_raw_fd(),
                path.as_ptr(),
                &how as *const libc::open_how,
                std::mem::size_of::<libc::open_how>(),
            )
        };
        match opened(fd) {
            // Kernels before 5.6, and sandboxes that block the call.
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EPERM)) => {
                open_folder_by_components(root, relative)
            }
            result => result,
        }
    }

    /// The same, one folder at a time, each opened with `O_NOFOLLOW`.
    pub fn open_folder_by_components(root: &File, relative: &Path) -> io::Result<File> {
        let mut folder =
            opened(unsafe { libc::openat(root.as_raw_fd(), c".".as_ptr(), FOLDER_FLAGS) }.into())?;
        for component in relative.components() {
            let Component::Normal(name) = component else {
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            };
            let name = c_path(Path::new(name))?;
            let fd = unsafe {
                libc::openat(
                    folder.as_raw_fd(),
                    name.as_ptr(),
                    FOLDER_FLAGS | libc::O_NOFOLLOW,
                )
            };
            folder = opened(fd.into())?;
        }
        Ok(folder)
    }
}

/// What a new file on a share replaces.
enum Replaces {
    /// A file as it was when the extraction started.
    Original(Original),
    /// A file this job wrote itself.
    Own,
}

/// A new file of this job on a share.
struct Placed {
    /// GVfs makes up inode numbers, so the file is known by its size and time.
    version: Original,
    /// Its name before. While something has that name, the file was not moved into its place.
    temporary: PathBuf,
}

/// The output of one extraction. Puts the destination back the way it was unless `commit`
/// is called.
pub struct ExtractionRollback<'a> {
    root: OutputRoot,
    sink: Option<&'a ProgressSink>,
    /// Folders made on the way to the destination, outside of `root`.
    created_destination: Vec<PathBuf>,
    /// The other paths are relative to `root`.
    created_files: Vec<(PathBuf, FileId)>,
    created_directories: Vec<PathBuf>,
    /// Replaced entries and where they wait until the job ends.
    set_aside_paths: Vec<(PathBuf, PathBuf)>,
    /// The real path of the destination when it is on a share. There the fields below are used
    /// instead of `created_files` and `set_aside_paths`.
    share: Option<PathBuf>,
    /// Files that are written under a temporary name first.
    temporary_files: Vec<PathBuf>,
    placed: HashMap<PathBuf, Placed>,
    /// What this job made and the folders it wrote into, in lower case.
    made_names: HashSet<PathBuf>,
    /// The items the user wants to replace as they were when the extraction started, by the key of
    /// their full path.
    originals: HashMap<String, Original>,
    /// The same for files outside of shares.
    local_originals: HashMap<String, CopyStamp>,
    /// Files that are replaced when their new content has arrived.
    to_replace: HashMap<PathBuf, Replaces>,
    /// Originals that were moved aside. Noted before anything is moved.
    replaced: Vec<Replacement>,
}

impl<'a> ExtractionRollback<'a> {
    /// Creates `dest_dir` and its missing parents.
    fn start(dest_dir: &Path, sink: Option<&'a ProgressSink>) -> Result<Self, String> {
        let missing: Vec<&Path> = dest_dir
            .ancestors()
            .take_while(|folder| !folder.as_os_str().is_empty() && !folder.is_dir())
            .collect();
        let mut created_destination = Vec::new();
        let root = missing
            .iter()
            .rev()
            .try_for_each(|folder| {
                fs::create_dir(folder)?;
                created_destination.push(folder.to_path_buf());
                Ok(())
            })
            .and_then(|()| {
                let share = smb_share::share_folder(dest_dir)?;
                Ok::<_, io::Error>((OutputRoot::open(dest_dir)?, share))
            });
        match root {
            Ok((root, share)) => Ok(Self {
                root,
                sink,
                share,
                temporary_files: Vec::new(),
                placed: HashMap::new(),
                made_names: HashSet::new(),
                originals: HashMap::new(),
                local_originals: HashMap::new(),
                to_replace: HashMap::new(),
                replaced: Vec::new(),
                created_destination,
                created_files: Vec::new(),
                created_directories: Vec::new(),
                set_aside_paths: Vec::new(),
            }),
            Err(error) => {
                remove_folders(&created_destination);
                Err(format!("Failed to create directory: {}", error))
            }
        }
    }

    fn reach(&self, relative_path: &Path) -> Result<Reached, String> {
        self.root.reach(relative_path)
    }

    /// What is at `relative_path`, links not followed; `None` when nothing is there.
    fn entry_metadata(&self, relative_path: &Path) -> Result<Option<fs::Metadata>, String> {
        match fs::symlink_metadata(self.reach(relative_path)?.path) {
            Ok(metadata) => Ok(Some(metadata)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!(
                "Failed to read {}: {}",
                relative_path.display(),
                error
            )),
        }
    }

    fn create_directory(&mut self, relative_path: &Path) -> Result<(), String> {
        fs::create_dir(self.reach(relative_path)?.path)
            .map_err(|error| format!("Failed to create directory: {}", error))?;
        self.created_directories.push(relative_path.to_path_buf());
        self.note_made(relative_path);
        Ok(())
    }

    /// A new empty file; fails when something is at `relative_path` already.
    fn create_file(&mut self, relative_path: &Path) -> Result<(fs::File, FileId), String> {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.reach(relative_path)?.path)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string()
                } else {
                    format!("Failed to create file: {}", error)
                }
            })?;
        let (id, _) = handle_identity(&file)
            .map_err(|error| format!("Failed to read the new file: {}", error))?;
        self.track_file(relative_path, id);
        Ok((file, id))
    }

    /// Records a file this job moved or linked to `relative_path`.
    fn track_file(&mut self, relative_path: &Path, id: FileId) {
        self.created_files.push((relative_path.to_path_buf(), id));
    }

    /// Notes the items that are going to be replaced. Another program or PC can change them
    /// before their turn comes.
    fn note_originals(&mut self, resolutions: &ConflictResolutions) {
        for (path, resolution) in resolutions {
            if *resolution != ConflictResolution::Replace {
                continue;
            }
            if self.share.is_none() {
                if let Ok(original) = copy_stamp(Path::new(path)) {
                    self.local_originals.insert(path.clone(), original);
                }
            } else if let Ok(original) = Original::version(Path::new(path)) {
                self.originals.insert(path.clone(), original);
            }
        }
    }

    /// Whether the file at `path` is the one the user agreed to replace, or one of this job: two
    /// names that differ only in case can be one file.
    fn may_replace(&self, path: &Path, full_path: &Path) -> bool {
        let agreed = self.local_originals.get(&path_resolution_key(full_path));
        if copy_stamp(path).is_ok_and(|now| agreed == Some(&now)) {
            return true;
        }
        let id = identity_at(path).ok();
        self.created_files.iter().any(|(_, made)| Some(*made) == id)
    }

    /// The item at `relative_path` as it was when the extraction started. Fails when there was none.
    fn original_of(&self, relative_path: &Path) -> Result<Original, String> {
        self.originals
            .get(&path_resolution_key(&self.root.path.join(relative_path)))
            .cloned()
            .ok_or_else(|| changed_meanwhile(relative_path))
    }

    fn note_made(&mut self, relative_path: &Path) {
        if self.share.is_some() {
            for path in relative_path.ancestors() {
                self.made_names.insert(in_lower_case(path));
            }
        }
    }

    /// Whether this job made what is at `relative_path` on a share, or wrote into it. A share
    /// ignores case, in the names of the folders on the way too.
    fn made(&self, relative_path: &Path) -> bool {
        self.made_names.contains(&in_lower_case(relative_path))
    }

    /// Removes the file at `relative_path` if it still is `id`.
    fn remove_file(&self, relative_path: &Path, id: FileId) -> Result<(), String> {
        let reached = self.reach(relative_path)?;
        if identity_at(&reached.path).ok() != Some(id) {
            return Err(format!(
                "{} changed while the archive was being extracted",
                relative_path.display()
            ));
        }
        fs::remove_file(&reached.path)
            .map_err(|error| format!("Failed to replace {}: {}", relative_path.display(), error))
    }

    /// A new file with a temporary name of its own next to `relative_path` on a share.
    fn create_temporary_file(
        &mut self,
        relative_path: &Path,
    ) -> Result<(fs::File, FileId, PathBuf), String> {
        let failed = |error: io::Error| format!("Failed to create file: {}", error);
        let reached = self.reach(relative_path)?;
        let folder = reached.path.parent().unwrap_or(&reached.path);
        let (file, path) = tempfile::Builder::new()
            .prefix(".vela-")
            .suffix(".tmp")
            .make_in(folder, |path| {
                fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
            })
            .map_err(failed)?
            .into_parts();
        let path = path.keep().map_err(|error| failed(error.error))?;
        let temporary = relative_path.with_file_name(path.file_name().unwrap_or_default());
        self.temporary_files.push(temporary.clone());
        let (id, _) = handle_identity(&file).map_err(failed)?;
        Ok((file, id, temporary))
    }

    /// Moves the file `temporary`, which arrived on `share` as `version`, to `relative_path`.
    fn place(
        &mut self,
        share: &Path,
        temporary: PathBuf,
        relative_path: &Path,
        version: Original,
    ) -> Result<(), String> {
        let (new, target) = (share.join(&temporary), share.join(relative_path));
        let failed =
            |error: io::Error| format!("Failed to write {}: {}", relative_path.display(), error);
        let placed = Placed {
            version: version.clone(),
            temporary,
        };
        let _turn = smb_share::one_at_a_time();
        self.note_made(relative_path);
        match self.to_replace.remove(relative_path) {
            Some(Replaces::Original(original)) => {
                if !original.is_at(&target).map_err(failed)? {
                    return Err(changed_meanwhile(relative_path));
                }
                self.replaced
                    .push(Replacement::new(&target, original, Some(version)));
                self.replaced[self.replaced.len() - 1].put_in_place(&new)?;
                self.placed.insert(relative_path.to_path_buf(), placed);
            }
            Some(Replaces::Own) => {
                self.remove_placed(share, relative_path)?;
                self.placed.insert(relative_path.to_path_buf(), placed);
                rename_exclusive(&new, &target).map_err(failed)?;
                if let Some(replacement) = self.replaced.iter_mut().find(|it| it.is_for(&target)) {
                    replacement.set_new(version);
                }
            }
            None => {
                self.placed.insert(relative_path.to_path_buf(), placed);
                if let Err(error) = rename_exclusive(&new, &target) {
                    if error.kind() != io::ErrorKind::AlreadyExists {
                        return Err(failed(error));
                    }
                    self.placed.remove(relative_path);
                    return Err(ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string());
                }
            }
        }
        Ok(())
    }

    /// Removes a file this job moved into its place on `share`, if it still is that file.
    fn remove_placed(&self, share: &Path, relative_path: &Path) -> Result<(), String> {
        let target = share.join(relative_path);
        let is_own = self.placed.get(relative_path).is_some_and(|placed| {
            !smb_share::is_on_server(&share.join(&placed.temporary))
                && placed.version.is_at(&target).unwrap_or(false)
        });
        if !is_own {
            return Err(changed_meanwhile(relative_path));
        }
        fs::remove_file(&target)
            .map_err(|error| format!("Failed to replace {}: {}", relative_path.display(), error))
    }

    fn set_aside(&mut self, relative_path: &Path) -> Result<(), String> {
        if let Some(share) = &self.share {
            let target = share.join(relative_path);
            let _turn = smb_share::one_at_a_time();
            let original = self.original_of(relative_path)?;
            if !original.is_at(&target).unwrap_or(false) {
                return Err(changed_meanwhile(relative_path));
            }
            let replacement = Replacement::new(&target, original, None);
            self.replaced.push(replacement);
            return self.replaced[self.replaced.len() - 1].move_aside();
        }
        let reached = self.reach(relative_path)?;
        let full_path = self.root.path.join(relative_path);
        if entry_is_file(&reached.path) && !self.may_replace(&reached.path, &full_path) {
            return Err(changed_meanwhile(relative_path));
        }
        let mut backup_name = relative_path.file_name().unwrap_or_default().to_os_string();
        backup_name.push(".vela-replaced");
        let backup = unique_path_with_index(
            &self
                .root
                .path
                .join(relative_path)
                .with_file_name(backup_name),
            1,
            "backup",
            None,
            None,
        );
        let backup_path = relative_path.with_file_name(backup.file_name().unwrap_or_default());
        rename_exclusive(
            &self.reach(relative_path)?.path,
            &self.reach(&backup_path)?.path,
        )
        .map_err(|error| format!("Failed to replace {}: {}", relative_path.display(), error))?;
        self.set_aside_paths
            .push((relative_path.to_path_buf(), backup_path));
        Ok(())
    }

    fn restore(&self, path: &Path, backup_path: &Path) -> Result<(), String> {
        rename_exclusive(&self.reach(backup_path)?.path, &self.reach(path)?.path)
            .map_err(|error| error.to_string())
    }

    pub fn commit(mut self) -> Result<(), String> {
        let mut failed = None;
        // Whether the share answered after the first failed check.
        let mut answered = None;
        for replacement in std::mem::take(&mut self.replaced) {
            if answered == Some(false) {
                self.notice(replacement.unknown_place());
                continue;
            }
            let mut finished = replacement.finish();
            if answered.is_none() && !matches!(finished, Ok(None)) {
                answered = Some(self.wait_for_share(Instant::now() + smb_share::UNDO_TIME));
                if answered == Some(true) {
                    finished = replacement.finish();
                }
            }
            match finished {
                Ok(None) => {}
                Err(error) if failed.is_none() => failed = Some(error),
                Ok(Some(message)) | Err(message) => self.notice(message),
            }
        }
        for (path, backup_path) in std::mem::take(&mut self.set_aside_paths) {
            let removed = self
                .reach(&backup_path)
                .and_then(|reached| remove_dir_or_file(&reached.path));
            if let Err(error) = removed {
                log::warn!(
                    "Failed to remove the replaced copy of {}: {}",
                    path.display(),
                    error
                );
            }
        }
        self.created_files.clear();
        self.temporary_files.clear();
        self.placed.clear();
        self.created_directories.clear();
        self.created_destination.clear();
        failed.map_or(Ok(()), Err)
    }

    fn notice(&self, message: String) {
        match self.sink {
            Some(sink) => sink.notice(message),
            None => log::warn!("{message}"),
        }
    }

    fn wait_for_share(&self, deadline: Instant) -> bool {
        self.share
            .as_ref()
            .is_none_or(|share| smb_share::wait_for(share, deadline))
    }

    /// Puts the destination back the way it was. What cannot be put back is told with the job.
    fn roll_back(&mut self) {
        let deadline = Instant::now() + smb_share::UNDO_TIME;
        let has_files = !self.temporary_files.is_empty() || !self.replaced.is_empty();
        if has_files && !self.wait_for_share(deadline) {
            for replacement in std::mem::take(&mut self.replaced).iter().rev() {
                self.notice(replacement.unknown_place());
            }
            return;
        }
        if let Some(share) = &self.share {
            for path in self.placed.keys() {
                let _ = self.remove_placed(share, path);
            }
            for path in &self.temporary_files {
                let _ = fs::remove_file(share.join(path));
            }
        }
        for (path, id) in self.created_files.iter().rev() {
            let _ = self.remove_file(path, *id);
        }
        for path in self.created_directories.iter().rev() {
            if let Ok(reached) = self.reach(path) {
                let _ = fs::remove_dir(reached.path);
            }
        }
        for (path, backup_path) in self.set_aside_paths.iter().rev() {
            if let Err(error) = self.restore(path, backup_path) {
                log::error!(
                    "Failed to restore {} from {}: {}",
                    path.display(),
                    backup_path.display(),
                    error
                );
            }
        }
        for replacement in std::mem::take(&mut self.replaced).iter().rev() {
            if let Err(moved) = replacement.undo(deadline) {
                self.notice(moved);
            }
        }
        remove_folders(&self.created_destination);
    }
}

impl Drop for ExtractionRollback<'_> {
    fn drop(&mut self) {
        self.roll_back();
    }
}

fn changed_meanwhile(relative_path: &Path) -> String {
    format!(
        "{} was changed while the archive was being extracted",
        relative_path.display()
    )
}

fn entry_is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| !metadata.is_dir())
}

fn in_lower_case(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

/// Decides where each entry goes, relative to the destination. `None` means the entry is
/// skipped.
struct OutputResolver<'a> {
    archive_path: &'a Path,
    resolutions: Option<&'a ConflictResolutions>,
    /// Where each archive folder seen so far goes; `None` when it is skipped.
    directories: HashMap<PathBuf, Option<PathBuf>>,
}

impl OutputResolver<'_> {
    fn resolve_conflict(
        &self,
        path: PathBuf,
        output: &mut ExtractionRollback,
        is_file: bool,
    ) -> Result<Option<PathBuf>, String> {
        let full_path = output.root.path.join(&path);
        let chosen = self
            .resolutions
            .map(|resolutions| get_path_resolution(resolutions, &full_path));
        let resolution = match chosen {
            Some(ConflictResolution::Skip) => ConflictResolution::Skip,
            _ if output.made(&path) => ConflictResolution::AutoRename,
            Some(resolution) => resolution,
            None => return Err(ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string()),
        };

        match resolution {
            ConflictResolution::Skip => Ok(None),
            ConflictResolution::AutoRename => {
                let renamed = unique_sibling_path(&full_path)?;
                Ok(Some(
                    path.with_file_name(renamed.file_name().unwrap_or_default()),
                ))
            }
            ConflictResolution::Replace => {
                ensure_replace_keeps_source(self.archive_path, &full_path)?;
                if is_file && output.share.is_some() {
                    let replaces = Replaces::Original(output.original_of(&path)?);
                    output.to_replace.insert(path.clone(), replaces);
                } else {
                    output.set_aside(&path)?;
                }
                Ok(Some(path))
            }
        }
    }

    /// Where the archive folder `relative_path` goes. Creates the folders on the way.
    fn resolve_directory(
        &mut self,
        relative_path: &Path,
        output: &mut ExtractionRollback,
    ) -> Result<Option<PathBuf>, String> {
        let mut archive_path = PathBuf::new();
        let mut directory = PathBuf::new();
        for component in relative_path.components() {
            archive_path.push(component);
            let resolved = match self.directories.get(&archive_path) {
                Some(resolved) => resolved.clone(),
                None => {
                    let candidate = directory.join(component);
                    let resolved = match output.entry_metadata(&candidate)? {
                        Some(metadata) if metadata.is_dir() => Some(candidate),
                        existing => {
                            let resolved = match existing {
                                None => Some(candidate),
                                Some(_) => self.resolve_conflict(candidate, output, false)?,
                            };
                            if let Some(resolved) = &resolved {
                                output.create_directory(resolved)?;
                            }
                            resolved
                        }
                    };
                    self.directories
                        .insert(archive_path.clone(), resolved.clone());
                    resolved
                }
            };
            match resolved {
                Some(resolved) => directory = resolved,
                None => return Ok(None),
            }
        }
        Ok(Some(directory))
    }

    fn resolve_file(
        &mut self,
        relative_path: &Path,
        output: &mut ExtractionRollback,
    ) -> Result<Option<PathBuf>, String> {
        let (Some(parent), Some(name)) = (relative_path.parent(), relative_path.file_name()) else {
            return Ok(None);
        };
        let Some(directory) = self.resolve_directory(parent, output)? else {
            return Ok(None);
        };
        let candidate = directory.join(name);

        if output.entry_metadata(&candidate)?.is_some() {
            self.resolve_conflict(candidate, output, true)
        } else {
            Ok(Some(candidate))
        }
    }
}

/// Whether Windows can create a file with this name: none of `<>:"|?*` (`:` would also
/// reach an alternate data stream) or control characters, no device name such as `CON`,
/// `CONIN$` or `COM1` (also `COM¹`), no trailing dot or space.
pub fn is_windows_safe_name(name: &str) -> bool {
    if name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|character| character < ' ' || "<>:\"|?*".contains(character))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered_device = ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|number| {
            let mut characters = number.chars();
            matches!(
                (characters.next(), characters.next()),
                (Some('1'..='9' | '¹' | '²' | '³'), None)
            )
        })
    });
    !numbered_device
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
}

/// Turns an archive entry name into a relative output path. Rejects absolute paths, `..`
/// and, on Windows, names Windows cannot use.
pub fn safe_entry_path(entry_name: &Path) -> Result<PathBuf, String> {
    if !is_safe_archive_relative_path(entry_name) {
        return Err("Archive contains unsafe path entry".to_string());
    }
    let relative_path: PathBuf = entry_name
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .collect();
    if cfg!(windows)
        && !relative_path
            .iter()
            .all(|name| is_windows_safe_name(&name.to_string_lossy()))
    {
        return Err(format!(
            "Archive contains a name Windows cannot use: {}",
            relative_path.display()
        ));
    }
    Ok(relative_path)
}

/// The plan of an archive that is being read. Each entry is checked against the limits as
/// it comes in, so a hostile archive stops early.
#[derive(Default)]
pub struct PlanBuilder {
    entries: Vec<PlannedEntry>,
    total_size: u64,
    name_bytes: usize,
}

impl PlanBuilder {
    /// Adds `entry`, stopping on cancel or when the archive is too large.
    pub fn push(&mut self, entry: PlannedEntry, sink: Option<&ProgressSink>) -> Result<(), String> {
        if let Some(progress_sink) = sink {
            progress_sink.check_cancelled()?;
        }
        if entry.relative_path.as_os_str().len() > MAX_PATH_BYTES
            || entry.relative_path.components().count() > MAX_PATH_COMPONENTS
        {
            return Err(ARCHIVE_ERROR_PATH_TOO_LONG.to_string());
        }
        self.total_size = self.total_size.saturating_add(entry.size);
        self.name_bytes = self
            .name_bytes
            .saturating_add(entry.relative_path.as_os_str().len());
        if self.entries.len() >= MAX_ARCHIVE_ENTRIES || self.name_bytes > MAX_PLAN_NAME_BYTES {
            return Err(ARCHIVE_ERROR_TOO_MANY_ENTRIES.to_string());
        }
        if self.total_size > MAX_EXPANDED_BYTES {
            return Err(ARCHIVE_ERROR_TOO_LARGE.to_string());
        }
        self.entries.push(entry);
        Ok(())
    }

    /// The entries. Fails when an entry lies inside a file or link of the archive (`link`
    /// followed by `link/x`): writing it would follow the link.
    pub fn into_entries(self) -> Result<Vec<PlannedEntry>, String> {
        // Sorted by components, the paths inside a path follow it directly.
        let mut sorted: Vec<&PlannedEntry> = self.entries.iter().collect();
        sorted.sort_by_cached_key(|entry| (path_key(&entry.relative_path), entry.is_dir));
        let mut last_file: Option<Cow<'_, Path>> = None;
        for entry in sorted {
            let key = path_key(&entry.relative_path);
            if let Some(file) = &last_file {
                // The same file twice is allowed (tar -r), anything else at or below it not.
                if key.starts_with(file) && (key != *file || entry.is_dir) {
                    return Err(format!(
                        "Archive contains an entry inside a file or link: {}",
                        entry.relative_path.display()
                    ));
                }
            }
            if !entry.is_dir {
                last_file = Some(key);
            }
        }
        Ok(self.entries)
    }
}

/// `path` in the form paths are compared in: Windows ignores case.
pub fn path_key(path: &Path) -> Cow<'_, Path> {
    if cfg!(windows) {
        Cow::Owned(PathBuf::from(path.to_string_lossy().to_lowercase()))
    } else {
        Cow::Borrowed(path)
    }
}

/// Strips the shared root folder or keeps only the selected entries if asked, and drops
/// entries that end up with an empty path.
pub fn finish_plan(mut entries: Vec<PlannedEntry>, root_folder: RootFolder) -> Vec<PlannedEntry> {
    if let RootFolder::Select(selection) = root_folder {
        entries.retain_mut(|entry| {
            let key = path_key(&entry.relative_path).into_owned();
            let selected = selection
                .items
                .iter()
                .any(|item| key.starts_with(path_key(item)));
            if let (true, Ok(relative_path)) = (
                selected,
                entry.relative_path.strip_prefix(&selection.parent),
            ) {
                entry.relative_path = relative_path.to_path_buf();
            }
            selected
        });
    }
    if root_folder == RootFolder::Strip {
        let entry_paths: Vec<_> = entries
            .iter()
            .map(|entry| (entry.relative_path.clone(), entry.is_dir))
            .collect();
        if let Some(root) = shared_root_directory(entry_paths) {
            for entry in &mut entries {
                if let Ok(relative_path) = entry.relative_path.strip_prefix(&root) {
                    entry.relative_path = relative_path.to_path_buf();
                }
            }
        }
    }

    entries.retain(|entry| !entry.relative_path.as_os_str().is_empty());
    entries
}

/// Where `EntryWriter::begin` decided an entry goes.
enum Target {
    /// Skipped, already handled, or a folder that is now created.
    Done,
    /// The output path, relative to the destination.
    File(PathBuf),
}

/// Writes planned entries into the destination. Every archive format feeds its entries in
/// archive order; entries that are not planned are ignored. Without `commit` the
/// destination is put back the way it was.
pub struct EntryWriter<'a> {
    resolver: OutputResolver<'a>,
    output: ExtractionRollback<'a>,
    entries: Vec<PlannedEntry>,
    positions: HashMap<usize, usize>,
    /// The file written for each archive index.
    outputs: HashMap<usize, (PathBuf, FileId)>,
    /// The archive index written last for each archive path, so a later entry with the
    /// same path replaces it.
    written_files: HashMap<PathBuf, usize>,
    handled: HashSet<usize>,
    written_bytes: u64,
    sink: Option<&'a ProgressSink>,
    /// Where `publish_staged` finds its files when that is not the destination.
    staging: Option<OutputRoot>,
}

impl<'a> EntryWriter<'a> {
    pub fn start(
        archive_path: &'a Path,
        dest_dir: &'a Path,
        entries: Vec<PlannedEntry>,
        conflict_resolutions: Option<&'a ConflictResolutions>,
        sink: Option<&'a ProgressSink>,
    ) -> Result<Self, String> {
        if conflict_resolutions.is_none()
            && !find_output_conflicts(&entries, dest_dir, sink)?.is_empty()
        {
            return Err(ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string());
        }

        let mut output = ExtractionRollback::start(dest_dir, sink)?;
        if let Some(resolutions) = conflict_resolutions {
            output.note_originals(resolutions);
        }
        let positions = entries
            .iter()
            .enumerate()
            .map(|(position, entry)| (entry.archive_index, position))
            .collect();

        Ok(Self {
            resolver: OutputResolver {
                archive_path,
                resolutions: conflict_resolutions,
                directories: HashMap::new(),
            },
            output,
            entries,
            positions,
            outputs: HashMap::new(),
            written_files: HashMap::new(),
            handled: HashSet::new(),
            written_bytes: 0,
            sink,
            staging: None,
        })
    }

    /// `Some(is_dir)` when the entry at `archive_index` is going to be written.
    pub fn planned(&self, archive_index: usize) -> Option<bool> {
        self.positions
            .get(&archive_index)
            .map(|position| self.entries[*position].is_dir)
    }

    /// The file written for `archive_index`, relative to the destination; `None` when it
    /// was skipped or not written yet.
    pub fn output_of(&self, archive_index: usize) -> Option<&Path> {
        self.outputs
            .get(&archive_index)
            .map(|(path, _)| path.as_path())
    }

    /// Reports progress, creates folders and decides where a file goes.
    fn begin(&mut self, archive_index: usize) -> Result<Target, String> {
        let Some(&position) = self.positions.get(&archive_index) else {
            return Ok(Target::Done);
        };
        if !self.handled.insert(archive_index) {
            return Ok(Target::Done);
        }
        let entry = &self.entries[position];

        if let Some(progress_sink) = self.sink {
            progress_sink.check_cancelled()?;
            let percent = (self.handled.len() as u64 * 100 / self.entries.len() as u64).min(100);
            progress_sink.report(percent as u32, entry.relative_path.display().to_string());
        }

        if entry.is_dir {
            self.resolver
                .resolve_directory(&entry.relative_path, &mut self.output)?;
            return Ok(Target::Done);
        }

        // Tar archives can hold the same path twice (tar -r); the later entry wins.
        let earlier = self
            .written_files
            .get(&entry.relative_path)
            .and_then(|index| self.outputs.get(index));
        if let Some((earlier, id)) = earlier {
            if self.output.share.is_some() {
                let replaces = Replaces::Own;
                self.output.to_replace.insert(earlier.clone(), replaces);
                return Ok(Target::File(earlier.clone()));
            }
            self.output.remove_file(earlier, *id)?;
            return Ok(Target::File(earlier.clone()));
        }

        Ok(
            match self
                .resolver
                .resolve_file(&entry.relative_path, &mut self.output)?
            {
                Some(outpath) => Target::File(outpath),
                None => Target::Done,
            },
        )
    }

    fn finish_file(
        &mut self,
        archive_index: usize,
        outpath: PathBuf,
        id: FileId,
        bytes: Option<u64>,
    ) -> Result<(), String> {
        if let Some(sink) = self.sink {
            sink.file_written(|| {
                let reached = self.output.reach(&outpath)?;
                let failed = |error: io::Error| format!("{}: {}", outpath.display(), error);
                let stamp = copy_stamp(&reached.path).map_err(failed)?;
                // Some network folders cut a file without an error.
                let is_whole = bytes.is_none_or(|bytes| bytes == stamp.size);
                let is_ours = self.output.share.is_some()
                    || !keeps_file_numbers(&reached.path)
                    || identity_at(&reached.path).map_err(failed)? == id;
                if !is_whole || !is_ours {
                    return Err(changed_meanwhile(&outpath));
                }
                Ok((self.output.root.path.join(&outpath), stamp))
            })?;
        }
        let relative_path = self.entries[self.positions[&archive_index]]
            .relative_path
            .clone();
        self.written_files.insert(relative_path, archive_index);
        self.outputs.insert(archive_index, (outpath, id));
        Ok(())
    }

    fn count_written(&mut self, bytes: u64) -> Result<(), String> {
        self.written_bytes = self.written_bytes.saturating_add(bytes);
        if self.written_bytes > MAX_EXPANDED_BYTES {
            return Err(ARCHIVE_ERROR_TOO_LARGE.to_string());
        }
        Ok(())
    }

    /// Writes one entry. `contents` is ignored for folders. With `encrypted`, read errors are
    /// reported as a wrong password.
    pub fn write(
        &mut self,
        archive_index: usize,
        contents: &mut dyn Read,
        unix_mode: Option<u32>,
        encrypted: bool,
    ) -> Result<(), String> {
        let Target::File(outpath) = self.begin(archive_index)? else {
            return Ok(());
        };
        self.write_file(archive_index, outpath, contents, unix_mode, encrypted)
    }

    fn write_file(
        &mut self,
        archive_index: usize,
        outpath: PathBuf,
        contents: &mut dyn Read,
        unix_mode: Option<u32>,
        encrypted: bool,
    ) -> Result<(), String> {
        let share = self.output.share.clone();
        let (outfile, id, written_to) = if share.is_some() {
            self.output.create_temporary_file(&outpath)?
        } else {
            let (file, id) = self.output.create_file(&outpath)?;
            (file, id, outpath.clone())
        };
        let (mut plain, mut hashed) = (&outfile, HashedWriter::new(&outfile));
        let writer: &mut dyn Write = if share.is_some() {
            &mut hashed
        } else {
            &mut plain
        };

        let budget = MAX_EXPANDED_BYTES.saturating_sub(self.written_bytes);
        let copied = copy_with_periodic_cancel(
            &mut contents.take(budget.saturating_add(1)),
            writer,
            self.sink,
        )
        .map_err(|message| {
            if encrypted && message != ARCHIVE_JOB_CANCELLED {
                ARCHIVE_ERROR_WRONG_PASSWORD.to_string()
            } else {
                message
            }
        })?;
        self.count_written(copied)?;
        let written = hashed.finish();
        if share.is_some() {
            ensure_no_special_mode(&outfile)?;
        } else {
            set_mode(&outfile, unix_mode)?;
        }
        // Like Explorer, the file keeps the time from the archive. Not every file system can
        // store it, so a failure is ignored.
        if let Some(modified) = self.entries[self.positions[&archive_index]].modified {
            let _ = outfile.set_modified(modified);
        }
        #[cfg(target_os = "linux")]
        close_written(outfile)
            .map_err(|error| format!("Failed to write {}: {}", outpath.display(), error))?;
        #[cfg(not(target_os = "linux"))]
        drop(outfile);
        if let Some(share) = share {
            let reached = self.output.reach(&written_to)?;
            smb_share::check_arrived(&reached.path, &written, self.sink).map_err(|message| {
                if message == ARCHIVE_JOB_CANCELLED {
                    message
                } else {
                    format!("Failed to write {}: {}", outpath.display(), message)
                }
            })?;
            let version = Original::version(&reached.path)
                .map_err(|error| format!("Failed to write {}: {}", outpath.display(), error))?;
            self.output.place(&share, written_to, &outpath, version)?;
        }

        self.finish_file(archive_index, outpath, id, Some(copied))
    }

    /// Writes a hard link to the file written for `target_index`. Copies it where the file
    /// system has no hard links; the plan counts the link with the size of its target.
    pub fn write_hard_link(
        &mut self,
        archive_index: usize,
        target_index: usize,
        unix_mode: Option<u32>,
    ) -> Result<(), String> {
        let (target, target_id) = self
            .outputs
            .get(&target_index)
            .cloned()
            .ok_or("Tar link target is missing")?;
        let Target::File(outpath) = self.begin(archive_index)? else {
            return Ok(());
        };
        let target_path = self.output.reach(&target)?;
        let link_target_changed = format!("{}: the link target changed", UNSAFE_OUTPUT_PATH);
        if self.output.share.is_some() {
            // GVfs has no hard links, and its inode numbers do not tell files apart.
            let version = self.output.placed.get(&target).map(|it| it.version.clone());
            let is_same = || {
                let version = version.as_ref();
                version.is_some_and(|it| it.is_at(&target_path.path).unwrap_or(false))
            };
            if !is_same() {
                return Err(link_target_changed);
            }
            let mut source = open_regular_file(&target_path.path, false)
                .map_err(|error| format!("Failed to read tar link target: {}", error))?;
            if !is_same() {
                return Err(link_target_changed);
            }
            return self.write_file(archive_index, outpath, &mut source, unix_mode, false);
        }
        // Checked without opening, so a target without read permission can still be linked.
        if identity_at(&target_path.path).ok() != Some(target_id) {
            return Err(link_target_changed);
        }
        let link_path = self.output.reach(&outpath)?;
        if fs::hard_link(&target_path.path, &link_path.path).is_ok() {
            // The target can be swapped between the check and the link.
            if identity_at(&link_path.path).ok() != Some(target_id) {
                let _ = fs::remove_file(&link_path.path);
                return Err(link_target_changed);
            }
            // The link shares the mode of its target.
            self.output.track_file(&outpath, target_id);
            return self.finish_file(archive_index, outpath, target_id, None);
        }
        let mut source = open_regular_file(&target_path.path, false)
            .map_err(|error| format!("Failed to read tar link target: {}", error))?;
        if handle_identity(&source).ok().map(|(id, _)| id) != Some(target_id) {
            return Err(link_target_changed);
        }
        self.write_file(archive_index, outpath, &mut source, unix_mode, false)
    }

    /// The folder in which a tool may unpack into a folder of its own, for `publish_staged`. That
    /// is the destination, or a local folder for a share, so what arrives there can be compared.
    pub fn staging_parent(&mut self) -> Result<PathBuf, String> {
        if self.output.share.is_none() {
            return Ok(self.output.root.path.clone());
        }
        let folder = super::browse::session_folder()?;
        let root = OutputRoot::open(&folder)
            .map_err(|error| format!("Failed to open temporary folder: {}", error))?;
        self.staging = Some(root);
        Ok(folder)
    }

    /// Puts an entry a tool unpacked into its place. `staged` is relative to `staging_parent`.
    /// A file is moved, a link becomes a regular file that holds the link target (like zip), and
    /// a file that has a second name or goes to a share is copied, so the output never shares its
    /// data with another name. Never replaces a file that appeared meanwhile.
    pub fn publish_staged(&mut self, archive_index: usize, staged: &Path) -> Result<(), String> {
        let Target::File(outpath) = self.begin(archive_index)? else {
            return Ok(());
        };
        let staged = match &self.staging {
            Some(staging) => staging.reach(staged)?,
            None => self.output.reach(staged)?,
        };
        let metadata = fs::symlink_metadata(&staged.path)
            .map_err(|error| format!("Failed to read unpacked file: {}", error))?;
        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&staged.path).map_err(|error| error.to_string())?;
            let target = target.to_string_lossy().into_owned();
            return self.write_file(archive_index, outpath, &mut target.as_bytes(), None, false);
        }

        let read_error = |error: io::Error| format!("Failed to read unpacked file: {}", error);
        let file = open_staged_file(&staged.path).map_err(read_error)?;
        let metadata = file.metadata().map_err(read_error)?;
        let (id, links) = handle_identity(&file).map_err(read_error)?;
        if links > 1 || self.output.share.is_some() {
            if self.output.share.is_some() {
                // The mode from the archive may forbid reading.
                set_mode(&file, Some(0o600))?;
            }
            let mut source = open_regular_file(&staged.path, false).map_err(read_error)?;
            if handle_identity(&source).map_err(read_error)?.0 != id {
                return Err(format!("{}: the unpacked file changed", UNSAFE_OUTPUT_PATH));
            }
            return self.write_file(
                archive_index,
                outpath,
                &mut source,
                unix_mode_of(&metadata),
                false,
            );
        }
        self.count_written(metadata.len())?;
        set_mode(&file, unix_mode_of(&metadata))?;

        rename_exclusive(&staged.path, &self.output.reach(&outpath)?.path).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string()
            } else {
                format!("Failed to move unpacked file: {}", error)
            }
        })?;
        self.output.track_file(&outpath, id);
        self.finish_file(archive_index, outpath, id, Some(metadata.len()))
    }

    /// Keeps the written files, unless the job was cancelled meanwhile.
    pub fn commit(self) -> Result<(), String> {
        if let Some(progress_sink) = self.sink {
            progress_sink.check_cancelled()?;
        }
        self.output.commit()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::extract::tests::{list_files, owned};
    use super::*;

    fn planned(index: usize, path: &str, is_dir: bool) -> PlannedEntry {
        PlannedEntry {
            relative_path: PathBuf::from(path),
            is_dir,
            size: 1,
            archive_index: index,
            link_target: None,
            modified: None,
        }
    }

    fn writer<'a>(
        archive: &'a Path,
        dest: &'a Path,
        entries: Vec<PlannedEntry>,
    ) -> EntryWriter<'a> {
        EntryWriter::start(archive, dest, entries, None, None).unwrap()
    }

    #[test]
    fn conflicts_are_found_next_to_folders_that_do_not_exist() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("old")).unwrap();
        fs::write(temp.path().join("old/a"), b"old").unwrap();
        let entries = [
            planned(0, "new/a", false),
            planned(1, "new/sub", true),
            planned(2, "new/sub/b", false),
            planned(3, "old/b", false),
            planned(4, "old/a", false),
            planned(5, "old/new/a", false),
        ];

        let conflicts = find_output_conflicts(&entries, temp.path(), None).unwrap();

        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].relative_path, Path::new("old/a"));
    }

    #[test]
    fn a_folder_swapped_for_a_link_during_extraction_is_not_followed() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, dest, outside) = (
            temp.path().join("a.zip"),
            temp.path().join("dest"),
            temp.path().join("outside"),
        );
        fs::create_dir(&outside).unwrap();
        let mut writer = writer(
            &archive,
            &dest,
            vec![
                planned(0, "dir", true),
                planned(1, "dir/a.txt", false),
                planned(2, "dir/b.txt", false),
            ],
        );
        writer.write(0, &mut io::empty(), None, false).unwrap();
        writer.write(1, &mut &b"a"[..], None, false).unwrap();

        // Another program swaps the folder for a link between two entries.
        fs::rename(dest.join("dir"), temp.path().join("moved")).unwrap();
        std::os::unix::fs::symlink(&outside, dest.join("dir")).unwrap();

        let error = writer.write(2, &mut &b"b"[..], None, false).unwrap_err();
        assert!(error.contains(UNSAFE_OUTPUT_PATH), "{error}");
        assert!(!outside.join("b.txt").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn folders_are_opened_without_following_links_also_without_openat2() {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir_all(temp.path().join("real/inner")).unwrap();
        std::os::unix::fs::symlink(temp.path().join("real"), temp.path().join("link")).unwrap();
        let root = fs::File::open(temp.path()).unwrap();
        for open in [beneath::open_folder, beneath::open_folder_by_components] {
            assert!(open(&root, Path::new("real/inner")).is_ok());
            assert!(open(&root, Path::new("")).is_ok());
            assert!(open(&root, Path::new("link")).is_err());
            assert!(open(&root, Path::new("link/inner")).is_err());
            assert!(open(&root, Path::new("../real")).is_err());
        }
    }

    /// Content that lets another program act while it is written.
    struct Meanwhile<F: FnMut()>(&'static [u8], F);

    impl<F: FnMut()> Read for Meanwhile<F> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            (self.1)();
            self.0.read(buffer)
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_that_took_the_place_of_an_unpacked_one_is_not_taken_for_it() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, dest) = (temp.path().join("a.zip"), temp.path().join("dest"));
        let (sink, _) = ProgressSink::for_test();
        sink.note_written_files();
        let entries = vec![planned(0, "a.txt", false)];
        let mut writer = EntryWriter::start(&archive, &dest, entries, None, Some(&sink)).unwrap();
        let place = dest.join("a.txt");
        let mut contents = Meanwhile(b"ours", || {
            fs::remove_file(&place).unwrap();
            fs::write(&place, b"else").unwrap();
        });
        assert!(writer.write(0, &mut contents, None, false).is_err());
        assert!(sink.take_written_files().is_empty());
        drop(writer);
        assert_eq!(fs::read(&place).unwrap(), b"else");
    }

    /// Some network folders cut a file without an error.
    #[test]
    fn an_unpacked_file_that_was_cut_is_not_taken_as_whole() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, dest) = (temp.path().join("a.zip"), temp.path().join("dest"));
        let (sink, _) = ProgressSink::for_test();
        sink.note_written_files();
        let entries = vec![planned(0, "a.txt", false)];
        let mut writer = EntryWriter::start(&archive, &dest, entries, None, Some(&sink)).unwrap();
        writer.write(0, &mut &b"ours"[..], None, false).unwrap();
        assert_eq!(sink.take_written_files().len(), 1);

        sink.note_written_files();
        fs::write(dest.join("a.txt"), "o").unwrap();
        let (path, id) = writer.outputs[&0].clone();
        assert!(writer.finish_file(0, path, id, Some(4)).is_err());
        assert!(sink.take_written_files().is_empty());
    }

    #[test]
    fn a_local_file_that_changed_before_its_turn_is_not_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, dest) = (temp.path().join("a.zip"), temp.path().join("dest"));
        fs::create_dir(&dest).unwrap();
        for name in ["a.txt", "b.txt"] {
            fs::write(dest.join(name), "old").unwrap();
        }
        let resolutions = replace_all(&dest, &["a.txt", "b.txt"]);
        let entries = vec![planned(0, "a.txt", false), planned(1, "b.txt", false)];
        let mut writer =
            EntryWriter::start(&archive, &dest, entries, Some(&resolutions), None).unwrap();
        writer.write(0, &mut &b"new"[..], None, false).unwrap();
        fs::write(dest.join("b.txt"), "edited").unwrap();
        let error = writer.write(1, &mut &b"new"[..], None, false).unwrap_err();
        assert!(error.contains("was changed while"), "{error}");
        drop(writer);
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("b.txt")).unwrap(), b"edited");
    }

    #[test]
    fn a_hard_link_to_a_swapped_target_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.tar");
        let outside = temp.path().join("outside.txt");
        fs::write(&outside, b"outside").unwrap();
        let mut link = planned(1, "b.txt", false);
        link.link_target = Some(0);

        for swap_for_symlink in [true, false] {
            let dest = temp.path().join(format!("dest-{swap_for_symlink}"));
            let mut writer = writer(
                &archive,
                &dest,
                vec![planned(0, "a.txt", false), link.clone()],
            );
            writer.write(0, &mut &b"ours"[..], None, false).unwrap();
            fs::remove_file(dest.join("a.txt")).unwrap();
            if swap_for_symlink {
                std::os::unix::fs::symlink(&outside, dest.join("a.txt")).unwrap();
            } else {
                fs::write(dest.join("a.txt"), b"foreign").unwrap();
            }

            assert!(writer.write_hard_link(1, 0, None).is_err());
            assert!(fs::symlink_metadata(dest.join("b.txt")).is_err());
        }
    }

    #[test]
    fn a_hard_link_to_a_file_without_read_permission_works() {
        let temp = tempfile::tempdir().unwrap();
        let (archive, dest) = (temp.path().join("a.tar"), temp.path().join("dest"));
        let mut link = planned(1, "b.txt", false);
        link.link_target = Some(0);
        let mut writer = writer(&archive, &dest, vec![planned(0, "a.txt", false), link]);
        writer
            .write(0, &mut &b"ours"[..], Some(0o200), false)
            .unwrap();
        writer.write_hard_link(1, 0, None).unwrap();
        assert!(fs::symlink_metadata(dest.join("b.txt")).unwrap().is_file());
    }

    fn replace_all(dest: &Path, names: &[&str]) -> ConflictResolutions {
        let resolutions = names
            .iter()
            .map(|name| crate::file_operations::PathResolution {
                destination_path: dest.join(name).to_string_lossy().into_owned(),
                resolution: "replace".to_string(),
            });
        crate::file_operations::path_resolution_from_entries(resolutions.collect())
    }

    #[test]
    fn a_file_on_a_share_is_replaced_only_when_the_new_one_has_arrived() {
        struct Watched<'a>(&'a Path, &'a [u8]);
        impl Read for Watched<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                assert_eq!(fs::read(self.0.join("a.txt")).unwrap(), b"old");
                self.1.read(buffer)
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("a.txt"), b"old").unwrap();
        let resolutions = replace_all(&dest, &["a.txt"]);
        let entries = || {
            vec![
                planned(0, "a.txt", false),
                planned(1, "a.txt", false),
                planned(2, "b.txt", false),
            ]
        };
        let start = || EntryWriter::start(&archive, &dest, entries(), Some(&resolutions), None);

        let mut stopped = start().unwrap();
        let mut contents = Watched(&dest, b"new");
        stopped.write(0, &mut contents, None, false).unwrap();
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"new");
        // The archive holds the name twice: the later entry replaces the first, not the original.
        stopped.write(1, &mut &b"last"[..], None, false).unwrap();
        stopped.write(2, &mut &b"b"[..], None, false).unwrap();
        drop(stopped);
        assert_eq!(list_files(&dest), owned(&[("a.txt", "old")]));

        let mut finished = start().unwrap();
        for (index, text) in [(0, "new"), (1, "last"), (2, "b")] {
            finished
                .write(index, &mut text.as_bytes(), None, false)
                .unwrap();
        }
        finished.commit().unwrap();
        assert_eq!(
            list_files(&dest),
            owned(&[("a.txt", "last"), ("b.txt", "b")])
        );
    }

    #[test]
    fn an_original_that_cannot_go_back_is_told_with_the_job() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("a.txt"), b"old").unwrap();
        let resolutions = replace_all(&dest, &["a.txt"]);
        let (sink, _) = ProgressSink::for_test();
        let entries = vec![planned(0, "a.txt", false)];
        let mut writer =
            EntryWriter::start(&archive, &dest, entries, Some(&resolutions), Some(&sink)).unwrap();
        writer.write(0, &mut &b"new"[..], None, false).unwrap();
        // Another PC takes the name with a file of its own.
        // The inode stays the same, as on a share, where GVfs makes it up from the path.
        fs::write(dest.join("a.txt"), b"other").unwrap();
        drop(writer);

        let notices = sink.take_notices();
        assert_eq!(notices.len(), 1);
        assert!(
            notices[0].ends_with("a.txt.vela-replaced"),
            "{}",
            notices[0]
        );
        assert_eq!(
            list_files(&dest),
            owned(&[("a.txt", "other"), ("a.txt.vela-replaced", "old")])
        );
    }

    #[test]
    fn a_file_that_changed_after_the_choice_to_replace_it_stays() {
        struct Changing<'a>(&'a Path, &'a [u8]);
        impl Read for Changing<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                fs::write(self.0.join("a.txt"), b"from another PC").unwrap();
                self.1.read(buffer)
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("a.txt"), b"old").unwrap();
        let resolutions = replace_all(&dest, &["a.txt"]);
        let entries = vec![planned(0, "a.txt", false)];
        let mut writer =
            EntryWriter::start(&archive, &dest, entries, Some(&resolutions), None).unwrap();
        let error = writer
            .write(0, &mut Changing(&dest, b"new"), None, false)
            .unwrap_err();
        assert!(error.contains("a.txt was changed"), "{error}");
        drop(writer);
        assert_eq!(list_files(&dest), owned(&[("a.txt", "from another PC")]));
    }

    #[test]
    fn names_in_other_case_never_replace_on_a_share_what_the_job_wrote() {
        let temp = tempfile::tempdir().unwrap();
        for (folder, is_share) in [(smb_share::TEST_SHARE, true), ("local", false)] {
            let dest = temp.path().join(folder);
            // The user's folder, into which the job writes.
            fs::create_dir_all(dest.join("build")).unwrap();
            let entries = vec![
                planned(0, "A/report.txt", false),
                planned(1, "build/x.txt", false),
            ];
            let mut writer = writer(temp.path(), &dest, entries);
            writer.write(0, &mut &b"a"[..], None, false).unwrap();
            writer.write(1, &mut &b"x"[..], None, false).unwrap();
            for name in ["a/report.txt", "A/Report.txt", "a", "BUILD"] {
                assert_eq!(writer.output.made(Path::new(name)), is_share, "{name}");
            }
            assert!(!writer.output.made(Path::new("a/b.txt")));

            let mut resolutions = replace_all(&dest, &["build", "A/report.txt"]);
            let skipped = path_resolution_key(&dest.join("A/report.txt"));
            let resolve = |resolutions: &ConflictResolutions, path: &str, output: &mut _| {
                let resolver = OutputResolver {
                    archive_path: temp.path(),
                    resolutions: Some(resolutions),
                    directories: HashMap::new(),
                };
                resolver.resolve_conflict(PathBuf::from(path), output, true)
            };
            if is_share {
                let renamed = resolve(&resolutions, "build", &mut writer.output);
                assert_eq!(renamed, Ok(Some(PathBuf::from("build (2)"))));
                let renamed = resolve(&resolutions, "A/report.txt", &mut writer.output);
                assert_eq!(renamed, Ok(Some(PathBuf::from("A/report (2).txt"))));
            }
            // What the user skips stays skipped.
            resolutions.insert(skipped, ConflictResolution::Skip);
            let result = resolve(&resolutions, "A/report.txt", &mut writer.output);
            assert_eq!(result, Ok(None));
        }
    }

    #[test]
    fn a_rollback_gives_up_once_when_the_share_is_away() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&dest).unwrap();
        let names = ["a.txt", "b.txt", "c.txt"];
        for name in names {
            fs::write(dest.join(name), b"old").unwrap();
        }
        let resolutions = replace_all(&dest, &names);
        for commits in [false, true] {
            let (sink, _) = ProgressSink::for_test();
            let entries = (0..3).map(|index| planned(index, names[index], false));
            let mut writer = EntryWriter::start(
                &archive,
                &dest,
                entries.collect(),
                Some(&resolutions),
                Some(&sink),
            )
            .unwrap();
            for index in 0..3 {
                writer.write(index, &mut &b"new"[..], None, false).unwrap();
            }
            let away = temp.path().join("away");
            fs::rename(&dest, &away).unwrap();
            let started = Instant::now();
            let mut told = Vec::new();
            if commits {
                told.push(writer.commit().unwrap_err());
            } else {
                drop(writer);
            }
            told.extend(sink.take_notices());
            assert!(started.elapsed() < smb_share::UNDO_TIME * 3);
            assert_eq!(told.len(), 3, "{told:?}");
            assert!(told.iter().all(|it| it.contains(".txt.vela-replaced")));

            fs::rename(&away, &dest).unwrap();
            for name in names {
                let aside = dest.join(format!("{name}.vela-replaced"));
                assert_eq!(fs::read(&aside).unwrap(), b"old");
                fs::rename(aside, dest.join(name)).unwrap();
            }
        }
    }

    #[test]
    fn an_error_for_a_temporary_file_names_no_internal_path() {
        let temp = tempfile::tempdir().unwrap();
        let dest = temp.path().join(smb_share::TEST_SHARE);
        let mut output = ExtractionRollback::start(&dest, None).unwrap();
        fs::remove_dir(&dest).unwrap();
        let error = output
            .create_temporary_file(Path::new("a.txt"))
            .unwrap_err();
        assert!(error.starts_with("Failed to create file: "), "{error}");
        assert!(!error.contains(".vela-"), "{error}");
    }

    #[test]
    fn new_files_get_their_name_on_a_share_when_they_have_arrived() {
        struct Watched<'a>(&'a Path);
        impl Read for Watched<'_> {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                let names = list_files(self.0);
                assert_eq!(names.len(), 1);
                assert!(names[0].0.starts_with(".vela-"), "{names:?}");
                // Another PC takes the name meanwhile.
                fs::write(self.0.join("a.txt"), b"other").unwrap();
                Err(io::Error::other("broken"))
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&dest).unwrap();
        let entries = || vec![planned(0, "a.txt", false), planned(1, "b.txt", false)];

        let mut broken = writer(&archive, &dest, entries());
        assert!(broken.write(0, &mut Watched(&dest), None, false).is_err());
        drop(broken);
        assert_eq!(list_files(&dest), owned(&[("a.txt", "other")]));
        fs::remove_file(dest.join("a.txt")).unwrap();

        // The name is taken after the look for it: the other file stays.
        let mut late = writer(&archive, &dest, entries());
        let (_, _, temporary) = late
            .output
            .create_temporary_file(Path::new("a.txt"))
            .unwrap();
        fs::write(dest.join("a.txt"), b"other").unwrap();
        let version = Original::version(&dest.join(&temporary)).unwrap();
        let placed = late
            .output
            .place(&dest, temporary, Path::new("a.txt"), version);
        assert_eq!(placed.unwrap_err(), ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS);
        drop(late);
        assert_eq!(list_files(&dest), owned(&[("a.txt", "other")]));
        fs::remove_file(dest.join("a.txt")).unwrap();

        // Another PC saves over a new file before the rollback: that stays, the rest goes.
        let mut changed = writer(&archive, &dest, entries());
        changed.write(0, &mut &b"new"[..], None, false).unwrap();
        changed.write(1, &mut &b"new"[..], None, false).unwrap();
        fs::write(dest.join("a.txt"), b"other").unwrap();
        drop(changed);
        assert_eq!(list_files(&dest), owned(&[("a.txt", "other")]));
    }

    #[test]
    fn an_original_that_changed_before_its_turn_stays() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.zip");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&dest).unwrap();
        for name in ["a.txt", "b.txt"] {
            fs::write(dest.join(name), b"old").unwrap();
        }
        let resolutions = replace_all(&dest, &["a.txt", "b.txt"]);
        let entries = vec![planned(0, "a.txt", false), planned(1, "b.txt", false)];
        let mut writer =
            EntryWriter::start(&archive, &dest, entries, Some(&resolutions), None).unwrap();
        writer.write(0, &mut &b"new"[..], None, false).unwrap();
        fs::write(dest.join("b.txt"), b"other").unwrap();
        let error = writer.write(1, &mut &b"new"[..], None, false).unwrap_err();
        assert!(error.contains("b.txt was changed"), "{error}");
        drop(writer);
        assert_eq!(
            list_files(&dest),
            owned(&[("a.txt", "old"), ("b.txt", "other")])
        );
    }

    #[test]
    fn a_hard_link_on_a_share_is_a_copy_of_the_file_that_was_written() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.tar");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        let entries = || {
            let mut link = planned(1, "b.txt", false);
            link.link_target = Some(0);
            vec![planned(0, "a.txt", false), link]
        };
        let mut linked = writer(&archive, &dest, entries());
        linked.write(0, &mut &b"ours"[..], None, false).unwrap();
        linked.write_hard_link(1, 0, None).unwrap();
        linked.commit().unwrap();
        assert_eq!(
            list_files(&dest),
            owned(&[("a.txt", "ours"), ("b.txt", "ours")])
        );
        fs::remove_dir_all(&dest).unwrap();

        let mut changed = writer(&archive, &dest, entries());
        changed.write(0, &mut &b"ours"[..], None, false).unwrap();
        // The inode stays the same, as on a share.
        fs::write(dest.join("a.txt"), b"other").unwrap();
        assert!(changed.write_hard_link(1, 0, None).is_err());
    }

    #[test]
    fn an_unpacked_file_reaches_a_share_from_a_local_folder() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.rar");
        let dest = temp.path().join(smb_share::TEST_SHARE);
        let mut writer = writer(&archive, &dest, vec![planned(0, "a.sh", false)]);
        let parent = writer.staging_parent().unwrap();
        assert!(!parent.starts_with(&dest));
        let staging = tempfile::tempdir_in(&parent).unwrap();
        let staged = staging.path().join("a.sh");
        fs::write(&staged, b"x").unwrap();
        fs::set_permissions(&staged, fs::Permissions::from_mode(0o4100)).unwrap();

        writer
            .publish_staged(0, staged.strip_prefix(&parent).unwrap())
            .unwrap();
        writer.commit().unwrap();
        assert_eq!(list_files(&dest), owned(&[("a.sh", "x")]));
        let mode = fs::metadata(dest.join("a.sh")).unwrap().permissions();
        assert_eq!(mode.mode() & 0o7000, 0);
    }

    #[test]
    fn an_unpacked_file_without_read_permission_is_published() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let (archive, dest) = (temp.path().join("a.rar"), temp.path().join("dest"));
        let mut writer = writer(&archive, &dest, vec![planned(0, "a.txt", false)]);
        fs::write(dest.join("staged"), b"x").unwrap();
        fs::set_permissions(dest.join("staged"), fs::Permissions::from_mode(0o4200)).unwrap();

        writer.publish_staged(0, Path::new("staged")).unwrap();
        let mode = fs::symlink_metadata(dest.join("a.txt"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o200);
        assert!(!dest.join("staged").exists());
    }

    #[test]
    fn rollback_and_duplicates_never_remove_a_file_that_replaced_ours() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("a.tar");
        let dest = temp.path().join("dest");
        let entries = vec![planned(0, "a.txt", false), planned(1, "a.txt", false)];

        let mut first = writer(&archive, &dest, entries.clone());
        first.write(0, &mut &b"ours"[..], None, false).unwrap();
        fs::remove_file(dest.join("a.txt")).unwrap();
        fs::write(dest.join("a.txt"), b"foreign").unwrap();
        // The second entry with the same path must not delete the foreign file.
        assert!(first.write(1, &mut &b"later"[..], None, false).is_err());
        drop(first);
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"foreign");

        fs::remove_dir_all(&dest).unwrap();
        let mut second = writer(&archive, &dest, entries);
        second.write(0, &mut &b"ours"[..], None, false).unwrap();
        fs::remove_file(dest.join("a.txt")).unwrap();
        fs::write(dest.join("a.txt"), b"foreign").unwrap();
        // No commit: the rollback runs and keeps the foreign file.
        drop(second);
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"foreign");
    }
}
