// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs::{File, Metadata, OpenOptions},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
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
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd()))?;
    info.lines()
        .find_map(|line| line.strip_prefix("mnt_id:")?.trim().parse().ok())
        .ok_or_else(|| std::io::Error::other("Could not determine mount ID"))
}
