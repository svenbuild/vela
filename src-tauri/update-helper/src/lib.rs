// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

#![cfg(windows)]

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

pub fn copy_with_digest(mut reader: impl Read, mut out: impl Write) -> io::Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    let mut written = 0;
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        written += count as u64;
        out.write_all(&buffer[..count])?;
        hash.update(&buffer[..count]);
    }
    let digest = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok((written, digest))
}

/// Hold the file open without write or delete sharing through extraction or launch.
pub fn verified_file(path: &Path, expected: &str) -> io::Result<File> {
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let (_, digest) = copy_with_digest(&mut file, io::sink())?;
    if digest != expected {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "SHA256"));
    }
    file.rewind()?;
    Ok(file)
}
