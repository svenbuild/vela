// SPDX-License-Identifier: GPL-3.0-or-later

mod mounts;
mod watcher;

use super::{TrashEntry, TrashMutationResult};
use crate::{
    file_operations::{copy_symlink, rename_exclusive},
    system_integration::linux_fs::fd_path,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind, Read},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

pub(super) use watcher::{queue_mutation, watch};

static MUTATION: Mutex<()> = Mutex::new(());

struct TrashDirectory {
    path: PathBuf,
    top: PathBuf,
    files: File,
    info: Option<File>,
}

fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
}

fn open_parent(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY)
        .open(path)
}

fn user_directory(path: &Path) -> io::Result<Option<File>> {
    match open_directory(path) {
        Ok(dir) if dir.metadata()?.uid() == nix::unistd::Uid::current().as_raw() => Ok(Some(dir)),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn open_trash(
    parent: &File,
    name: &OsStr,
    path: PathBuf,
    top: &Path,
) -> io::Result<Option<TrashDirectory>> {
    let Some(root) = user_directory(&fd_path(parent).join(name))? else {
        return Ok(None);
    };
    let root = fd_path(&root);
    let Some(files) = user_directory(&root.join("files"))? else {
        return Ok(None);
    };
    let info_path = root.join("info");
    let info = user_directory(&info_path)?;
    if info.is_none() && fs::symlink_metadata(info_path).is_ok() {
        return Ok(None);
    }
    Ok(Some(TrashDirectory {
        path,
        top: top.to_owned(),
        files,
        info,
    }))
}

fn shared_trash(top: &File) -> io::Result<Option<File>> {
    let dir = open_directory(&fd_path(top).join(".Trash"))?;
    Ok((dir.metadata()?.mode() & libc::S_ISVTX != 0).then_some(dir))
}

fn home_data() -> Result<PathBuf, String> {
    dirs::data_dir().ok_or_else(|| "Could not locate the user's data directory".into())
}

fn trash_directories() -> Result<Vec<TrashDirectory>, String> {
    let data = home_data()?;
    let mut directories = Vec::new();
    let mut add = |path: PathBuf, result: io::Result<Option<TrashDirectory>>| match result {
        Ok(Some(dir)) => directories.push(dir),
        Ok(None) => {}
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
        Err(error) => log::warn!("Could not open trash directory {}: {error}", path.display()),
    };
    let home = data.join("Trash");
    // The data directory itself may be an XDG symlink. The actual trash directories may not.
    add(
        home.clone(),
        open_parent(&data).and_then(|parent| open_trash(&parent, OsStr::new("Trash"), home, &data)),
    );

    let uid = nix::unistd::Uid::current().as_raw().to_string();
    let private = format!(".Trash-{uid}");
    for mount in mounts::read()? {
        if mount.filesystem == "autofs" {
            continue;
        }
        let top = &mount.path;
        let Ok(parent) = open_directory(top) else {
            continue;
        };
        if let Ok(Some(shared)) = shared_trash(&parent) {
            let path = top.join(".Trash").join(&uid);
            add(
                path.clone(),
                open_trash(&shared, OsStr::new(&uid), path, top),
            );
        }
        let path = top.join(&private);
        add(
            path.clone(),
            open_trash(&parent, OsStr::new(&private), path, top),
        );
    }

    let mut seen = HashSet::new();
    directories.retain(|dir| {
        dir.files
            .metadata()
            .is_ok_and(|meta| seen.insert((meta.dev(), meta.ino())))
    });
    Ok(directories)
}

fn records(directories: Vec<TrashDirectory>) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    for directory in directories {
        let directory = Arc::new(directory);
        let mut read = || -> io::Result<_> {
            for entry in fs::read_dir(fd_path(&directory.files))? {
                let entry = entry?;
                let metadata = match fs::symlink_metadata(entry.path()) {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                };
                let name = entry.file_name();
                let id = format!(
                    "{}.{}.{}.{}.{}",
                    URL_SAFE_NO_PAD.encode(
                        directory
                            .path
                            .join("info")
                            .join(info_name(&name))
                            .as_os_str()
                            .as_bytes()
                    ),
                    metadata.dev(),
                    metadata.ino(),
                    metadata.ctime(),
                    metadata.ctime_nsec()
                );
                let info = directory.info.as_ref().and_then(|info| {
                    read_info(&fd_path(info).join(info_name(&name)), &directory.top)
                });
                items.push(Item {
                    directory: Arc::clone(&directory),
                    name,
                    id,
                    metadata,
                    info,
                });
            }
            Ok(())
        };
        read().map_err(|error| format!("{}: {error}", directory.path.display()))?;
    }
    Ok(items)
}

fn info_name(name: &OsStr) -> OsString {
    let mut info = name.to_owned();
    info.push(".trashinfo");
    info
}

struct TrashInfo {
    original_path: PathBuf,
    deletion_date: Option<i64>,
    modified: i64,
}

fn read_info(path: &Path, top: &Path) -> Option<TrashInfo> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    // Trash info contains a pathname and a timestamp, never a payload.
    let mut contents = String::new();
    file.take(64 * 1024).read_to_string(&mut contents).ok()?;
    let mut lines = contents.lines();
    if lines.next()?.trim() != "[Trash Info]" {
        return None;
    }
    let fields = lines.filter_map(|line| line.split_once('='));
    let field = |key| {
        fields
            .clone()
            .find(|(name, _)| name.trim() == key)
            .map(|(_, value)| value.trim())
    };
    let original_path = PathBuf::from(OsString::from_vec(
        urlencoding::decode_binary(field("Path")?.as_bytes()).into_owned(),
    ));
    if original_path.file_name().is_none()
        || original_path.as_os_str().as_bytes().contains(&0)
        || (original_path.is_relative()
            && original_path
                .components()
                .any(|component| component == Component::ParentDir))
    {
        return None;
    }
    let deletion_date = match field("DeletionDate") {
        Some(date) => {
            let local = jiff::civil::DateTime::strptime("%Y-%m-%dT%H:%M:%S", date).ok()?;
            let timezone = jiff::tz::TimeZone::system();
            let timestamp = timezone.to_ambiguous_timestamp(local);
            if matches!(timestamp.offset(), jiff::tz::AmbiguousOffset::Gap { .. }) {
                return None;
            }
            Some(timestamp.earlier().ok()?.as_second())
        }
        None => None,
    };
    Some(TrashInfo {
        original_path: top.join(original_path),
        deletion_date,
        modified: metadata
            .mtime()
            .saturating_mul(1_000_000_000)
            .saturating_add(metadata.mtime_nsec()),
    })
}

struct Item {
    directory: Arc<TrashDirectory>,
    name: OsString,
    id: String,
    metadata: Metadata,
    info: Option<TrashInfo>,
}

impl Item {
    fn payload(&self) -> PathBuf {
        fd_path(&self.directory.files).join(&self.name)
    }

    fn entry(self) -> TrashEntry {
        let item_count = if self.metadata.is_dir() {
            fs::read_dir(self.payload())
                .ok()
                .map(|entries| entries.count())
        } else {
            None
        };
        let original_path = self
            .info
            .as_ref()
            .map(|info| info.original_path.to_string_lossy().into_owned());
        let name = self
            .info
            .as_ref()
            .and_then(|info| info.original_path.file_name())
            .unwrap_or(&self.name);
        TrashEntry {
            id: self.id,
            name: name.to_string_lossy().into_owned(),
            original_path,
            deletion_date: self.info.as_ref().and_then(|info| info.deletion_date),
            size: (!self.metadata.is_dir()).then(|| self.metadata.size()),
            item_count,
            is_dir: self.metadata.is_dir(),
        }
    }

    fn remove_info(&self) -> io::Result<()> {
        if let Some(info) = &self.directory.info {
            match fs::remove_file(fd_path(info).join(info_name(&self.name))) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    fn verify_payload(&self) -> io::Result<()> {
        let current = fs::symlink_metadata(self.payload())?;
        if current.ino() == self.metadata.ino() && current.dev() == self.metadata.dev() {
            Ok(())
        } else {
            Err(io::Error::other("The trash payload has changed"))
        }
    }

    fn purge(&self) -> io::Result<()> {
        self.verify_payload()?;
        remove_payload(&self.payload(), &self.metadata)?;
        self.remove_info()
    }

    fn restore(&self) -> Result<Option<String>, String> {
        let info = self
            .info
            .as_ref()
            .ok_or("The original location of this trash item is unknown")?;
        let original = &info.original_path;
        match self
            .verify_payload()
            .and_then(|()| restore_payload(&self.payload(), original))
        {
            Ok(()) => self.remove_info().map(|()| None),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Ok(Some(original.to_string_lossy().into_owned()));
            }
            Err(error) => Err(error),
        }
        .map_err(|error| format!("{}: {error}", original.display()))
    }
}

fn remove_payload(path: &Path, metadata: &Metadata) -> io::Result<()> {
    if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn restore_payload(source: &Path, destination: &Path) -> io::Result<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("Missing restore directory"))?;
    fs::create_dir_all(parent)?;
    let parent = open_parent(parent)?;
    let target = fd_path(&parent).join(
        destination
            .file_name()
            .ok_or_else(|| io::Error::other("Missing restore filename"))?,
    );
    match rename_exclusive(source, &target) {
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            restore_across_filesystems(source, &target)
        }
        result => result,
    }
}

fn restore_across_filesystems(source: &Path, target: &Path) -> io::Result<()> {
    let staging = tempfile::Builder::new()
        .prefix(".vela-restore-")
        .tempdir_in(target.parent().unwrap())?;
    let payload = staging.path().join("payload");
    let metadata = fs::symlink_metadata(source)?;
    let mut directories = Vec::new();
    let commit = copy_payload(source, &payload, &metadata, &mut directories)
        .and_then(|()| rename_exclusive(&payload, target));
    if let Err(error) = commit {
        // Restore write access in the private staging area so it can also remove read-only folders.
        for directory in directories {
            let _ = fs::set_permissions(directory, fs::Permissions::from_mode(0o700));
        }
        return Err(error);
    }
    remove_payload(source, &metadata)
}

fn copy_payload(
    source: &Path,
    destination: &Path,
    metadata: &Metadata,
    directories: &mut Vec<PathBuf>,
) -> io::Result<()> {
    if metadata.is_symlink() {
        copy_symlink(source, destination)?;
    } else if metadata.is_dir() {
        fs::create_dir(destination)?;
        directories.push(destination.to_owned());
        let directory = open_directory(source)?;
        for entry in fs::read_dir(fd_path(&directory))? {
            let entry = entry?;
            copy_payload(
                &entry.path(),
                &destination.join(entry.file_name()),
                &fs::symlink_metadata(entry.path())?,
                directories,
            )?;
        }
        fs::set_permissions(destination, metadata.permissions())?;
    } else if metadata.is_file() {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(source)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("Trash payload changed during restore"));
        }
        fs::copy(fd_path(&file), destination)?;
    } else {
        return Err(io::Error::other(
            "Cannot copy this type of file across filesystems",
        ));
    }
    Ok(())
}

pub(super) fn list_entries() -> Result<Vec<TrashEntry>, String> {
    let mut entries: Vec<_> = records(trash_directories()?)?
        .into_iter()
        .map(Item::entry)
        .collect();
    entries.sort_unstable_by(|a, b| {
        b.deletion_date
            .cmp(&a.deletion_date)
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(entries)
}

pub(super) fn count() -> Result<usize, String> {
    records(trash_directories()?).map(|items| items.len())
}

pub(super) fn mutate(
    ids: Vec<String>,
    restoring: bool,
) -> Result<Vec<TrashMutationResult>, String> {
    let mut items: HashMap<_, _> = records(trash_directories()?)?
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(ids
        .into_iter()
        .map(|id| {
            let result = match items.remove(&id) {
                Some(item) if restoring => item.restore(),
                Some(item) => item
                    .purge()
                    .map(|()| None)
                    .map_err(|error| format!("{}: {error}", item.name.to_string_lossy())),
                None => Err("This item is no longer in the trash".into()),
            };
            match result {
                Ok(Some(path)) => TrashMutationResult::Conflict { id, path },
                Ok(None) => TrashMutationResult::Done { id },
                Err(message) => TrashMutationResult::Error { id, message },
            }
        })
        .collect())
}

pub(super) fn empty() -> Result<(), String> {
    purge_items(records(trash_directories()?)?)
}

fn purge_items(items: Vec<Item>) -> Result<(), String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let mut errors = Vec::new();
    for item in items {
        if let Err(error) = item.purge() {
            errors.push(format!("{}: {error}", item.name.to_string_lossy()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

pub(crate) fn restore_paths(paths: Vec<String>) -> Result<(), String> {
    let items =
        crate::delete_job::select_trashed_items(records(trash_directories()?)?, &paths, |item| {
            item.info
                .as_ref()
                .map(|info| (info.original_path.clone(), info.modified))
        })?;
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    for item in items {
        if let Some(path) = item.restore()? {
            return Err(format!("Path already exists: {path}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
