// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::file_operations::{
    ensure_replace_keeps_source, get_path_resolution, rename_exclusive, unique_sibling_path,
    ConflictResolution,
};
use crate::utils::{path_entry_exists, remove_dir_or_file, unique_path_with_index};

#[cfg(unix)]
use super::extract::safe_unix_mode;
use super::extract::{
    copy_with_periodic_cancel, is_safe_archive_relative_path, shared_root_directory, RootFolder,
};
use super::jobs::{
    ProgressSink, ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS, ARCHIVE_ERROR_TOO_LARGE,
    ARCHIVE_ERROR_TOO_MANY_ENTRIES, ARCHIVE_ERROR_WRONG_PASSWORD, ARCHIVE_JOB_CANCELLED,
};

pub type ConflictResolutions = HashMap<String, ConflictResolution>;

/// Limits that stop archive bombs before they use up memory, disk or time.
pub const MAX_ARCHIVE_ENTRIES: usize = 1_000_000;
pub const MAX_EXPANDED_BYTES: u64 = 1 << 40;
/// Largest dictionary or model a 7z or xz decoder may allocate.
pub const MAX_DECODER_MEMORY_KB: usize = 1 << 20;
/// Memory for the entry names of one plan.
const MAX_PLAN_NAME_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedEntry {
    pub relative_path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub archive_index: usize,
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

            let is_entry = component_index + 1 == component_count;
            let needs_directory = !is_entry || entry.is_dir;
            let output_path = dest_dir.join(&relative_path);

            if !path_entry_exists(&output_path) {
                break;
            }

            if needs_directory && output_path.is_dir() {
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

/// Device and inode of `path`, so a rollback only removes the files this job made. Other
/// systems compare the path alone.
#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path)
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn file_identity(_path: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(unix)]
fn link_count(metadata: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(metadata)
}

#[cfg(not(unix))]
fn link_count(_metadata: &fs::Metadata) -> u64 {
    1
}

/// Puts the destination back the way it was unless `commit` is called.
#[derive(Default)]
pub struct ExtractionRollback {
    created_files: Vec<(PathBuf, Option<(u64, u64)>)>,
    created_directories: Vec<PathBuf>,
    set_aside_paths: Vec<(PathBuf, PathBuf)>,
}

impl ExtractionRollback {
    pub fn create_directory(&mut self, path: &Path) -> Result<(), String> {
        if path.is_dir() {
            return Ok(());
        }

        if let Some(parent) = path.parent() {
            self.create_directory(parent)?;
        }

        fs::create_dir(path).map_err(|error| format!("Failed to create directory: {}", error))?;
        self.created_directories.push(path.to_path_buf());
        Ok(())
    }

    pub fn track_file(&mut self, path: &Path) {
        self.created_files
            .push((path.to_path_buf(), file_identity(path)));
    }

    fn set_aside(&mut self, path: &Path) -> Result<(), String> {
        let mut backup_name = path.file_name().unwrap_or_default().to_os_string();
        backup_name.push(".vela-replaced");
        let backup_path =
            unique_path_with_index(&path.with_file_name(backup_name), 1, "backup", None, None);
        rename_exclusive(path, &backup_path)
            .map_err(|error| format!("Failed to replace {}: {}", path.display(), error))?;
        self.set_aside_paths.push((path.to_path_buf(), backup_path));
        Ok(())
    }

    pub fn commit(mut self) {
        for (path, backup_path) in self.set_aside_paths.drain(..) {
            if let Err(error) = remove_dir_or_file(&backup_path) {
                log::warn!(
                    "Failed to remove the replaced copy of {}: {}",
                    path.display(),
                    error
                );
            }
        }
        self.created_files.clear();
        self.created_directories.clear();
    }
}

impl Drop for ExtractionRollback {
    fn drop(&mut self) {
        for (path, identity) in self.created_files.iter().rev() {
            if file_identity(path) == *identity {
                let _ = fs::remove_file(path);
            }
        }
        for path in self.created_directories.iter().rev() {
            let _ = fs::remove_dir(path);
        }
        for (path, backup_path) in self.set_aside_paths.iter().rev() {
            if let Err(error) = rename_exclusive(backup_path, path) {
                log::error!(
                    "Failed to restore {} from {}: {}",
                    path.display(),
                    backup_path.display(),
                    error
                );
            }
        }
    }
}

/// Decides where each entry goes. `None` means the entry is skipped.
pub struct OutputResolver<'a> {
    archive_path: &'a Path,
    dest_dir: &'a Path,
    canonical_dest_dir: PathBuf,
    resolutions: Option<&'a ConflictResolutions>,
    directories: HashMap<PathBuf, Option<PathBuf>>,
}

impl<'a> OutputResolver<'a> {
    pub fn new(
        archive_path: &'a Path,
        dest_dir: &'a Path,
        canonical_dest_dir: PathBuf,
        resolutions: Option<&'a ConflictResolutions>,
    ) -> Self {
        Self {
            archive_path,
            dest_dir,
            canonical_dest_dir,
            resolutions,
            directories: HashMap::new(),
        }
    }

    fn resolve_conflict(
        &self,
        path: &Path,
        rollback: &mut ExtractionRollback,
    ) -> Result<Option<PathBuf>, String> {
        let resolutions = self
            .resolutions
            .ok_or_else(|| ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string())?;

        match get_path_resolution(resolutions, path) {
            ConflictResolution::Skip => Ok(None),
            ConflictResolution::AutoRename => unique_sibling_path(path).map(Some),
            ConflictResolution::Replace => {
                ensure_replace_keeps_source(self.archive_path, path)?;
                rollback.set_aside(path)?;
                Ok(Some(path.to_path_buf()))
            }
        }
    }

    pub fn resolve_directory(
        &mut self,
        relative_path: &Path,
        rollback: &mut ExtractionRollback,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(directory) = self.directories.get(relative_path) {
            return Ok(directory.clone());
        }

        let (Some(parent), Some(name)) = (relative_path.parent(), relative_path.file_name()) else {
            return Ok(Some(self.dest_dir.to_path_buf()));
        };
        let Some(parent_directory) = self.resolve_directory(parent, rollback)? else {
            self.directories.insert(relative_path.to_path_buf(), None);
            return Ok(None);
        };
        let candidate = parent_directory.join(name);
        let directory = if candidate.is_dir() || !path_entry_exists(&candidate) {
            Some(candidate)
        } else {
            self.resolve_conflict(&candidate, rollback)?
        };

        if let Some(directory) = &directory {
            rollback.create_directory(directory)?;
            let resolved_directory = directory
                .canonicalize()
                .map_err(|error| format!("Failed to resolve output directory: {}", error))?;
            if !resolved_directory.starts_with(&self.canonical_dest_dir) {
                return Err("Extraction blocked due to unsafe output path".to_string());
            }
        }

        self.directories
            .insert(relative_path.to_path_buf(), directory.clone());
        Ok(directory)
    }

    pub fn resolve_file(
        &mut self,
        relative_path: &Path,
        rollback: &mut ExtractionRollback,
    ) -> Result<Option<PathBuf>, String> {
        let (Some(parent), Some(name)) = (relative_path.parent(), relative_path.file_name()) else {
            return Ok(None);
        };
        let Some(directory) = self.resolve_directory(parent, rollback)? else {
            return Ok(None);
        };
        let candidate = directory.join(name);

        if path_entry_exists(&candidate) {
            self.resolve_conflict(&candidate, rollback)
        } else {
            Ok(Some(candidate))
        }
    }
}

/// Whether Windows can create a file with this name: no alternate data stream (`:`), no
/// device name such as `CON` or `COM1`, no trailing dot or space.
pub fn is_windows_safe_name(name: &str) -> bool {
    if name.contains(':') || name.ends_with(['.', ' ']) {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered_device = (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && stem.as_bytes()[3].is_ascii_digit()
        && stem.as_bytes()[3] != b'0';
    !numbered_device && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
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

    pub fn into_entries(self) -> Vec<PlannedEntry> {
        self.entries
    }
}

/// Strips the shared root folder if asked and drops entries that end up with an empty path.
pub fn finish_plan(mut entries: Vec<PlannedEntry>, root_folder: RootFolder) -> Vec<PlannedEntry> {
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
    File(PathBuf),
}

/// Writes planned entries into the destination. Every archive format feeds its entries in
/// archive order; entries that are not planned are ignored. Without `commit` the
/// destination is put back the way it was.
pub struct EntryWriter<'a> {
    resolver: OutputResolver<'a>,
    rollback: ExtractionRollback,
    entries: Vec<PlannedEntry>,
    positions: HashMap<usize, usize>,
    outputs: HashMap<usize, PathBuf>,
    /// Files this job wrote, by relative path, so a later entry with the same path replaces them.
    written_files: HashMap<PathBuf, PathBuf>,
    handled: HashSet<usize>,
    written_bytes: u64,
    sink: Option<&'a ProgressSink>,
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

        let mut rollback = ExtractionRollback::default();
        rollback.create_directory(dest_dir)?;
        let canonical_dest_dir = dest_dir
            .canonicalize()
            .map_err(|error| format!("Failed to resolve destination: {}", error))?;
        let positions = entries
            .iter()
            .enumerate()
            .map(|(position, entry)| (entry.archive_index, position))
            .collect();

        Ok(Self {
            resolver: OutputResolver::new(
                archive_path,
                dest_dir,
                canonical_dest_dir,
                conflict_resolutions,
            ),
            rollback,
            entries,
            positions,
            outputs: HashMap::new(),
            written_files: HashMap::new(),
            handled: HashSet::new(),
            written_bytes: 0,
            sink,
        })
    }

    /// `Some(is_dir)` when the entry at `archive_index` is going to be written.
    pub fn planned(&self, archive_index: usize) -> Option<bool> {
        self.positions
            .get(&archive_index)
            .map(|position| self.entries[*position].is_dir)
    }

    /// The file written for `archive_index`, `None` when it was skipped or not written yet.
    pub fn output_of(&self, archive_index: usize) -> Option<&Path> {
        self.outputs.get(&archive_index).map(PathBuf::as_path)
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
                .resolve_directory(&entry.relative_path, &mut self.rollback)?;
            return Ok(Target::Done);
        }

        // Tar archives can hold the same path twice (tar -r); the later entry wins.
        if let Some(earlier) = self.written_files.get(&entry.relative_path) {
            fs::remove_file(earlier)
                .map_err(|error| format!("Failed to replace {}: {}", earlier.display(), error))?;
            return Ok(Target::File(earlier.clone()));
        }

        Ok(
            match self
                .resolver
                .resolve_file(&entry.relative_path, &mut self.rollback)?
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
        unix_mode: Option<u32>,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = unix_mode {
                fs::set_permissions(&outpath, fs::Permissions::from_mode(safe_unix_mode(mode)))
                    .map_err(|error| format!("Failed to set file permissions: {}", error))?;
            }
        }
        #[cfg(not(unix))]
        let _ = unix_mode;

        let relative_path = self.entries[self.positions[&archive_index]]
            .relative_path
            .clone();
        self.written_files.insert(relative_path, outpath.clone());
        self.outputs.insert(archive_index, outpath);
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
        let mut outfile = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&outpath)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string()
                } else {
                    format!("Failed to create file: {}", error)
                }
            })?;
        self.rollback.track_file(&outpath);

        let budget = MAX_EXPANDED_BYTES.saturating_sub(self.written_bytes);
        let copied = copy_with_periodic_cancel(
            &mut contents.take(budget.saturating_add(1)),
            &mut outfile,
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

        self.finish_file(archive_index, outpath, unix_mode)
    }

    /// Writes a hard link to `target`, a file this job wrote. Copies it where the file
    /// system has no hard links; the plan counts the link with the size of its target.
    pub fn write_hard_link(
        &mut self,
        archive_index: usize,
        target: &Path,
        unix_mode: Option<u32>,
    ) -> Result<(), String> {
        let Target::File(outpath) = self.begin(archive_index)? else {
            return Ok(());
        };
        if fs::hard_link(target, &outpath).is_ok() {
            self.rollback.track_file(&outpath);
            // The link shares the mode of its target.
            return self.finish_file(archive_index, outpath, None);
        }
        let mut source = fs::File::open(target)
            .map_err(|error| format!("Failed to read tar link target: {}", error))?;
        self.write_file(archive_index, outpath, &mut source, unix_mode, false)
    }

    /// Moves a file that a tool already unpacked into its place. `staged` must be on the
    /// same file system as the destination. Never replaces a file that appeared meanwhile.
    pub fn move_into_place(
        &mut self,
        archive_index: usize,
        staged: &Path,
        unix_mode: Option<u32>,
    ) -> Result<(), String> {
        let Target::File(outpath) = self.begin(archive_index)? else {
            return Ok(());
        };
        let metadata = fs::symlink_metadata(staged)
            .map_err(|error| format!("Failed to read unpacked file: {}", error))?;
        // A second link could reach a file outside, whose mode would then change.
        if link_count(&metadata) > 1 {
            return Err(format!(
                "Unpacked file has more than one link: {}",
                staged.display()
            ));
        }
        self.count_written(metadata.len())?;

        rename_exclusive(staged, &outpath).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                ARCHIVE_ERROR_OUTPUT_ALREADY_EXISTS.to_string()
            } else {
                format!("Failed to move unpacked file: {}", error)
            }
        })?;
        self.rollback.track_file(&outpath);

        self.finish_file(archive_index, outpath, unix_mode)
    }

    /// Keeps the written files, unless the job was cancelled meanwhile.
    pub fn commit(self) -> Result<(), String> {
        if let Some(progress_sink) = self.sink {
            progress_sink.check_cancelled()?;
        }
        self.rollback.commit();
        Ok(())
    }
}
