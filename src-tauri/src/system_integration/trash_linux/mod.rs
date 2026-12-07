// SPDX-License-Identifier: GPL-3.0-or-later

mod watcher;

use super::{check_restore_destination, TrashEntry, TrashMutationResult};
use crate::{
    dir_reader::mount::{read_linux_mounts, LinuxMount},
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
    time::Duration,
};

pub(super) use watcher::Watch;

static MUTATION: Mutex<()> = Mutex::new(());
const CLAIM_PREFIX: &str = ".vela-trash-";
const STAGING_PREFIX: &str = ".vela-restore-";
const CLAIM_RANDOM_BYTES: usize = 16;
const LEGACY_CLAIM_RANDOM_BYTES: usize = 6;
// Other file managers can publish .trashinfo before moving the payload.
const ORPHAN_INFO_GRACE: Duration = Duration::from_secs(60);

struct TrashDirectory {
    path: PathBuf,
    top: PathBuf,
    root: File,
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
    let Some(root) = user_directory(&fd_path(parent).join(name), mount_id(parent)?)? else {
        return Ok(None);
    };
    open_trash_root(root, path, top)
}

fn open_trash_root(root: File, path: PathBuf, top: &Path) -> io::Result<Option<TrashDirectory>> {
    let mount = mount_id(&root)?;
    if root.metadata()?.uid() != nix::unistd::Uid::current().as_raw() {
        return Ok(None);
    }
    let Some(files) = user_directory(&fd_path(&root).join("files"), mount)? else {
        return Ok(None);
    };
    let info = match open_info_directory(&root, mount) {
        Ok(info) => info,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(Some(TrashDirectory {
        path,
        top: top.to_owned(),
        root,
        files,
        info,
        mount,
    }))
}

fn open_info_directory(root: &File, mount: u64) -> io::Result<Option<File>> {
    let path = fd_path(root).join("info");
    let info = user_directory(&path, mount)?;
    if info.is_none() {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(ErrorKind::PermissionDenied.into()),
        }
    }
    Ok(info)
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

fn discover(mounts: &[LinuxMount]) -> TrashDiscovery {
    let home = dirs::data_dir();
    let mut directories = Vec::new();
    if let Some(data) = &home {
        let path = data.join("Trash");
        match open_parent(&path).and_then(|root| open_trash_root(root, path.clone(), data)) {
            Ok(Some(dir)) => directories.push(dir),
            Ok(None) => {}
            Err(error) => log_open_failure(&path, error),
        }
    }

    let mut add = |parent: &File, top: &Path, path: PathBuf| {
        let name = path.file_name().unwrap();
        match open_trash(parent, name, path.clone(), top) {
            Ok(Some(dir)) => directories.push(dir),
            Ok(None) => {}
            Err(error) => log_open_failure(&path, error),
        }
    };

    let uid = nix::unistd::Uid::current().as_raw().to_string();
    let private = format!(".Trash-{uid}");
    for mount in mounts.iter().filter(|mount| mount.supports_volume_trash()) {
        let top = &mount.path;
        let parent = match open_directory(top) {
            Ok(parent) => parent,
            Err(error) => {
                log_open_failure(top, error);
                continue;
            }
        };
        if require_mount(&parent, mount.id).is_err() {
            continue;
        }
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

pub(crate) fn delete(path: &Path) -> Result<(), String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    let source_mount = open_entry(path)
        .and_then(|(file, _)| mount_id(&file))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !read_linux_mounts()?
        .iter()
        .any(|mount| mount.id == source_mount && mount.supports_volume_trash())
    {
        let home = dirs::data_dir()
            .ok_or("Could not locate the home Trash")?
            .join("Trash");
        let mut home_mount = None;
        for ancestor in home.ancestors() {
            match open_parent(ancestor).and_then(|dir| mount_id(&dir)) {
                Ok(id) => {
                    home_mount = Some(id);
                    break;
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", ancestor.display())),
            }
        }
        if home_mount != Some(source_mount) {
            return Err(
                "Trash is unavailable on this filesystem. The item was not deleted.".into(),
            );
        }
    }
    trash::delete(path).map_err(crate::utils::format_trash_error)
}

fn trash_directories() -> Result<Vec<TrashDirectory>, String> {
    Ok(discover(&read_linux_mounts()?).directories)
}

fn readable_directories() -> Result<Vec<TrashDirectory>, String> {
    let directories = trash_directories()?;
    recover_if_idle(&directories);
    Ok(directories)
}

fn recover_if_idle(directories: &[TrashDirectory]) {
    // A busy mutation owns its claims. Readers can still show the other items.
    if let Ok(_guard) = MUTATION.try_lock().or_else(|error| match error {
        std::sync::TryLockError::Poisoned(error) => Ok(error.into_inner()),
        error => Err(error),
    }) {
        recover_claims(directories);
    }
}

fn is_claim(directory: &TrashDirectory, entry: &fs::DirEntry) -> bool {
    let name = entry.file_name();
    let Some(suffix) = name.as_bytes().strip_prefix(CLAIM_PREFIX.as_bytes()) else {
        return false;
    };
    if !matches!(suffix.len(), CLAIM_RANDOM_BYTES | LEGACY_CLAIM_RANDOM_BYTES)
        || !suffix.iter().all(u8::is_ascii_alphanumeric)
        || !entry.file_type().is_ok_and(|kind| kind.is_dir())
        || directory.info.as_ref().is_some_and(|info| {
            fd_path(info)
                .join(info_name(&name))
                .symlink_metadata()
                .is_ok()
        })
    {
        return false;
    }
    suffix.len() == CLAIM_RANDOM_BYTES || legacy_claim_info(directory, entry).is_some()
}

fn payload_info(directory: &TrashDirectory, name: &OsStr) -> Option<TrashInfo> {
    read_info(
        &fd_path(directory.info.as_ref()?).join(info_name(name)),
        &directory.top,
    )
}

fn legacy_claim_info(directory: &TrashDirectory, entry: &fs::DirEntry) -> Option<TrashInfo> {
    // Old claims used tempfile's six-character suffix without any other marker.
    let work = open_directory(&entry.path()).ok()?;
    check_private(&work, directory.mount).ok()?;
    let mut children = fs::read_dir(fd_path(&work)).ok()?;
    let child = children.next()?.ok()?;
    if children.next().is_some() {
        return None;
    }
    payload_info(directory, &child.file_name())
}

fn visit_entries(path: &Path, mut visit: impl FnMut(fs::DirEntry)) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        visit(entry?);
    }
    Ok(())
}

fn read_payloads(directory: &TrashDirectory, mut visit: impl FnMut(fs::DirEntry)) {
    if let Err(error) = visit_entries(&fd_path(&directory.files), |entry| {
        if !is_claim(directory, &entry) {
            visit(entry);
        }
    }) {
        log_open_failure(&directory.path, error);
    }
}

fn recover_claim(directory: &TrashDirectory, entry: &fs::DirEntry) -> io::Result<()> {
    let work = open_directory(&entry.path())?;
    check_private(&work, directory.mount)?;
    let mut children = fs::read_dir(fd_path(&work))?;
    let Some(child) = children.next().transpose()? else {
        return fs::remove_dir(entry.path());
    };
    let name = child.file_name();
    if children.next().is_some() {
        return Err(io::Error::other(
            "Unexpected contents in a trash working directory",
        ));
    }
    let (file, _) = open_entry(&child.path())?;
    require_mount(&file, directory.mount)?;
    let claim = entry.file_name();
    if claim.as_bytes().len() == CLAIM_PREFIX.len() + CLAIM_RANDOM_BYTES {
        if let Some(info) = payload_info(directory, &name) {
            if let Err(error) = remove_stale_staging(&info.original_path, &claim) {
                log::warn!(
                    "Could not remove the incomplete restore for {}: {error}",
                    info.original_path.display()
                );
            }
        }
    }
    let target = fd_path(&directory.files).join(&name);
    rename_payload(&child.path(), &target, &file, false, &mut Vec::new())?;
    fs::remove_dir(entry.path())
}

fn remove_stale_staging(destination: &Path, claim: &OsStr) -> io::Result<()> {
    let Some(parent) = destination.parent() else {
        return Ok(());
    };
    let parent = match open_parent(parent) {
        Ok(parent) => parent,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let path = fd_path(&parent).join(staging_name(claim));
    let staging = match open_directory(&path) {
        Ok(staging) => staging,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mount = mount_id(&parent)?;
    check_private(&staging, mount)?;
    let payload = fd_path(&staging).join("payload");
    match remove_payload(&payload, mount) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        result => result?,
    }
    fs::remove_dir(path)
}

fn recover_claims(directories: &[TrashDirectory]) {
    for directory in directories {
        recover_directory(directory);
    }
}

fn recover_directory(directory: &TrashDirectory) -> bool {
    let mut complete = true;
    if let Err(error) = visit_entries(&fd_path(&directory.files), |entry| {
        if is_claim(directory, &entry) {
            if let Err(error) = recover_claim(directory, &entry) {
                complete = false;
                log_open_failure(&directory.path.join("files").join(entry.file_name()), error);
            }
        }
    }) {
        log_open_failure(&directory.path, error);
        return false;
    }
    complete
}

fn remove_orphan_info(directory: &TrashDirectory) -> io::Result<()> {
    let Some(info) = &directory.info else {
        return Ok(());
    };
    let files = fd_path(&directory.files);
    let mut result = Ok(());
    visit_entries(&fd_path(info), |entry| {
        let name = entry.file_name();
        let Some(payload) = name
            .as_bytes()
            .strip_suffix(b".trashinfo")
            .filter(|name| !name.is_empty() && *name != b"." && *name != b"..")
        else {
            return;
        };
        let payload = OsStr::from_bytes(payload);
        if !entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|time| time.elapsed().is_ok_and(|age| age >= ORPHAN_INFO_GRACE))
        {
            return;
        }
        if matches!(files.join(payload).symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound)
        {
            if let Err(error) = fs::remove_file(entry.path()) {
                if error.kind() != ErrorKind::NotFound {
                    result = Err(error);
                }
            }
        }
    })?;
    result
}

fn records(
    directories: impl IntoIterator<Item = impl Into<Arc<TrashDirectory>>>,
    include_info: bool,
) -> Vec<Item> {
    let mut items = Vec::new();
    for directory in directories {
        let directory = directory.into();
        read_payloads(&directory, |entry| {
            let metadata = match fs::symlink_metadata(entry.path()) {
                Ok(metadata) => metadata,
                Err(error) => {
                    log_open_failure(&directory.path.join("files").join(entry.file_name()), error);
                    return;
                }
            };
            let name = entry.file_name();
            let info = include_info
                .then(|| payload_info(&directory, &name))
                .flatten();
            let info_identity = match info.as_ref() {
                Some(info) => Some(info.identity),
                None => match info_identity(directory.info.as_ref(), &name) {
                    Ok(identity) => identity,
                    Err(error) => {
                        log_open_failure(
                            &directory.path.join("info").join(info_name(&name)),
                            error,
                        );
                        return;
                    }
                },
            };
            let id = payload_id(&directory, &name, &metadata, info_identity);
            items.push(Item {
                directory: Arc::clone(&directory),
                name,
                id,
                metadata,
                info,
                info_identity,
            });
        });
    }
    items
}

type FileIdentity = (u64, u64, i64, i64, u64);

// Removing another hard link changes ctime but leaves this payload untouched.
fn file_identity(metadata: &Metadata) -> FileIdentity {
    (
        metadata.dev(),
        metadata.ino(),
        metadata.mtime(),
        metadata.mtime_nsec(),
        metadata.len(),
    )
}

fn info_identity(directory: Option<&File>, name: &OsStr) -> io::Result<Option<FileIdentity>> {
    let Some(directory) = directory else {
        return Ok(None);
    };
    match fs::symlink_metadata(fd_path(directory).join(info_name(name))) {
        Ok(metadata) => Ok(Some(file_identity(&metadata))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn payload_id(
    directory: &TrashDirectory,
    name: &OsStr,
    metadata: &Metadata,
    info: Option<FileIdentity>,
) -> String {
    let (device, inode, seconds, nanos, size) = file_identity(metadata);
    let path = directory.path.join("info").join(info_name(name));
    let path = URL_SAFE_NO_PAD.encode(path.as_os_str().as_bytes());
    let mut id = format!("{path}.{device}.{inode}.{seconds}.{nanos}.{size}");
    if let Some((device, inode, seconds, nanos, size)) = info {
        use std::fmt::Write;
        let _ = write!(id, ".{device}.{inode}.{seconds}.{nanos}.{size}");
    }
    id
}

/// Id and original path of the entries whose payload is named after one of `names`; a trashed
/// "a.txt" is stored as "a.txt" or "a.txt.2". Other entries are not read.
pub(super) fn entries_named(names: &[&OsStr]) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found = Vec::new();
    for directory in readable_directories()? {
        read_payloads(&directory, |entry| {
            let name = entry.file_name();
            if !names
                .iter()
                .any(|wanted| name.as_bytes().starts_with(wanted.as_bytes()))
            {
                return;
            }
            let (Ok(metadata), Some(info)) = (
                fs::symlink_metadata(entry.path()),
                payload_info(&directory, &name),
            ) else {
                return;
            };
            found.push((
                payload_id(&directory, &name, &metadata, Some(info.identity)),
                info.original_path,
            ));
        });
    }
    Ok(found)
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
    identity: FileIdentity,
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
        identity: file_identity(&metadata),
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
    info_identity: Option<FileIdentity>,
}

impl Item {
    fn payload(&self) -> PathBuf {
        fd_path(&self.directory.files).join(&self.name)
    }

    fn entry(self) -> TrashEntry {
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
            is_dir: self.metadata.is_dir(),
        }
    }

    fn checked_info(&self) -> io::Result<Option<File>> {
        let info = open_info_directory(&self.directory.root, self.directory.mount)?;
        if info_identity(info.as_ref(), &self.name)? != self.info_identity {
            return Err(io::Error::other("The trash information has changed"));
        }
        Ok(info)
    }

    fn remove_info(&self) -> io::Result<()> {
        if let Some(info) = self.checked_info()? {
            match fs::remove_file(fd_path(&info).join(info_name(&self.name))) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    fn with_claim(
        &self,
        use_payload: impl FnOnce(&Path, &OsStr) -> io::Result<Vec<String>>,
    ) -> io::Result<Vec<String>> {
        let source = self.payload();
        let (before, metadata) = open_entry(&source)?;
        require_mount(&before, self.directory.mount)?;
        if file_identity(&metadata) != file_identity(&self.metadata) {
            return Err(io::Error::other("The trash payload has changed"));
        }

        self.checked_info()?;
        let (private, directory) =
            private_directory(&fd_path(&self.directory.files), CLAIM_PREFIX)?;
        let claimed = fd_path(&directory).join(&self.name);
        let mut warnings = Vec::new();
        let moved = rename_payload(&source, &claimed, &before, true, &mut warnings);
        let was_moved = moved.is_ok();
        let result = moved.and_then(|()| {
            let (file, metadata) = open_entry(&claimed)?;
            require_mount(&file, self.directory.mount)?;
            if metadata.dev() != self.metadata.dev() || metadata.ino() != self.metadata.ino() {
                return Err(io::Error::other("The trash payload has changed"));
            }
            self.checked_info()?;
            use_payload(&claimed, private.file_name().unwrap())
        });

        if was_moved
            && !matches!(
                fs::symlink_metadata(&claimed),
                Err(error) if error.kind() == ErrorKind::NotFound
            )
        {
            let put_back = open_entry(&claimed).and_then(|(file, _)| {
                require_mount(&file, self.directory.mount)?;
                rename_payload(&claimed, &source, &file, false, &mut warnings)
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
        self.with_claim(|path, _| remove_payload(path, self.directory.mount).map(|()| Vec::new()))?;
        self.remove_info()
    }

    fn restore(&self) -> Result<Restore, String> {
        let info = self
            .info
            .as_ref()
            .ok_or("The original location of this trash item is unknown")?;
        let original = &info.original_path;
        let result = check_restore_destination(original).and_then(|()| {
            self.with_claim(|source, claim| {
                restore_payload(source, original, self.directory.mount, claim)
            })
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
        .rand_bytes(CLAIM_RANDOM_BYTES)
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?
        .keep();
    let open = open_parent(parent)
        .and_then(|parent| mount_id(&parent))
        .and_then(|mount| prepare_private_directory(&private, mount));
    if open.is_err() {
        let _ = fs::remove_dir(&private);
    }
    Ok((private, open?))
}

fn check_private(directory: &File, mount: u64) -> io::Result<()> {
    require_mount(directory, mount)?;
    let metadata = directory.metadata()?;
    if metadata.uid() != nix::unistd::Uid::current().as_raw() || metadata.mode() & 0o777 != 0o700 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "The filesystem did not provide a private (0700) trash working directory",
        ));
    }
    Ok(())
}

fn prepare_private_directory(path: &Path, mount: u64) -> io::Result<File> {
    let directory = open_directory(path)?;
    require_mount(&directory, mount)?;
    let pinned = fd_path(&directory);
    fs::set_permissions(&pinned, fs::Permissions::from_mode(0o700)).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Could not make the trash working directory private: {error}"),
        )
    })?;
    check_private(&directory, mount)?;
    // A shared parent can supply a default ACL for newly created children.
    if let Err(error) = xattr::remove_deref(pinned, "system.posix_acl_default") {
        if !matches!(error.raw_os_error(), Some(libc::ENODATA | libc::EOPNOTSUPP)) {
            return Err(error);
        }
    }
    Ok(directory)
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
    private_target: bool,
    warnings: &mut Vec<String>,
) -> io::Result<()> {
    let rename = || {
        rename_with_fallback(
            source,
            target,
            file,
            private_target,
            rename_exclusive(source, target),
        )
    };
    let result = rename();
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
    let moved = rename();
    if let Err(error) = fs::set_permissions(pinned, fs::Permissions::from_mode(mode)) {
        log::warn!("Could not restore directory permissions: {error}");
        warnings.push(format!("Could not restore directory permissions: {error}"));
    }
    moved
}

fn rename_with_fallback(
    source: &Path,
    target: &Path,
    file: &File,
    private_target: bool,
    result: io::Result<()>,
) -> io::Result<()> {
    if !matches!(&result, Err(error) if matches!(error.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)))
    {
        return result;
    }
    let fallback = (|| {
        if private_target {
            return fs::rename(source, target);
        }
        if !file.metadata()?.is_dir() {
            fs::hard_link(source, target)?;
            return fs::remove_file(source);
        }
        fs::DirBuilder::new().mode(0o700).create(target)?;
        let reservation = open_directory(target)?;
        let reserved = reservation.metadata()?;
        let owns_reservation = || {
            fs::symlink_metadata(target).is_ok_and(|current| {
                current.dev() == reserved.dev() && current.ino() == reserved.ino()
            })
        };
        if !owns_reservation() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let moved = fs::rename(source, target);
        if moved.is_err() && owns_reservation() {
            let _ = fs::remove_dir(target);
        }
        moved
    })();

    fallback.map_err(|error| {
        if matches!(
            error.kind(),
            ErrorKind::AlreadyExists | ErrorKind::PermissionDenied
        ) || error.raw_os_error() == Some(libc::EXDEV)
        {
            error
        } else {
            io::Error::new(
                error.kind(),
                format!(
                    "Could not move the trash payload without overwriting the destination: {error}"
                ),
            )
        }
    })
}

fn staging_name(claim: &OsStr) -> OsString {
    let suffix = claim
        .as_bytes()
        .strip_prefix(CLAIM_PREFIX.as_bytes())
        .unwrap();
    let mut name = OsString::from(STAGING_PREFIX);
    name.push(OsStr::from_bytes(suffix));
    name
}

fn restore_payload(
    source: &Path,
    destination: &Path,
    mount: u64,
    claim: &OsStr,
) -> io::Result<Vec<String>> {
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
    let target_mount = mount_id(&parent)?;
    let movement = require_mount(&file, target_mount)
        .and_then(|()| rename_payload(source, &target, &file, false, &mut warnings));
    match movement {
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            warnings.extend(restore_across_filesystems(source, &target, mount, claim)?);
            Ok(warnings)
        }
        Ok(()) => Ok(warnings),
        Err(error) => Err(error),
    }
}

fn restore_across_filesystems(
    source: &Path,
    target: &Path,
    mount: u64,
    claim: &OsStr,
) -> io::Result<Vec<String>> {
    let parent = File::open(target.parent().unwrap())?;
    let target_mount = mount_id(&parent)?;
    let staging = fd_path(&parent).join(staging_name(claim));
    fs::DirBuilder::new().mode(0o700).create(&staging)?;
    let directory = match prepare_private_directory(&staging, target_mount) {
        Ok(directory) => directory,
        Err(error) => {
            let _ = fs::remove_dir(staging);
            return Err(error);
        }
    };
    let payload = fd_path(&directory).join("payload");
    let mut warnings = Vec::new();
    let commit = (|| {
        copy_payload(source, &payload, mount, &mut warnings)?;
        File::open(fd_path(&directory))?.sync_all()?;
        let (file, _) = open_entry(&payload)?;
        require_mount(&file, target_mount)?;
        rename_payload(&payload, target, &file, false, &mut warnings)?;
        parent.sync_all().map_err(|error| {
            io::Error::other(format!("Could not sync the restore destination: {error}"))
        })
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
    if let Err(error) = fs::remove_dir(staging) {
        warnings.push(format!(
            "Could not remove the restore working directory: {error}"
        ));
    }
    if let Err(error) = remove_payload(source, mount) {
        warnings.push(format!("Could not remove the trash payload: {error}"));
    }
    Ok(warnings)
}

struct StagedMetadata {
    path: PathBuf,
    group: u32,
    mode: Option<fs::Permissions>,
    timestamps: [libc::timespec; 2],
    attributes: Vec<(OsString, Vec<u8>)>,
}

impl StagedMetadata {
    fn apply(self, warnings: &mut Vec<String>) -> io::Result<()> {
        let file = self
            .mode
            .as_ref()
            .map(|_| File::open(&self.path))
            .transpose()?;
        let name = std::ffi::CString::new(self.path.as_os_str().as_bytes())?;
        unsafe { libc::lchown(name.as_ptr(), !0, self.group) };
        for (name, value) in self.attributes {
            if let Err(error) = xattr::set(&self.path, name, &value) {
                metadata_warning(warnings, "extended attributes", error);
            }
        }
        if let Some(mode) = self.mode {
            fs::set_permissions(&self.path, mode)?;
        }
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
        if let Some(file) = file {
            file.sync_all().map_err(|error| {
                io::Error::other(format!(
                    "Could not sync the staged restore payload: {error}"
                ))
            })?;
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

    StagedMetadata {
        path: destination.to_owned(),
        group: metadata.gid(),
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
    }
    .apply(warnings)
}

pub(super) fn list_entries() -> Result<Vec<TrashEntry>, String> {
    let mut entries: Vec<_> = records(readable_directories()?, true)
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
    let mut count = 0;
    for directory in readable_directories()? {
        read_payloads(&directory, |_| count += 1);
    }
    Ok(count)
}

pub(super) fn mutate(
    ids: Vec<String>,
    restoring: bool,
) -> Result<Vec<TrashMutationResult>, String> {
    let _guard = MUTATION.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(mutate_snapshot(ids, trash_directories()?, restoring))
}

fn mutate_snapshot(
    ids: Vec<String>,
    directories: Vec<TrashDirectory>,
    restoring: bool,
) -> Vec<TrashMutationResult> {
    let directories: Vec<_> = directories.into_iter().map(Arc::new).collect();
    let mut cleanup = Vec::new();
    for directory in &directories {
        if recover_directory(directory) && !restoring {
            cleanup.push(Arc::clone(directory));
        }
    }
    let mut items: HashMap<_, _> = records(directories, restoring)
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();
    let results = ids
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
        .collect();
    for directory in cleanup {
        if let Err(error) = remove_orphan_info(&directory) {
            log_open_failure(&directory.path, error);
        }
    }
    results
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
    let directories = trash_directories()?;
    recover_claims(&directories);
    restore_selected(paths, records(directories, true))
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
