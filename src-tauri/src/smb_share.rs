// SPDX-License-Identifier: GPL-3.0-or-later

//! Safe writing in SMB folders that the desktop mounts (GVfs). GVfs reports no error when a file
//! is closed and has no `fsync`, so a write that broke off can look finished. It refuses to set
//! permissions. And its rename over a file deletes that file first.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::archive::extract::copy_with_periodic_cancel;
use crate::archive::jobs::ProgressSink;
use crate::file_io::hex;
use crate::file_operations::rename_exclusive;
use crate::utils::{path_entry_exists, remove_dir_or_file, unique_path_with_index};

const ASIDE_SUFFIX: &str = ".vela-replaced";
/// How long `Replacement::undo` tries while the share is away.
pub const UNDO_TIME: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

#[cfg(all(test, unix))]
pub const TEST_SHARE: &str = "smb-share:server=test,share=a";

/// Whether `path` is in an SMB folder that the desktop mounts. Looks at the path only.
pub fn is_smb_share(path: &Path) -> bool {
    // Tests use a local folder with such a name.
    #[cfg(all(test, unix))]
    if path.iter().any(|name| name == TEST_SHARE) {
        return true;
    }
    #[cfg(target_os = "linux")]
    return path
        .strip_prefix(crate::dir_reader::linux_gvfs_root())
        .is_ok_and(|inside| inside.to_string_lossy().starts_with("smb-share:"));
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}

/// The real path of `folder` when that is on a share, also when a link leads there.
pub fn share_folder(folder: &Path) -> io::Result<Option<PathBuf>> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    let folder = folder.canonicalize()?;
    Ok(is_smb_share(&folder).then_some(folder))
}

/// The same question for a folder that may not exist yet.
pub fn will_be_on_share(folder: &Path) -> bool {
    let existing = folder.ancestors().find(|folder| folder.is_dir());
    existing.is_some_and(|folder| share_folder(folder).is_ok_and(|share| share.is_some()))
}

/// Gives a new file on a share the permissions of the file it is going to replace. GVfs refuses
/// to set any and shows the same for all files, so there is usually nothing to do.
pub fn keep_permissions(file: &File, original: fs::Permissions) -> io::Result<()> {
    if file.metadata()?.permissions() == original {
        return Ok(());
    }
    file.set_permissions(original)
}

/// Size and hash of what was written.
#[derive(PartialEq)]
pub struct Written {
    pub size: u64,
    hash: String,
}

impl Written {
    pub fn of(data: &[u8]) -> Self {
        let mut writer = HashedWriter::new(io::sink());
        let _ = writer.write_all(data);
        writer.finish()
    }
}

pub struct HashedWriter<W> {
    writer: W,
    size: u64,
    hasher: Sha256,
}

impl<W: Write> HashedWriter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            size: 0,
            hasher: Sha256::new(),
        }
    }

    pub fn finish(self) -> Written {
        Written {
            size: self.size,
            hash: hex(self.hasher.finalize()),
        }
    }
}

impl<W: Write> Write for HashedWriter<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let count = self.writer.write(buffer)?;
        self.size += count as u64;
        self.hasher.update(&buffer[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

/// Reads a file that was written and closed from the share again and compares it with what was
/// written. A new open reads from the server: the kernel drops what it has of the file, and GVfs
/// keeps nothing.
pub fn check_arrived(
    path: &Path,
    written: &Written,
    sink: Option<&ProgressSink>,
) -> Result<(), String> {
    let mut file =
        File::open(path).map_err(|error| format!("The new file cannot be checked: {error}"))?;
    let mut read = HashedWriter::new(io::sink());
    copy_with_periodic_cancel(&mut file, &mut read, sink)?;
    if read.finish() == *written {
        Ok(())
    } else {
        Err("The file did not arrive completely on the share".to_string())
    }
}

/// The names in the folder of `path`.
fn names_next_to(path: &Path) -> io::Result<Vec<OsString>> {
    fs::read_dir(path.parent().unwrap_or(path))?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

/// Whether a `NotFound` for `path` can be believed.
pub fn is_gone(path: &Path) -> bool {
    !is_smb_share(path) || is_absent(path)
}

/// Whether the folder of `path` can be listed and does not have it. While a share is away, GVfs
/// says of every path that it does not exist, so only a listing counts.
fn is_absent(path: &Path) -> bool {
    let folded = |name: &OsStr| name.to_string_lossy().to_lowercase();
    let wanted = folded(path.file_name().unwrap_or_default());
    names_next_to(path).is_ok_and(|names| names.iter().all(|name| folded(name) != wanted))
}

/// `name` cut so that something of up to 25 bytes can be added to it.
pub fn shortened(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    name[..name.floor_char_boundary(230)].to_string()
}

/// Where the original of `path`, or of the archive it is in, is when that is missing because Vela
/// or the connection ended while it was replaced.
pub fn explain_missing(path: &Path) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let path = path
        .ancestors()
        .find(|path| path.parent().is_some_and(Path::is_dir))?;
    let folder = path.parent()?;
    if path_entry_exists(path) {
        return None;
    }
    share_folder(folder).ok()??;
    let name = shortened(path.file_name()?);
    let names = names_next_to(path).ok()?;
    let aside = names.iter().find(|other| {
        let other = other.to_string_lossy();
        // "a.txt.vela-replaced" or "a.txt (1).vela-replaced"
        let added = other
            .strip_prefix(&name)
            .and_then(|rest| rest.strip_suffix(ASIDE_SUFFIX));
        added.is_some_and(|added| added.is_empty() || added.starts_with(" ("))
    })?;
    Some(original_is_at(path, &folder.join(aside)))
}

/// The error for a path at which nothing is.
pub fn missing_path(path: &str) -> String {
    explain_missing(Path::new(path)).unwrap_or_else(|| format!("Path does not exist: {}", path))
}

/// Whether the server has something at `path`. False also when it does not answer.
pub fn is_on_server(path: &Path) -> bool {
    server_metadata(path).is_ok()
}

/// Waits until the server answers for `folder`, at most until `deadline`. While it does not, every
/// single file takes up to a minute, so nothing more should be tried then.
pub fn wait_for(folder: &Path, deadline: Instant) -> bool {
    while !is_on_server(folder) {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    true
}

fn original_is_at(target: &Path, aside: &Path) -> String {
    format!(
        "The original of {} is at {}",
        target.file_name().unwrap_or_default().to_string_lossy(),
        aside.display()
    )
}

/// Held around the last check and the replacement, so two never work on the same file.
static REPLACING: Mutex<()> = Mutex::new(());

pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    REPLACING.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn is_replacing() -> bool {
    matches!(REPLACING.try_lock(), Err(TryLockError::WouldBlock))
}

/// How the original is recognised after it was moved aside.
#[derive(Clone, Debug, PartialEq)]
pub enum Original {
    Hash(String),
    Version { size: u64, modified: (i64, u32) },
}

impl Original {
    /// Size and time as the server has them now.
    pub fn version(path: &Path) -> io::Result<Self> {
        let (size, modified) = server_metadata(path)?;
        Ok(Self::Version { size, modified })
    }

    pub fn is_at(&self, path: &Path) -> io::Result<bool> {
        Ok(match self {
            Self::Hash(hash) => crate::file_io::file_content_hash(&mut File::open(path)?)? == *hash,
            Self::Version { .. } => Self::version(path)? == *self,
        })
    }
}

/// Size and modified time from the server. A plain stat can give what the kernel knew a second ago.
#[cfg(target_os = "linux")]
fn server_metadata(path: &Path) -> io::Result<(u64, (i64, u32))> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let mut found: libc::statx = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string and `found` can be written, both for the whole call.
    let result = unsafe {
        libc::statx(
            libc::AT_FDCWD,
            path.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW | libc::AT_STATX_FORCE_SYNC,
            libc::STATX_BASIC_STATS,
            &mut found,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        found.stx_size,
        (found.stx_mtime.tv_sec, found.stx_mtime.tv_nsec),
    ))
}

/// Only shares of the Linux desktop are written this way.
#[cfg(not(target_os = "linux"))]
fn server_metadata(_path: &Path) -> io::Result<(u64, (i64, u32))> {
    Err(io::ErrorKind::Unsupported.into())
}

/// A file on a share that is replaced. The original is moved aside first and only deleted when
/// the new file is in place.
pub struct Replacement {
    target: PathBuf,
    aside: PathBuf,
    original: Original,
    /// The finished new file; `None` for a folder.
    new: Option<Original>,
}

impl Replacement {
    /// Chooses where the original goes. Nothing is moved yet, so the caller can note it first:
    /// an error of a rename does not mean that the server did not do it.
    pub fn new(target: &Path, original: Original, new: Option<Original>) -> Self {
        let name = shortened(target.file_name().unwrap_or_default()) + ASIDE_SUFFIX;
        let aside = unique_path_with_index(&target.with_file_name(name), 1, "backup", None, None);
        Self {
            target: target.to_path_buf(),
            aside,
            original,
            new,
        }
    }

    pub fn is_for(&self, target: &Path) -> bool {
        self.target == target
    }

    /// Notes that another new file is in place now.
    pub fn set_new(&mut self, new: Original) {
        self.new = Some(new);
    }

    pub fn move_aside(&self) -> Result<(), String> {
        self.rename(&self.target, &self.aside)
    }

    pub fn put_in_place(&self, new: &Path) -> Result<(), String> {
        self.move_aside()?;
        self.rename(new, &self.target)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), String> {
        rename_exclusive(from, to)
            .map_err(|error| format!("Failed to replace {}: {error}", self.target.display()))
    }

    /// Moves the original back. Tries until `deadline`, as a share can be away for a moment. The
    /// error says where the original is.
    pub fn undo(&self, deadline: Instant) -> Result<(), String> {
        let moved = original_is_at(&self.target, &self.aside);
        loop {
            if self.is_new_in_place() {
                let _ = fs::remove_file(&self.target);
            }
            if is_on_server(&self.aside) {
                if is_on_server(&self.target) {
                    return Err(moved);
                }
                if rename_exclusive(&self.aside, &self.target).is_ok() {
                    return Ok(());
                }
            } else if is_on_server(&self.target) && is_absent(&self.aside) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(self.unknown_place());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// Where the original can be, when the share does not answer.
    pub fn unknown_place(&self) -> String {
        format!(
            "{} or still at {}",
            original_is_at(&self.target, &self.aside),
            self.target.display()
        )
    }

    /// Whether the new file has the name and the original is safe next to it. A server can have done
    /// a rename that was reported as an error.
    fn is_new_in_place(&self) -> bool {
        let is_new = |new: &Original| new.is_at(&self.target).unwrap_or(false);
        self.new.as_ref().is_some_and(is_new) && self.original.is_at(&self.aside).unwrap_or(false)
    }

    /// Deletes the moved original when the new file, as it was checked, is in its place. Returns a
    /// message when the original was kept, because it is not the version that was checked or
    /// could not be deleted.
    pub fn finish(&self) -> Result<Option<String>, String> {
        let kept = original_is_at(&self.target, &self.aside);
        let is_new = match &self.new {
            Some(new) => new.is_at(&self.target),
            None => server_metadata(&self.target).map(|_| true),
        };
        let problem = match is_new {
            Ok(true) => None,
            Ok(false) => Some("another file is there now".to_string()),
            Err(error) => Some(format!("could not be checked: {error}")),
        };
        if let Some(problem) = problem {
            return Err(format!(
                "The new {} was put in place, but {problem}. {kept}",
                self.target.display()
            ));
        }
        match self.original.is_at(&self.aside) {
            Ok(true) => {}
            Ok(false) => return Ok(Some(format!("{kept}. It was changed meanwhile"))),
            // Deleted by an earlier try whose answer was lost.
            Err(_) if is_absent(&self.aside) => return Ok(None),
            Err(error) => return Ok(Some(format!("{kept}. It could not be checked: {error}"))),
        }
        Ok(remove_dir_or_file(&self.aside)
            .err()
            .map(|error| format!("{kept}. It could not be deleted: {error}")))
    }
}

/// Puts the file `new`, of which `size` bytes were checked, in place of `target`. Returns a message
/// when the original was kept next to it. An error says where the original is if it is not in its place.
pub fn replace_file(
    new: &Path,
    size: u64,
    target: &Path,
    original: Original,
) -> Result<Option<String>, String> {
    let version = Original::version(new)
        .map_err(|error| format!("Failed to replace {}: {error}", target.display()))?;
    if !matches!(version, Original::Version { size: found, .. } if found == size) {
        return Err("The file did not arrive completely on the share".to_string());
    }
    let replacement = Replacement::new(target, original, Some(version));
    if let Err(error) = replacement.put_in_place(new) {
        return Err(match replacement.undo(Instant::now() + UNDO_TIME) {
            Ok(()) => error,
            Err(moved) => format!("{error}. {moved}"),
        });
    }
    replacement.finish()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::archive::extract::tests::{list_files, owned};

    #[test]
    fn only_smb_folders_of_the_desktop_are_shares() {
        let gvfs = crate::dir_reader::linux_gvfs_root();
        assert!(is_smb_share(
            &gvfs.join("smb-share:server=nas,share=home/a.txt")
        ));
        for other in ["sftp:host=nas", "dav:host=nas", "smb-server:server=nas"] {
            assert!(!is_smb_share(&gvfs.join(other).join("a.txt")), "{other}");
        }
        assert!(!is_smb_share(Path::new("/home/a/smb-share:server=nas/a")));

        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join(TEST_SHARE);
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&share, &link).unwrap();
        assert!(share_folder(&link).is_err());
        fs::create_dir(&share).unwrap();
        assert_eq!(share_folder(&link).unwrap(), share.canonicalize().ok());
        assert_eq!(share_folder(temp.path()).unwrap(), None);
    }

    #[test]
    fn a_short_changed_or_lost_file_has_not_arrived() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a");
        let written = Written::of(b"all of it");

        fs::write(&path, b"all of it").unwrap();
        check_arrived(&path, &written, None).unwrap();
        let (sink, cancel) = ProgressSink::for_test();
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(check_arrived(&path, &written, Some(&sink)).is_err());
        for wrong in [&b"all of"[..], b"", b"all of iT"] {
            fs::write(&path, wrong).unwrap();
            assert!(check_arrived(&path, &written, None).is_err());
        }
        fs::remove_file(&path).unwrap();
        assert!(check_arrived(&path, &written, None).is_err());
    }

    #[test]
    fn the_original_is_put_back_or_kept_and_named() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        let (new, target) = (folder.join("new"), folder.join("a.txt"));
        fs::write(&target, b"old").unwrap();
        let version = || Original::version(&target).unwrap();

        // The new file is lost.
        assert!(replace_file(&new, 3, &target, version()).is_err());
        assert_eq!(list_files(folder), owned(&[("a.txt", "old")]));

        // It is not the size that was written.
        fs::write(&new, b"ne").unwrap();
        assert!(replace_file(&new, 3, &target, version()).is_err());
        assert_eq!(
            list_files(folder),
            owned(&[("a.txt", "old"), ("new", "ne")])
        );

        // Another PC saved after the check.
        let checked = Original::Hash(crate::file_io::content_hash(b"other"));
        fs::write(&new, b"new").unwrap();
        let kept = replace_file(&new, 3, &target, checked).unwrap().unwrap();
        assert!(kept.contains("a.txt.vela-replaced"), "{kept}");

        // The name of the kept one stays taken.
        fs::write(&new, b"last").unwrap();
        assert_eq!(replace_file(&new, 4, &target, version()), Ok(None));
        assert_eq!(
            list_files(folder),
            owned(&[("a.txt", "last"), ("a.txt.vela-replaced", "old")])
        );
    }

    #[test]
    fn undo_follows_what_happened_and_not_what_was_reported() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("a.txt");
        fs::write(&target, b"old").unwrap();
        let new = temp.path().join("new");
        fs::write(&new, b"new").unwrap();
        let replacement = Replacement::new(
            &target,
            Original::version(&target).unwrap(),
            Some(Original::version(&new).unwrap()),
        );

        // Nothing moved.
        replacement.undo(Instant::now()).unwrap();
        // The original moved.
        replacement.move_aside().unwrap();
        replacement.undo(Instant::now()).unwrap();
        // Another PC saved over the new file: the original is not deleted.
        replacement.put_in_place(&new).unwrap();
        fs::write(&target, b"NEW").unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        let file = File::options().write(true).open(&target).unwrap();
        file.set_modified(later).unwrap();
        let error = replacement.finish().unwrap_err();
        assert!(error.contains("a.txt.vela-replaced"), "{error}");
        assert_eq!(fs::read(&replacement.aside).unwrap(), b"old");
        fs::remove_file(&target).unwrap();
        replacement.undo(Instant::now()).unwrap();
        let replacement = Replacement::new(
            &target,
            Original::version(&target).unwrap(),
            Some({
                fs::write(&new, b"new").unwrap();
                Original::version(&new).unwrap()
            }),
        );
        // The new file moved too.
        replacement.put_in_place(&new).unwrap();
        replacement.undo(Instant::now()).unwrap();
        assert_eq!(list_files(temp.path()), owned(&[("a.txt", "old")]));
        // Somebody else took the name.
        replacement.move_aside().unwrap();
        fs::write(&target, b"other").unwrap();
        let error = replacement.undo(Instant::now()).unwrap_err();
        assert!(error.ends_with("a.txt.vela-replaced"), "{error}");
        assert_eq!(
            list_files(temp.path()),
            owned(&[("a.txt", "other"), ("a.txt.vela-replaced", "old")])
        );
        // The share is away: nothing answers, so both places are named.
        fs::remove_file(&target).unwrap();
        fs::remove_file(&replacement.aside).unwrap();
        let error = replacement.undo(Instant::now()).unwrap_err();
        assert!(error.contains("a.txt.vela-replaced or still at"), "{error}");
    }

    #[test]
    fn undo_never_deletes_an_original_that_looks_like_the_new_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("a.txt");
        fs::write(&target, b"old").unwrap();
        // The same archive is extracted again: size and time are the same.
        let version = || Original::version(&target).unwrap();
        let replacement = Replacement::new(&target, version(), Some(version()));
        replacement.undo(Instant::now()).unwrap();
        assert_eq!(list_files(temp.path()), owned(&[("a.txt", "old")]));
    }

    #[test]
    fn a_missing_file_on_a_share_is_gone_only_when_its_folder_can_be_listed() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join(TEST_SHARE);
        let path = share.join("a.txt");
        assert!(!is_gone(&path));
        fs::create_dir(&share).unwrap();
        assert!(is_gone(&path));
        assert_eq!(explain_missing(&path), None);

        fs::write(share.join("a.txt.bak.vela-replaced"), b"").unwrap();
        assert_eq!(explain_missing(&path), None);
        fs::write(share.join("a.txt (1).vela-replaced"), b"").unwrap();
        let message = explain_missing(&path).unwrap();
        assert!(message.ends_with("a.txt (1).vela-replaced"), "{message}");
        assert_eq!(explain_missing(&path.join("inside")), Some(message));

        fs::write(&path, b"").unwrap();
        assert_eq!(explain_missing(&path.join("inside")), None);
        fs::rename(&path, share.join("A.txt")).unwrap();
        assert!(!is_gone(&path));
        assert!(is_gone(&temp.path().join("missing/a.txt")));
    }

    #[test]
    fn a_long_name_leaves_room_and_is_cut_between_letters() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("ä".repeat(127));
        fs::write(&target, b"old").unwrap();
        let new = temp.path().join("new");
        fs::write(&new, b"new").unwrap();
        let version = Original::version(&target).unwrap();
        assert_eq!(replace_file(&new, 3, &target, version), Ok(None));
        assert_eq!(fs::read(&target).unwrap(), b"new");
    }
}
