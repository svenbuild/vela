// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use crate::utils::{current_metadata, metadata_modified_time_unix_ms};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Side {
    path: PathBuf,
    is_dir: bool,
    is_link: bool,
    size: u64,
    modified_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SelectedEntry {
    relative_path: String,
    source: Side,
    target: Option<Side>,
}

/// The compared state of one target folder, checked again by the copy job.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ComparedGroup {
    source_root: PathBuf,
    target_root: PathBuf,
    parent: String,
    entries: Vec<SelectedEntry>,
    #[serde(skip)]
    by_name: OnceLock<HashMap<String, usize>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreparedGroup {
    destination_path: PathBuf,
    source_paths: Vec<PathBuf>,
    created_directories: usize,
}

fn changed(path: &Path) -> io::Error {
    io::Error::other(format!("Compare again before copying {}", path.display()))
}

pub(crate) fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

pub(crate) fn validate_name(name: &str) -> io::Result<()> {
    let mut parts = Path::new(name).components();
    let normal = matches!(parts.next(), Some(Component::Normal(value)) if value == name);
    if !normal || parts.next().is_some() || name.contains('\0') {
        return Err(io::Error::other("Invalid comparison path component"));
    }
    #[cfg(windows)]
    {
        // Win32 can strip trailing dots and spaces or interpret a filename as a DOS device.
        let stem = name
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_uppercase();
        let port = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"));
        if name.ends_with([' ', '.'])
            || name.contains([':', '<', '>', '"', '|', '?', '*'])
            || matches!(
                stem.as_str(),
                "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
            )
            || port.is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        {
            return Err(io::Error::other(
                "Invalid Windows comparison path component",
            ));
        }
    }
    Ok(())
}

fn open_plain_directory(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ,
        };
        options
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .share_mode(FILE_SHARE_READ.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(changed(path));
    }
    Ok(file)
}

#[cfg(target_os = "linux")]
fn held_path(handle: &File, _path: &Path) -> PathBuf {
    use std::os::fd::AsRawFd;
    PathBuf::from(format!("/proc/self/fd/{}", handle.as_raw_fd()))
}

#[cfg(not(target_os = "linux"))]
fn held_path(_handle: &File, path: &Path) -> PathBuf {
    path.to_path_buf()
}

// Keep ancestors open while creating children. Windows prevents deletion or renaming of an
// open directory; on Linux each lookup is relative to the previously opened descriptor.
struct Directory {
    path: PathBuf,
    handles: Vec<File>,
}

impl Directory {
    fn root(root: &Path) -> io::Result<Self> {
        if !root.is_absolute() || root.components().any(|p| p == Component::ParentDir) {
            return Err(changed(root));
        }
        #[cfg(windows)]
        if !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::UNC(_, _)))
        {
            return Err(changed(root));
        }
        let ancestors: Vec<_> = root.ancestors().collect();
        let base = ancestors.last().unwrap();
        let mut dir = Directory {
            path: base.to_path_buf(),
            handles: vec![open_plain_directory(base)?],
        };
        for ancestor in ancestors.iter().rev().skip(1) {
            let name = ancestor
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| changed(root))?;
            dir.descend(name, false)?;
        }
        Ok(dir)
    }

    fn child(&self, name: &str) -> PathBuf {
        held_path(self.handles.last().unwrap(), &self.path).join(name)
    }

    fn descend(&mut self, name: &str, create: bool) -> io::Result<()> {
        validate_name(name)?;
        let child = self.child(name);
        let handle = match open_plain_directory(&child) {
            Err(error) if create && error.kind() == ErrorKind::NotFound => {
                match fs::create_dir(&child) {
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                    result => result?,
                }
                open_plain_directory(&child)?
            }
            result => result?,
        };
        self.path.push(name);
        self.handles.push(handle);
        Ok(())
    }
}

fn check_side(side: &Side, parent: &Directory, name: &str, metadata: &Metadata) -> io::Result<()> {
    let path = parent.path.join(name);
    // Case on one side can differ on Windows. Resolve the spelling only after checking that
    // it names the same relative path, including the root and all of the parent components.
    if side.path != path {
        #[cfg(windows)]
        {
            use crate::utils::normalize_path;
            let spelling = |p: &Path| normalize_path(&p.to_string_lossy()).to_lowercase();
            if spelling(&path) != spelling(&side.path)
                || path.canonicalize()? != side.path.canonicalize()?
            {
                return Err(changed(&path));
            }
        }
        #[cfg(not(windows))]
        return Err(changed(&path));
    }
    let modified = Some(metadata_modified_time_unix_ms(metadata)).filter(|ms| *ms != 0);
    if side.is_link
        || is_link(metadata)
        || side.is_dir != metadata.is_dir()
        || (!side.is_dir && (!metadata.is_file() || metadata.len() != side.size))
        || modified != side.modified_ms
    {
        return Err(changed(&path));
    }
    Ok(())
}

fn open_parent(root: &Path, parent: &str, create: bool) -> io::Result<Directory> {
    let mut directory = Directory::root(root)?;
    if !parent.is_empty() {
        for name in parent.split('/') {
            directory.descend(name, create)?;
        }
    }
    Ok(directory)
}

fn entry_name<'a>(entry: &'a SelectedEntry, parent: &str) -> io::Result<&'a str> {
    let (relative_parent, name) = entry
        .relative_path
        .rsplit_once('/')
        .unwrap_or(("", &entry.relative_path));
    if relative_parent != parent || entry.relative_path.starts_with('/') {
        return Err(changed(Path::new(&entry.relative_path)));
    }
    validate_name(name)?;
    Ok(name)
}

fn check_source(entry: &SelectedEntry, source: &Directory, name: &str) -> io::Result<()> {
    let metadata = current_metadata(&source.child(name))?;
    check_side(&entry.source, source, name, &metadata)
}

/// Whether the target exists. It must still be missing or the compared item.
fn check_target(entry: &SelectedEntry, target: &Directory, name: &str) -> io::Result<bool> {
    match (current_metadata(&target.child(name)), &entry.target) {
        (Ok(meta), Some(side)) if side.is_dir == entry.source.is_dir => {
            check_side(side, target, name, &meta).map(|()| true)
        }
        (Err(error), None) if error.kind() == ErrorKind::NotFound => Ok(false),
        (Err(error), _) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Err(changed(&target.path.join(name))),
    }
}

impl ComparedGroup {
    /// Fails when the file `source`, its target in `destination` or one of their parents is no
    /// longer what was compared. The conflict dialog can stay open for long before the copy.
    pub(crate) fn check(&self, source: &Path, destination: &Path) -> io::Result<()> {
        let source_dir = open_parent(&self.source_root, &self.parent, false)?;
        let target_dir = open_parent(&self.target_root, &self.parent, false)?;
        if target_dir.path != destination {
            return Err(changed(destination));
        }
        // A large selection in one directory should not require scanning the whole group
        // again for each file and each replacement.
        let by_name = self.by_name.get_or_init(|| {
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| !entry.source.is_dir)
                .map(|(index, entry)| {
                    (
                        entry
                            .relative_path
                            .rsplit('/')
                            .next()
                            .unwrap_or_default()
                            .to_owned(),
                        index,
                    )
                })
                .collect()
        });
        let index = source
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| by_name.get(name))
            .ok_or_else(|| changed(source))?;
        let entry = &self.entries[*index];
        let name = entry_name(entry, &self.parent)?;
        if source_dir.path.join(name) != source {
            return Err(changed(source));
        }
        check_source(entry, &source_dir, name)?;
        check_target(entry, &target_dir, name).map(|_| ())
    }
}

#[cfg(test)]
impl ComparedGroup {
    /// The files `names` in `parent` of both roots, as a comparison reports them now.
    pub(crate) fn snapshot(source: &Path, target: &Path, parent: &str, names: &[&str]) -> Self {
        let side = |root: &Path, name: &str| {
            let path = root.join(parent).join(name);
            let meta = fs::symlink_metadata(&path).ok()?;
            Some(Side {
                path,
                is_dir: meta.is_dir(),
                is_link: is_link(&meta),
                size: meta.len(),
                modified_ms: Some(metadata_modified_time_unix_ms(&meta)),
            })
        };
        ComparedGroup {
            source_root: source.into(),
            target_root: target.into(),
            parent: parent.into(),
            by_name: OnceLock::new(),
            entries: names
                .iter()
                .map(|name| SelectedEntry {
                    relative_path: format!("{parent}/{name}").trim_start_matches('/').into(),
                    source: side(source, name).unwrap(),
                    target: side(target, name),
                })
                .collect(),
        }
    }
}

fn prepare_group(
    source_root: &Path,
    target_root: &Path,
    parent: &str,
    entries: &[SelectedEntry],
) -> io::Result<PreparedGroup> {
    if entries.is_empty() {
        return Err(io::Error::other("Select a comparison entry to copy"));
    }
    if source_root.canonicalize()? == target_root.canonicalize()? {
        return Err(io::Error::other("Select two distinct comparison folders"));
    }
    let source = open_parent(source_root, parent, false)?;
    let mut names = Vec::with_capacity(entries.len());
    for entry in entries {
        let name = entry_name(entry, parent)?;
        check_source(entry, &source, name)?;
        if entry.source.is_dir {
            let path = source.child(name);
            let folder = open_plain_directory(&path)?;
            if fs::read_dir(held_path(&folder, &path))?
                .next()
                .transpose()?
                .is_some()
            {
                return Err(io::Error::other(format!(
                    "Compare this folder separately to select its files: {}",
                    entry.source.path.display()
                )));
            }
        }
        names.push(name);
    }

    let create_parents = entries.iter().all(|e| e.target.is_none());
    let target = open_parent(target_root, parent, create_parents)?;
    let mut directories = Vec::new();
    let mut source_paths = Vec::new();
    for (name, entry) in names.into_iter().zip(entries) {
        if !check_target(entry, &target, name)? && entry.source.is_dir {
            directories.push(target.child(name));
        }
        if !entry.source.is_dir {
            source_paths.push(source.path.join(name));
        }
    }
    for path in &directories {
        fs::create_dir(path)?;
    }
    Ok(PreparedGroup {
        source_paths,
        destination_path: target.path,
        created_directories: directories.len(),
    })
}

#[tauri::command]
pub(crate) async fn prepare_folder_compare_copy(
    source_root: PathBuf,
    target_root: PathBuf,
    parent: String,
    entries: Vec<SelectedEntry>,
) -> Result<PreparedGroup, String> {
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    tauri::async_runtime::spawn_blocking(move || {
        prepare_group(&source_root, &target_root, &parent, &entries)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn side(path: &Path) -> Side {
        let meta = fs::symlink_metadata(path).unwrap();
        Side {
            path: path.into(),
            is_dir: meta.is_dir(),
            is_link: false,
            size: meta.len(),
            modified_ms: Some(crate::utils::metadata_modified_time_unix_ms(&meta)),
        }
    }

    fn entry(root: &Path, relative: &str) -> SelectedEntry {
        SelectedEntry {
            relative_path: relative.into(),
            source: side(&root.join(relative)),
            target: None,
        }
    }

    #[test]
    fn creates_parents_and_empty_folders_and_only_returns_selected_files() {
        let source = tempdir().unwrap();
        let target = tempdir().unwrap();
        fs::create_dir_all(source.path().join("sub/deep/empty")).unwrap();
        for name in ["a", "b"] {
            fs::write(source.path().join("sub/deep").join(name), name).unwrap();
        }
        let entries = [
            entry(source.path(), "sub/deep/empty"),
            entry(source.path(), "sub/deep/a"),
        ];
        let group = prepare_group(source.path(), target.path(), "sub/deep", &entries).unwrap();
        assert_eq!(group.source_paths, [source.path().join("sub/deep/a")]);
        assert_eq!(group.destination_path, target.path().join("sub/deep"));
        assert_eq!(group.created_directories, 1);
        assert!(group.destination_path.join("empty").is_dir());
        assert!(!group.destination_path.join("b").exists());
        let directory = entry(source.path(), "sub/deep");
        assert!(prepare_group(source.path(), target.path(), "sub", &[directory]).is_err());
    }

    #[test]
    fn rejects_traversal_mismatched_paths_and_changes_on_either_side() {
        let source = tempdir().unwrap();
        let target = tempdir().unwrap();
        fs::write(source.path().join("a"), "a").unwrap();
        fs::write(source.path().join("b"), "b").unwrap();
        for relative in ["/a", "../a", "./a", "sub//a", "b", ""] {
            let mut selected = entry(source.path(), "a");
            selected.relative_path = relative.into();
            assert!(prepare_group(source.path(), target.path(), "", &[selected]).is_err());
        }
        for parent in ["..", ".", "/"] {
            let mut selected = entry(source.path(), "a");
            selected.relative_path = format!("{parent}/a");
            assert!(prepare_group(source.path(), target.path(), parent, &[selected]).is_err());
        }
        let selected = entry(source.path(), "a");
        fs::write(source.path().join("a"), "changed").unwrap();
        assert!(prepare_group(source.path(), target.path(), "", &[selected]).is_err());
        let mut selected = entry(source.path(), "a");
        fs::write(target.path().join("a"), "new").unwrap();
        assert!(prepare_group(
            source.path(),
            target.path(),
            "",
            std::slice::from_ref(&selected)
        )
        .is_err());
        selected.target = Some(side(&target.path().join("a")));
        assert!(prepare_group(
            source.path(),
            target.path(),
            "",
            std::slice::from_ref(&selected)
        )
        .is_ok());
        fs::write(target.path().join("a"), "changed").unwrap();
        assert!(prepare_group(source.path(), target.path(), "", &[selected]).is_err());
        assert_eq!(fs::read(target.path().join("a")).unwrap(), b"changed");
    }

    #[test]
    fn refuses_a_link_in_either_parent_chain() {
        let source = tempdir().unwrap();
        let target = tempdir().unwrap();
        let outside = tempdir().unwrap();
        fs::create_dir(source.path().join("sub")).unwrap();
        fs::write(source.path().join("sub/a"), "a").unwrap();
        let link = target.path().join("sub");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        crate::link_operations::create_junction(outside.path(), &link, true).unwrap();
        let selected = entry(source.path(), "sub/a");
        assert!(prepare_group(source.path(), target.path(), "sub", &[selected]).is_err());
        assert!(!outside.path().join("a").exists());
        fs::write(outside.path().join("a"), "a").unwrap();
        let selected = entry(target.path(), "sub/a");
        assert!(prepare_group(target.path(), source.path(), "sub", &[selected]).is_err());
        let stale_folder = entry(target.path(), "sub");
        assert!(prepare_group(target.path(), source.path(), "", &[stale_folder]).is_err());
    }

    #[test]
    fn job_check_refuses_changes_new_folders_and_linked_parents() {
        let source = tempdir().unwrap();
        let target = tempdir().unwrap();
        let outside = tempdir().unwrap();
        for root in [source.path(), target.path()] {
            fs::create_dir(root.join("sub")).unwrap();
        }
        for name in ["a", "b"] {
            fs::write(source.path().join("sub").join(name), name).unwrap();
        }
        let destination = target.path().join("sub");
        fs::write(destination.join("b"), "old").unwrap();
        let group = ComparedGroup::snapshot(source.path(), target.path(), "sub", &["a", "b"]);
        let check = |name: &str| group.check(&source.path().join("sub").join(name), &destination);
        assert!(check("a").is_ok() && check("b").is_ok());
        assert!(check("c").is_err());
        assert!(group
            .check(&source.path().join("sub/a"), outside.path())
            .is_err());

        fs::create_dir(destination.join("a")).unwrap();
        assert!(check("a").is_err());
        fs::remove_dir(destination.join("a")).unwrap();
        fs::write(destination.join("b"), "changed").unwrap();
        assert!(check("b").is_err());
        fs::remove_file(destination.join("b")).unwrap();
        assert!(check("b").is_err());
        fs::write(source.path().join("sub/a"), "changed").unwrap();
        assert!(check("a").is_err());

        fs::write(source.path().join("sub/a"), "a").unwrap();
        let group = ComparedGroup::snapshot(source.path(), target.path(), "sub", &["a"]);
        let check = || group.check(&source.path().join("sub/a"), &destination);
        assert!(check().is_ok());
        fs::remove_dir(&destination).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &destination).unwrap();
        #[cfg(windows)]
        crate::link_operations::create_junction(outside.path(), &destination, true).unwrap();
        assert!(check().is_err());
    }

    #[test]
    fn rejects_an_empty_selection_and_identical_roots() {
        let source = tempdir().unwrap();
        let target = tempdir().unwrap();
        fs::create_dir(source.path().join("sub")).unwrap();
        assert!(prepare_group(source.path(), target.path(), "sub", &[]).is_err());
        assert!(!target.path().join("sub").exists());
        let selected = entry(source.path(), "sub");
        assert!(prepare_group(source.path(), source.path(), "", &[selected]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn rejects_device_and_stream_names_and_matches_existing_case() {
        for name in [
            ".. ",
            "con.txt",
            "lpt1",
            "COM¹.txt",
            "a:stream",
            "C:",
            "a\\b",
        ] {
            assert!(validate_name(name).is_err());
        }
        let source = tempdir().unwrap();
        let target = tempdir().unwrap();
        fs::write(source.path().join("README"), "source").unwrap();
        fs::write(target.path().join("readme"), "target").unwrap();
        let mut selected = entry(source.path(), "README");
        selected.target = Some(side(&target.path().join("readme")));
        assert!(prepare_group(source.path(), target.path(), "", &[selected]).is_ok());
    }
}
