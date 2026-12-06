// SPDX-License-Identifier: GPL-3.0-or-later

mod mounts;
mod watcher;

use super::{check_restore_destination, TrashEntry, TrashMutationResult};
use crate::{
    file_operations::{copy_symlink, rename_exclusive},
    system_integration::linux_fs::{fd_path, mount_id, open_entry},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata, OpenOptions},
    io::{self, ErrorKind, Read},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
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
    mount: u64,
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

fn require_mount(file: &File, mount: u64) -> io::Result<()> {
    if mount_id(file)? == mount {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(libc::EXDEV))
    }
}

fn user_directory(path: &Path, mount: u64) -> io::Result<Option<File>> {
    match open_directory(path) {
        Ok(dir) => {
            require_mount(&dir, mount)?;
            Ok((dir.metadata()?.uid() == nix::unistd::Uid::current().as_raw()).then_some(dir))
        }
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
    let mount = mount_id(parent)?;
    let Some(root) = user_directory(&fd_path(parent).join(name), mount)? else {
        return Ok(None);
    };
    let Some(files) = user_directory(&fd_path(&root).join("files"), mount)? else {
        return Ok(None);
    };
    let info_path = fd_path(&root).join("info");
    let info = user_directory(&info_path, mount)?;
    if info.is_none() {
        match fs::symlink_metadata(info_path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => return Ok(None),
        }
    }
    Ok(Some(TrashDirectory {
        path,
        top: top.to_owned(),
        files,
        info,
        mount,
    }))
}

fn shared_trash(top: &File) -> io::Result<Option<File>> {
    let dir = open_directory(&fd_path(top).join(".Trash"))?;
    require_mount(&dir, mount_id(top)?)?;
    Ok((dir.metadata()?.mode() & libc::S_ISVTX != 0).then_some(dir))
}

fn log_open_failure(path: &Path, error: io::Error) {
    if !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
        log::warn!("Could not open trash directory {}: {error}", path.display());
    }
}

struct TrashDiscovery {
    home: Option<PathBuf>,
    directories: Vec<TrashDirectory>,
}

fn discover(mounts: &[mounts::Mount]) -> TrashDiscovery {
    let is_local = |path: &Path| {
        !mounts
            .iter()
            .any(|mount| mount.remote() && path.starts_with(&mount.path))
    };
    let home = dirs::data_dir().filter(|path| is_local(path));
    let mut directories = Vec::new();
    let mut add = |parent: &File, top: &Path, path: PathBuf| {
        let name = path.file_name().unwrap().to_owned();
        match open_trash(parent, &name, path.clone(), top) {
            Ok(Some(dir)) => directories.push(dir),
            Ok(None) => {}
            Err(error) => log_open_failure(&path, error),
        }
    };

    if let Some(data) = &home {
        match open_parent(data) {
            Ok(parent) => add(&parent, data, data.join("Trash")),
            Err(error) => log_open_failure(data, error),
        }
    }

    let uid = nix::unistd::Uid::current().as_raw().to_string();
    let private = format!(".Trash-{uid}");
    for mount in mounts
        .iter()
        .filter(|mount| mount.local() && is_local(&mount.path))
    {
        let top = &mount.path;
        let parent = match open_directory(top) {
            Ok(parent) => parent,
            Err(error) => {
                log_open_failure(top, error);
                continue;
            }
        };
        match shared_trash(&parent) {
            Ok(Some(shared)) => add(&shared, top, top.join(".Trash").join(&uid)),
            Ok(None) => {}
            Err(error) => log_open_failure(&top.join(".Trash"), error),
        }
        add(&parent, top, top.join(&private));
    }

    let mut seen = HashSet::new();
    directories.retain(|dir| {
        dir.files
            .metadata()
            .is_ok_and(|meta| seen.insert((meta.dev(), meta.ino())))
    });
    TrashDiscovery { home, directories }
}

fn trash_directories() -> Result<Vec<TrashDirectory>, String> {
    Ok(discover(&mounts::read()?).directories)
}

fn read_payloads(directory: &TrashDirectory, mut visit: impl FnMut(fs::DirEntry)) {
    let entries = match fs::read_dir(fd_path(&directory.files)) {
        Ok(entries) => entries,
        Err(error) => {
            log_open_failure(&directory.path, error);
            return;
        }
    };
    for entry in entries {
        match entry {
            Ok(entry) => visit(entry),
            Err(error) => log_open_failure(&directory.path, error),
        }
    }
}

fn records(directories: Vec<TrashDirectory>, include_info: bool) -> Vec<Item> {
    let mut items = Vec::new();
    for directory in directories {
        let directory = Arc::new(directory);
        read_payloads(&directory, |entry| {
            let metadata = match fs::symlink_metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error) => {
                    log_open_failure(&directory.path.join("files").join(entry.file_name()), error);
                    return;
                }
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
            let info = if include_info {
                directory.info.as_ref().and_then(|info| {
                    read_info(&fd_path(info).join(info_name(&name)), &directory.top)
                })
            } else {
                None
            };
            items.push(Item {
                directory: Arc::clone(&directory),
                name,
                id,
                metadata,
                info,
            });
        });
    }
    items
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
        let item_count = self
            .metadata
            .is_dir()
            .then(|| {
                let directory = open_directory(&self.payload()).ok()?;
                require_mount(&directory, self.directory.mount).ok()?;
                fs::read_dir(fd_path(&directory))
                    .ok()
                    .map(|entries| entries.count())
            })
            .flatten();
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

    fn with_claim(
        &self,
        use_payload: impl FnOnce(&Path) -> io::Result<Vec<String>>,
    ) -> io::Result<Vec<String>> {
        let source = self.payload();
        let (before, metadata) = open_entry(&source)?;
        require_mount(&before, self.directory.mount)?;
        if (
            metadata.dev(),
            metadata.ino(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ) != (
            self.metadata.dev(),
            self.metadata.ino(),
            self.metadata.ctime(),
            self.metadata.ctime_nsec(),
        ) {
            return Err(io::Error::other("The trash payload has changed"));
        }

        let (private, directory) =
            private_directory(&fd_path(&self.directory.files), ".vela-trash-")?;
        let claimed = fd_path(&directory).join(&self.name);
        let mut warnings = Vec::new();
        let moved = rename_payload(&source, &claimed, &before, &mut warnings);
        let was_moved = moved.is_ok();
        let result = moved.and_then(|()| {
            let (file, metadata) = open_entry(&claimed)?;
            require_mount(&file, self.directory.mount)?;
            if metadata.dev() != self.metadata.dev() || metadata.ino() != self.metadata.ino() {
                return Err(io::Error::other("The trash payload has changed"));
            }
            use_payload(&claimed)
        });

        if was_moved
            && !matches!(
                fs::symlink_metadata(&claimed),
                Err(error) if error.kind() == ErrorKind::NotFound
            )
        {
            let put_back = open_entry(&claimed).and_then(|(file, _)| {
                require_mount(&file, self.directory.mount)?;
                rename_payload(&claimed, &source, &file, &mut warnings)
            });
            if let Err(error) = put_back {
                if error.kind() != ErrorKind::NotFound {
                    let recovery = self
                        .directory
                        .path
                        .join("files")
                        .join(private.file_name().unwrap())
                        .join(&self.name);
                    let message = format!(
                        "Could not put the payload back: {error}. It is at {}",
                        recovery.display()
                    );
                    if let Err(failure) = result {
                        return Err(io::Error::other(format!("{failure}. {message}")));
                    }
                    warnings.push(message);
                }
            }
        }
        if let Err(error) = fs::remove_dir(&private) {
            log::warn!("Could not remove the trash working directory: {error}");
        }
        result.map(|restored| {
            warnings.extend(restored);
            warnings
        })
    }

    fn purge(&self) -> io::Result<()> {
        self.with_claim(|path| remove_payload(path, self.directory.mount).map(|()| Vec::new()))?;
        self.remove_info()
    }

    fn restore(&self) -> Result<Restore, String> {
        let info = self
            .info
            .as_ref()
            .ok_or("The original location of this trash item is unknown")?;
        let original = &info.original_path;
        let result = check_restore_destination(original).and_then(|()| {
            self.with_claim(|source| restore_payload(source, original, self.directory.mount))
        });
        match result {
            Ok(mut warnings) => {
                if fs::symlink_metadata(self.payload()).is_err() {
                    if let Err(error) = self.remove_info() {
                        warnings.push(format!("Could not remove trash information: {error}"));
                    }
                }
                Ok(Restore::Done(warnings))
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                Ok(Restore::Conflict(original.to_string_lossy().into_owned()))
            }
            Err(error) => Err(format!("{}: {error}", original.display())),
        }
    }
}

enum Restore {
    Done(Vec<String>),
    Conflict(String),
}

fn private_directory(parent: &Path, prefix: &str) -> io::Result<(PathBuf, File)> {
    let private = tempfile::Builder::new()
        .prefix(prefix)
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?
        .keep();
    let open = (|| {
        let directory = open_directory(&private)?;
        require_mount(&directory, mount_id(&open_parent(parent)?)?)?;
        if directory.metadata()?.uid() != nix::unistd::Uid::current().as_raw() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        fs::set_permissions(fd_path(&directory), fs::Permissions::from_mode(0o700))?;
        // A shared parent can supply a default ACL for newly created children.
        let path = fd_path(&directory);
        if let Err(error) = xattr::remove_deref(path, "system.posix_acl_default") {
            if !matches!(error.raw_os_error(), Some(libc::ENODATA | libc::EOPNOTSUPP)) {
                return Err(error);
            }
        }
        Ok(directory)
    })();
    if open.is_err() {
        let _ = fs::remove_dir(&private);
    }
    Ok((private, open?))
}

fn remove_payload(path: &Path, mount: u64) -> io::Result<()> {
    let (entry, metadata) = open_entry(path)?;
    require_mount(&entry, mount)?;
    if !metadata.is_dir() {
        return fs::remove_file(path);
    }

    let dir = fd_path(&entry);
    let mode = metadata.mode() & 0o7777;
    if mode & 0o700 != 0o700 {
        fs::set_permissions(&dir, fs::Permissions::from_mode(mode | 0o700))?;
    }
    let result = (|| {
        for child in fs::read_dir(&dir)? {
            remove_payload(&child?.path(), mount)?;
        }
        fs::remove_dir(path)
    })();
    if result.is_err() && mode & 0o700 != 0o700 {
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(mode));
    }
    result
}

fn rename_payload(
    source: &Path,
    target: &Path,
    file: &File,
    warnings: &mut Vec<String>,
) -> io::Result<()> {
    let result = rename_exclusive(source, target);
    if !matches!(&result, Err(error) if error.kind() == ErrorKind::PermissionDenied) {
        return result;
    }

    // Moving a directory to a different parent can require write access to update its "..".
    let metadata = file.metadata()?;
    let mode = metadata.mode() & 0o7777;
    if !metadata.is_dir() || mode & 0o200 != 0 {
        return result;
    }
    let pinned = fd_path(file);
    fs::set_permissions(&pinned, fs::Permissions::from_mode(mode | 0o200))?;
    let moved = rename_exclusive(source, target);
    if let Err(error) = fs::set_permissions(pinned, fs::Permissions::from_mode(mode)) {
        log::warn!("Could not restore directory permissions: {error}");
        warnings.push(format!("Could not restore directory permissions: {error}"));
    }
    moved
}

fn restore_payload(source: &Path, destination: &Path, mount: u64) -> io::Result<Vec<String>> {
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
    let (file, _) = open_entry(source)?;
    require_mount(&file, mount)?;
    let mut warnings = Vec::new();
    match rename_payload(source, &target, &file, &mut warnings) {
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            warnings.extend(restore_across_filesystems(source, &target, mount)?);
            Ok(warnings)
        }
        Ok(()) => Ok(warnings),
        Err(error) => Err(error),
    }
}

fn restore_across_filesystems(source: &Path, target: &Path, mount: u64) -> io::Result<Vec<String>> {
    let (staging, directory) = private_directory(target.parent().unwrap(), ".vela-restore-")?;
    let target_mount = mount_id(&directory)?;
    let payload = fd_path(&directory).join("payload");
    let mut warnings = Vec::new();
    let commit = (|| {
        let mut staged = Vec::new();
        copy_payload(source, &payload, mount, &mut staged, &mut warnings)?;
        for entry in staged {
            entry.apply(&mut warnings)?;
        }
        let (file, _) = open_entry(&payload)?;
        require_mount(&file, target_mount)?;
        rename_payload(&payload, target, &file, &mut warnings)
    })();

    if let Err(error) = commit {
        if let Err(cleanup) = remove_payload(&payload, target_mount) {
            if cleanup.kind() != ErrorKind::NotFound {
                log::warn!("Could not remove the incomplete restore: {cleanup}");
            }
        }
        let _ = fs::remove_dir(staging);
        return Err(error);
    }
    if let Err(error) = remove_payload(source, mount) {
        warnings.push(format!("Could not remove the trash payload: {error}"));
    }
    if let Err(error) = fs::remove_dir(staging) {
        warnings.push(format!(
            "Could not remove the restore working directory: {error}"
        ));
    }
    Ok(warnings)
}

struct StagedMetadata {
    path: PathBuf,
    mode: Option<fs::Permissions>,
    timestamps: [libc::timespec; 2],
    attributes: Vec<(OsString, Vec<u8>)>,
}

impl StagedMetadata {
    fn apply(self, warnings: &mut Vec<String>) -> io::Result<()> {
        for (name, value) in self.attributes {
            if let Err(error) = xattr::set(&self.path, name, &value) {
                metadata_warning(warnings, "extended attributes", error);
            }
        }
        if let Some(mode) = self.mode {
            fs::set_permissions(&self.path, mode)?;
        }
        let name = std::ffi::CString::new(self.path.as_os_str().as_bytes())?;
        if unsafe {
            libc::utimensat(
                libc::AT_FDCWD,
                name.as_ptr(),
                self.timestamps.as_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
        {
            metadata_warning(warnings, "timestamps", io::Error::last_os_error());
        }
        Ok(())
    }
}

fn metadata_warning(warnings: &mut Vec<String>, kind: &str, error: io::Error) {
    let message = format!("Could not preserve {kind}: {error}");
    if !warnings.contains(&message) {
        warnings.push(message);
    }
}

fn copy_payload(
    source: &Path,
    destination: &Path,
    mount: u64,
    staged: &mut Vec<StagedMetadata>,
    warnings: &mut Vec<String>,
) -> io::Result<()> {
    let (entry, metadata) = open_entry(source)?;
    require_mount(&entry, mount)?;
    let pinned = fd_path(&entry);
    let symlink = metadata.is_symlink();
    if symlink {
        copy_symlink(source, destination)?;
    } else if metadata.is_dir() {
        fs::DirBuilder::new().mode(0o700).create(destination)?;
        fs::set_permissions(destination, fs::Permissions::from_mode(0o700))?;
        for child in fs::read_dir(&pinned)? {
            let child = child?;
            copy_payload(
                &child.path(),
                &destination.join(child.file_name()),
                mount,
                staged,
                warnings,
            )?;
        }
    } else if metadata.is_file() {
        let mut input = File::open(&pinned)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(destination)?;
        output.set_permissions(fs::Permissions::from_mode(0o600))?;
        io::copy(&mut input, &mut output)?;
    } else {
        return Err(io::Error::other(
            "Cannot copy this type of file across filesystems",
        ));
    }

    let mut attributes = Vec::new();
    let names = if symlink {
        xattr::list(source)
    } else {
        xattr::list_deref(&pinned)
    };
    match names {
        Ok(names) => {
            for name in names {
                let value = if symlink {
                    xattr::get(source, &name)
                } else {
                    xattr::get_deref(&pinned, &name)
                };
                match value {
                    Ok(Some(value)) => attributes.push((name, value)),
                    Ok(None) => {}
                    Err(error) => metadata_warning(warnings, "extended attributes", error),
                }
            }
        }
        Err(error) => metadata_warning(warnings, "extended attributes", error),
    }

    staged.push(StagedMetadata {
        path: destination.to_owned(),
        mode: (!symlink).then(|| metadata.permissions()),
        attributes,
        timestamps: [
            libc::timespec {
                tv_sec: metadata.atime() as _,
                tv_nsec: metadata.atime_nsec() as _,
            },
            libc::timespec {
                tv_sec: metadata.mtime() as _,
                tv_nsec: metadata.mtime_nsec() as _,
            },
        ],
    });
    Ok(())
}

pub(super) fn list_entries() -> Result<Vec<TrashEntry>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let mut entries: Vec<_> = records(trash_directories()?, true)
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
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let mut count = 0;
    for directory in trash_directories()? {
        read_payloads(&directory, |_| count += 1);
    }
    Ok(count)
}

pub(super) fn mutate(
    ids: Vec<String>,
    restoring: bool,
) -> Result<Vec<TrashMutationResult>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let mut items: HashMap<_, _> = records(trash_directories()?, restoring)
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();
    Ok(ids
        .into_iter()
        .map(|id| match items.remove(&id) {
            Some(item) if restoring => restore_result(id, item.restore()),
            Some(item) => match item.purge() {
                Ok(()) => TrashMutationResult::done(id, Vec::new()),
                Err(error) => TrashMutationResult::Error {
                    id,
                    message: format!("{}: {error}", item.name.to_string_lossy()),
                },
            },
            None => TrashMutationResult::Error {
                id,
                message: "This item is no longer in the trash".into(),
            },
        })
        .collect())
}

pub(super) fn empty() -> Result<(), String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    purge_items(records(trash_directories()?, false))
}

fn purge_items(items: Vec<Item>) -> Result<(), String> {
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

fn restore_result(id: String, result: Result<Restore, String>) -> TrashMutationResult {
    match result {
        Ok(Restore::Done(warnings)) => TrashMutationResult::done(id, warnings),
        Ok(Restore::Conflict(path)) => TrashMutationResult::Conflict { id, path },
        Err(message) => TrashMutationResult::Error { id, message },
    }
}

pub(crate) fn restore_paths(paths: Vec<String>) -> Result<Vec<TrashMutationResult>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    restore_selected(paths, records(trash_directories()?, true))
}

fn restore_selected(
    paths: Vec<String>,
    records: Vec<Item>,
) -> Result<Vec<TrashMutationResult>, String> {
    let items = crate::delete_job::select_trashed_items(records, &paths, |item| {
        item.info
            .as_ref()
            .map(|info| (info.original_path.clone(), info.modified))
    })?;
    super::restore_batch(paths, items, |id, item| restore_result(id, item.restore()))
}

#[cfg(test)]
mod tests;
