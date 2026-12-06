// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read},
    os::unix::ffi::OsStringExt,
    path::PathBuf,
};

pub(super) const MOUNT_INFO: &str = "/proc/self/mountinfo";

pub(super) struct Mount {
    pub path: PathBuf,
    pub filesystem: String,
    source: String,
}

impl Mount {
    pub fn remote(&self) -> bool {
        matches!(
            self.filesystem.as_str(),
            "autofs"
                | "9p"
                | "afs"
                | "ceph"
                | "cifs"
                | "coda"
                | "davfs"
                | "fuse"
                | "gfs2"
                | "glusterfs"
                | "ncpfs"
                | "nfs"
                | "nfs4"
                | "ocfs2"
                | "smb3"
                | "smbfs"
        ) || self.filesystem.starts_with("fuse.")
            || self.source.starts_with("//")
            || self.source.contains(':')
    }

    pub fn local(&self) -> bool {
        !matches!(
            self.filesystem.as_str(),
            "bpf"
                | "cgroup"
                | "cgroup2"
                | "configfs"
                | "debugfs"
                | "devpts"
                | "devtmpfs"
                | "efivarfs"
                | "fusectl"
                | "hugetlbfs"
                | "mqueue"
                | "nsfs"
                | "proc"
                | "pstore"
                | "ramfs"
                | "securityfs"
                | "sysfs"
                | "tracefs"
        ) && !self.remote()
    }
}

pub(super) fn read_from(file: &mut File) -> io::Result<Vec<Mount>> {
    let mut text = Vec::new();
    file.read_to_end(&mut text)?;
    // Mount points can contain raw non-UTF-8 bytes, in addition to procfs octal escapes.
    Ok(text
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut parts = line.split(|byte| *byte == b' ');
            let path = parts.nth(4)?;
            parts.by_ref().find(|part| *part == b"-")?;
            Some(Mount {
                path: PathBuf::from(OsString::from_vec(crate::utils::unescape_mount_field(path))),
                filesystem: String::from_utf8_lossy(parts.next()?).into_owned(),
                source: String::from_utf8_lossy(parts.next()?).into_owned(),
            })
        })
        .collect())
}

pub(super) fn read() -> Result<Vec<Mount>, String> {
    File::open(MOUNT_INFO)
        .and_then(|mut file| read_from(&mut file))
        .map_err(|error| format!("{MOUNT_INFO}: {error}"))
}
