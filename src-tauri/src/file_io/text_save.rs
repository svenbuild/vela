// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! Saving an edited text file. The file is only written while it still has the content the
//! editor loaded, and the new content replaces it in one step, so a change made elsewhere is
//! never overwritten and a failed write never leaves half a file.

use crate::file_operations::rename_exclusive;
use crate::smb_share::{self, Original, Written};
use crate::utils::{path_entry_exists, refresh_file, unique_path_where};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SaveTextFileOutcome {
    Saved {
        content_hash: String,
        /// Says where the old version is when it was kept next to the file.
        warning: Option<String>,
    },
    /// The file no longer has the expected content, nothing was written.
    /// `disk_content_hash` is `None` when the file is gone.
    Conflict { disk_content_hash: Option<String> },
}

fn saved(data: &[u8]) -> SaveTextFileOutcome {
    SaveTextFileOutcome::Saved {
        warning: None,
        content_hash: content_hash(data),
    }
}

pub(crate) fn hex(digest: impl AsRef<[u8]>) -> String {
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn content_hash(bytes: &[u8]) -> String {
    hex(Sha256::digest(bytes))
}

/// Hash of everything `file` holds, read in parts so a file that grew large is not loaded.
pub(crate) fn file_content_hash(file: &mut fs::File) -> io::Result<String> {
    refresh_file(file)?;
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read_amount = file.read(&mut buffer)?;
        if read_amount == 0 {
            return Ok(hex(hasher.finalize()));
        }
        hasher.update(&buffer[..read_amount]);
    }
}

#[cfg(unix)]
fn link_count(file: &fs::File) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink())
}

#[cfg(windows)]
fn link_count(file: &fs::File) -> io::Result<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;
    Ok(u64::from(info.nNumberOfLinks))
}

/// Gives the new file the owner, group, extended attributes (ACL, label) and mode of the old one.
#[cfg(unix)]
fn copy_access(target: &Path, original: &fs::Metadata, new_file: &fs::File) -> io::Result<()> {
    use std::os::unix::fs::{fchown, MetadataExt};
    let created = new_file.metadata()?;
    if (created.uid(), created.gid()) != (original.uid(), original.gid()) {
        fchown(new_file, Some(original.uid()), Some(original.gid()))?;
    }
    #[cfg(target_os = "linux")]
    {
        use xattr::FileExt;
        match xattr::list(target) {
            Ok(names) => {
                for name in names {
                    if let Some(value) = xattr::get(target, &name)? {
                        new_file.set_xattr(&name, &value)?;
                    }
                }
            }
            // A file system without extended attributes has none to keep.
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
            Err(error) => return Err(error),
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = target;
    if smb_share::is_smb_share(target) {
        return smb_share::keep_permissions(new_file, original.permissions());
    }
    new_file.set_permissions(original.permissions())
}

/// Moves the finished temporary file to `target`.
#[cfg(unix)]
fn replace_file(target: &Path, temp_path: tempfile::TempPath) -> io::Result<()> {
    temp_path.persist(target).map_err(|error| error.error)
}

/// Moves the finished temporary file to `target`. `ReplaceFileW` keeps the access rights,
/// attributes and named streams of the replaced file, which a plain rename would drop.
#[cfg(windows)]
fn replace_file(target: &Path, temp_path: tempfile::TempPath) -> io::Result<()> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
    unsafe {
        ReplaceFileW(
            &HSTRING::from(target.as_os_str()),
            &HSTRING::from(temp_path.as_os_str()),
            PCWSTR::null(),
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
    }?;
    // The file now lives at `target`, nothing is left to remove.
    let _ = temp_path.keep();
    Ok(())
}

/// Writes `data` into a temporary file next to `target` and replaces `target` with it.
/// An error means `target` is untouched and the temporary file is gone.
fn replace_atomically(
    target: &Path,
    data: &[u8],
    original: &fs::Metadata,
    expected_content_hash: &str,
) -> io::Result<SaveTextFileOutcome> {
    let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let temp = tempfile::Builder::new()
        .prefix(".vela-")
        .suffix(".tmp")
        .make_in(parent, |path| {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            // Private until it has the rights of the original.
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            options.open(path)
        })?;
    let (mut temp_file, temp_path) = temp.into_parts();
    temp_file.write_all(data)?;
    #[cfg(unix)]
    copy_access(target, original, &temp_file)?;
    #[cfg(not(unix))]
    let _ = original;
    temp_file.sync_all()?;
    drop(temp_file);
    let on_smb_share = smb_share::is_smb_share(target);
    if on_smb_share {
        smb_share::check_arrived(&temp_path, &Written::of(data), None).map_err(io::Error::other)?;
    }
    let _turn = on_smb_share.then(smb_share::one_at_a_time);

    // Checked by path and as late as possible: writing the temporary file took time, and a
    // program that replaced the file in between left the open handle on the old one.
    let disk_content_hash = file_content_hash(&mut fs::File::open(target)?)?;
    if disk_content_hash != expected_content_hash {
        return Ok(SaveTextFileOutcome::Conflict {
            disk_content_hash: Some(disk_content_hash),
        });
    }
    if on_smb_share {
        let original = Original::Hash(disk_content_hash);
        let warning = smb_share::replace_file(&temp_path, data.len() as u64, target, original)
            .map_err(io::Error::other)?;
        return Ok(SaveTextFileOutcome::Saved {
            content_hash: content_hash(data),
            warning,
        });
    }
    replace_file(target, temp_path)?;
    Ok(saved(data))
}

fn create_new_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path.parent().unwrap_or(path);
    if smb_share::share_folder(parent)?.is_some() {
        return create_on_share(parent, path, data);
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let result = file.write_all(data).and_then(|()| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(test)]
thread_local! {
    /// What another computer does before a new file is checked.
    static BEFORE_ARRIVAL: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
}

/// The file gets its name once it has arrived. While a share is away somebody else can make a file
/// with that name, and after an error nobody could tell which one is there.
fn create_on_share(parent: &Path, path: &Path, data: &[u8]) -> io::Result<()> {
    let (mut file, temp_path) = tempfile::Builder::new()
        .prefix(".vela-")
        .suffix(".tmp")
        .make_in(parent, |path| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        })?
        .into_parts();
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    #[cfg(test)]
    if let Some(action) = BEFORE_ARRIVAL.take() {
        action(path);
    }
    smb_share::check_arrived(&temp_path, &Written::of(data), None).map_err(io::Error::other)?;
    rename_exclusive(&temp_path, path)?;
    // It has another name now, so there is nothing to clean up.
    let _ = temp_path.keep();
    Ok(())
}

/// Writes `data` to `path` if the file still has the content with `expected_content_hash`;
/// `None` expects that there is no file and creates it. A link at `path` is followed, so the
/// link stays and the file it points to gets the new content.
pub fn save(
    path: &Path,
    data: &[u8],
    expected_content_hash: Option<&str>,
) -> Result<SaveTextFileOutcome, String> {
    let write_error = |error: io::Error| format!("Failed to write file: {error}");

    let target = match dunce::canonicalize(path) {
        Ok(target) => target,
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && smb_share::is_gone(path)
                && smb_share::explain_missing(path).is_none() =>
        {
            return match expected_content_hash {
                Some(_) => Ok(SaveTextFileOutcome::Conflict {
                    disk_content_hash: None,
                }),
                None => create_new_file(path, data)
                    .map(|()| saved(data))
                    .map_err(write_error),
            };
        }
        Err(error) => {
            return Err(smb_share::explain_missing(path)
                .unwrap_or_else(|| format!("Failed to open file: {error}")))
        }
    };
    if !target.is_file() {
        return Err(format!("Path is not a file: {}", path.display()));
    }

    // Opened for writing too: a file the user may not write is never replaced through its folder.
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&target)
        .map_err(|error| format!("Failed to open file: {error}"))?;
    let disk_content_hash =
        file_content_hash(&mut file).map_err(|error| format!("Failed to read file: {error}"))?;
    let Some(expected_content_hash) =
        expected_content_hash.filter(|expected| *expected == disk_content_hash)
    else {
        return Ok(SaveTextFileOutcome::Conflict {
            disk_content_hash: Some(disk_content_hash),
        });
    };

    // An atomic replacement would detach this name from its other hard links.
    // Keep all names intact and let the editor offer a separate copy instead.
    if link_count(&file).map_err(write_error)? != 1 {
        return Err("Cannot atomically replace a file with multiple hard links".into());
    }
    let original = file.metadata().map_err(write_error)?;
    drop(file);
    match replace_atomically(&target, data, &original, expected_content_hash) {
        Err(error) if error.kind() == io::ErrorKind::NotFound && smb_share::is_gone(&target) => {
            Ok(SaveTextFileOutcome::Conflict {
                disk_content_hash: None,
            })
        }
        result => result.map_err(write_error),
    }
}

/// Writes `data` to a new file next to `path`, named like a "keep both" copy ("name (2).ext").
/// Never overwrites a file. Returns the path of the copy.
pub fn save_copy(path: &Path, data: &[u8]) -> Result<PathBuf, String> {
    loop {
        // The name of the original counts as taken even when the file is gone.
        let candidate = unique_path_where(path, 2, "", None, None, |candidate| {
            candidate == path || path_entry_exists(candidate)
        });
        match create_new_file(&candidate, data) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Failed to write file: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conflict(disk_content: Option<&[u8]>) -> SaveTextFileOutcome {
        SaveTextFileOutcome::Conflict {
            disk_content_hash: disk_content.map(content_hash),
        }
    }

    fn file_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn saving_on_a_share_replaces_the_file_and_leaves_nothing_behind() {
        let temp_dir = tempfile::tempdir().unwrap();
        let share = temp_dir.path().join(smb_share::TEST_SHARE);
        let path = share.join("note.txt");

        // The share is away: the file is not gone, it cannot be reached.
        assert!(save(&path, b"new", Some(&content_hash(b"old"))).is_err());

        fs::create_dir(&share).unwrap();
        fs::write(&path, b"old").unwrap();
        let wrong = save(&path, b"new", Some(&content_hash(b"other"))).unwrap();
        assert_eq!(wrong, conflict(Some(b"old")));
        assert_eq!(
            save(&path, b"new", Some(&content_hash(b"old"))).unwrap(),
            saved(b"new")
        );
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(file_names(&share), ["note.txt"]);

        assert_eq!(save(&share.join("b.txt"), b"b", None).unwrap(), saved(b"b"));
        fs::remove_file(&path).unwrap();
        assert_eq!(
            save(&path, b"new", Some(&content_hash(b"old"))).unwrap(),
            conflict(None)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_somebody_else_made_meanwhile_on_a_share_is_kept() {
        let temp_dir = tempfile::tempdir().unwrap();
        let share = temp_dir.path().join(smb_share::TEST_SHARE);
        fs::create_dir(&share).unwrap();
        let path = share.join("note.txt");
        BEFORE_ARRIVAL.set(Some(|path| {
            let _ = fs::remove_file(path);
            fs::write(path, b"mi").unwrap();
        }));

        assert!(save(&path, b"mine", None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"mi");
        assert_eq!(file_names(&share), ["note.txt"]);
    }

    #[test]
    fn save_replaces_the_file_in_one_step() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");
        fs::write(&path, b"old\r\n").unwrap();
        let mut reader = fs::File::open(&path).unwrap();

        let outcome = save(&path, b"new\r\n", Some(&content_hash(b"old\r\n"))).unwrap();

        assert_eq!(outcome, saved(b"new\r\n"));
        assert_eq!(fs::read(&path).unwrap(), b"new\r\n");
        assert_eq!(file_names(temp_dir.path()), ["note.txt"]);
        // Replaced, not overwritten: a reader that opened the file before still has the old one.
        let mut still_old = Vec::new();
        reader.read_to_end(&mut still_old).unwrap();
        assert_eq!(still_old, b"old\r\n");
    }

    #[test]
    fn final_check_rejects_a_missing_or_changed_file_and_removes_the_temp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, b"old").unwrap();
        let original = fs::metadata(&path).unwrap();
        let replace = || replace_atomically(&path, b"mine", &original, &content_hash(b"old"));
        fs::write(&path, b"external").unwrap();
        assert_eq!(replace().unwrap(), conflict(Some(b"external")));
        assert_eq!(fs::read(&path).unwrap(), b"external");
        fs::remove_file(&path).unwrap();
        assert_eq!(replace().unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(file_names(dir.path()).is_empty());
    }

    #[test]
    fn save_keeps_a_file_that_changed_on_disk() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");
        fs::write(&path, b"changed elsewhere").unwrap();

        let outcome = save(&path, b"mine", Some(&content_hash(b"loaded"))).unwrap();

        assert_eq!(outcome, conflict(Some(b"changed elsewhere")));
        assert_eq!(fs::read(&path).unwrap(), b"changed elsewhere");
        assert_eq!(file_names(temp_dir.path()), ["note.txt"]);
    }

    #[test]
    fn save_does_not_bring_back_a_deleted_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");

        let outcome = save(&path, b"mine", Some(&content_hash(b"loaded"))).unwrap();

        assert_eq!(outcome, conflict(None));
        assert!(file_names(temp_dir.path()).is_empty());
    }

    #[test]
    fn save_without_expected_content_only_creates_a_missing_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");

        assert_eq!(save(&path, b"mine", None).unwrap(), saved(b"mine"));
        assert_eq!(fs::read(&path).unwrap(), b"mine");

        assert_eq!(
            save(&path, b"again", None).unwrap(),
            conflict(Some(b"mine"))
        );
        assert_eq!(fs::read(&path).unwrap(), b"mine");
    }

    #[test]
    fn hard_links_require_a_separate_copy() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");
        let other_name = temp_dir.path().join("same-note.txt");
        fs::write(&path, b"old and longer").unwrap();
        fs::hard_link(&path, &other_name).unwrap();

        assert!(save(&path, b"new", Some(&content_hash(b"old and longer"))).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old and longer");
        assert_eq!(fs::read(&other_name).unwrap(), b"old and longer");
        assert_eq!(file_names(temp_dir.path()), ["note.txt", "same-note.txt"]);
    }

    #[test]
    fn save_writes_through_a_symlink_and_keeps_the_link() {
        let temp_dir = tempfile::tempdir().unwrap();
        let real_dir = temp_dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let real_path = real_dir.join("note.txt");
        let link_path = temp_dir.path().join("link.txt");
        fs::write(&real_path, b"old").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real_path, &link_path).unwrap();
        // Windows only lets privileged users or developer mode create symlinks.
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(&real_path, &link_path).is_err() {
            return;
        }

        let outcome = save(&link_path, b"new", Some(&content_hash(b"old"))).unwrap();

        assert_eq!(outcome, saved(b"new"));
        assert_eq!(fs::read(&real_path).unwrap(), b"new");
        assert!(fs::symlink_metadata(&link_path).unwrap().is_symlink());
        assert_eq!(file_names(&real_dir), ["note.txt"]);
    }

    #[test]
    fn save_refuses_a_read_only_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");
        fs::write(&path, b"old").unwrap();
        let writable = fs::metadata(&path).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&path, read_only).unwrap();
        // Root may write any file, so there is nothing to refuse.
        let writable_anyway = fs::OpenOptions::new().write(true).open(&path).is_ok();

        let result = save(&path, b"new", Some(&content_hash(b"old")));

        if !writable_anyway {
            assert!(result.is_err());
            assert_eq!(fs::read(&path).unwrap(), b"old");
        }
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        assert_eq!(file_names(temp_dir.path()), ["note.txt"]);
        fs::set_permissions(&path, writable).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_the_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("script.sh");
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();

        save(&path, b"new", Some(&content_hash(b"old"))).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o750);
    }

    #[cfg(windows)]
    #[test]
    fn save_keeps_attributes_and_named_streams() {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");
        let stream = temp_dir.path().join("note.txt:origin");
        fs::write(&path, b"old").unwrap();
        // Named streams need NTFS.
        if fs::write(&stream, b"kept").is_err() {
            return;
        }
        let path_arg = path.to_string_lossy().to_string();
        assert!(std::process::Command::new("attrib")
            .args(["+h", &path_arg])
            .status()
            .unwrap()
            .success());

        let outcome = save(&path, b"new", Some(&content_hash(b"old"))).unwrap();

        assert_eq!(outcome, saved(b"new"));
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read(&stream).unwrap(), b"kept");
        let attributes = fs::metadata(&path).unwrap().file_attributes();
        assert_ne!(attributes & FILE_ATTRIBUTE_HIDDEN, 0);
    }

    #[test]
    fn copy_gets_a_new_name_and_never_overwrites() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");
        fs::write(&path, b"on disk").unwrap();

        let first = save_copy(&path, b"mine").unwrap();
        let second = save_copy(&path, b"mine again").unwrap();

        assert_eq!(first, temp_dir.path().join("note (2).txt"));
        assert_eq!(second, temp_dir.path().join("note (3).txt"));
        assert_eq!(fs::read(&path).unwrap(), b"on disk");
        assert_eq!(fs::read(&first).unwrap(), b"mine");
        assert_eq!(fs::read(&second).unwrap(), b"mine again");
    }

    #[test]
    fn copy_of_a_deleted_file_does_not_take_its_name() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("note.txt");

        let copy = save_copy(&path, b"mine").unwrap();

        assert_eq!(copy, temp_dir.path().join("note (2).txt"));
        assert_eq!(file_names(temp_dir.path()), ["note (2).txt"]);
    }
}
