// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    ffi::{CStr, CString, OsStr},
    fs::{File, Metadata, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

pub(super) fn open_entry(path: &Path) -> std::io::Result<(File, Metadata)> {
    let file = open_path(path, libc::O_NOFOLLOW)?;
    let metadata = file.metadata()?;
    Ok((file, metadata))
}

pub(crate) fn open_path(path: &Path, flags: i32) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | flags)
        .open(path)
}

pub(super) fn fd_path(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

pub(crate) fn mount_id(file: &File) -> std::io::Result<u64> {
    if let Some(id) = statx_mount_id(file, libc::STATX_MNT_ID) {
        return Ok(id);
    }
    // Before Linux 5.8.
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd()))?;
    info.lines()
        .find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok())
        .ok_or_else(|| std::io::Error::other("Could not determine mount ID"))
}

pub(crate) fn unique_mount_id(file: &File) -> Option<u64> {
    statx_mount_id(file, libc::STATX_MNT_ID_UNIQUE)
}

/// The mount ID that `mask` asks for, `None` when the kernel does not know it.
fn statx_mount_id(file: &File, mask: u32) -> Option<u64> {
    let flags = libc::AT_EMPTY_PATH | libc::AT_STATX_DONT_SYNC;
    let stat = statx(file, c"", flags, mask).ok()?;
    (stat.stx_mask & mask != 0).then_some(stat.stx_mnt_id)
}

fn statx(directory: &File, name: &CStr, flags: i32, mask: u32) -> std::io::Result<libc::statx> {
    let mut stat = std::mem::MaybeUninit::uninit();
    // SAFETY: `name` ends with a zero byte and statx fills `stat` when it returns 0.
    unsafe {
        if libc::statx(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags,
            mask,
            stat.as_mut_ptr(),
        ) != 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(stat.assume_init())
    }
}

/// Removes the entry `name` of `directory` when it is no folder and on the mount `mount`. False
/// when it is a folder or cannot be looked at this way, so nothing was removed.
pub(super) fn remove_file_at(directory: &File, name: &OsStr, mount: u64) -> std::io::Result<bool> {
    let name = CString::new(name.as_bytes())?;
    let mask = libc::STATX_TYPE | libc::STATX_MNT_ID;
    let Ok(stat) = statx(directory, &name, libc::AT_SYMLINK_NOFOLLOW, mask) else {
        return Ok(false);
    };
    let is_folder = u32::from(stat.stx_mode) & libc::S_IFMT == libc::S_IFDIR;
    if is_folder || stat.stx_mask & mask != mask {
        return Ok(false);
    }
    if stat.stx_mnt_id != mount {
        return Err(std::io::Error::from_raw_os_error(libc::EXDEV));
    }
    // SAFETY: `name` ends with a zero byte.
    if unsafe { libc::unlinkat(directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_id_is_the_one_of_the_mount_table() {
        let mounts = crate::dir_reader::mount::read_linux_mounts().unwrap();
        for path in ["/", "/proc", "/dev", "/dev/null", "/proc/self/mountinfo"] {
            let file = open_path(Path::new(path), 0).unwrap();
            let fdinfo = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd()));
            let id = mount_id(&file).unwrap();
            assert!(
                fdinfo
                    .unwrap()
                    .lines()
                    .any(|line| line == format!("mnt_id:\t{id}")),
                "{path}"
            );
            assert!(mounts.iter().any(|mount| mount.id == id), "{path}");
        }
    }
}
