// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use serde::Serialize;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::time::{self, error::Elapsed};

const MAX_IN_FLIGHT_PATH_EXISTS_CHECKS: usize = 4;

fn path_exists_semaphore() -> Arc<Semaphore> {
    static SEMAPHORE: OnceLock<Arc<Semaphore>> = OnceLock::new();
    SEMAPHORE
        .get_or_init(|| Arc::new(Semaphore::new(MAX_IN_FLIGHT_PATH_EXISTS_CHECKS)))
        .clone()
}

pub fn path_exists(path: String) -> bool {
    Path::new(&path).exists()
}

/// None when it is not known: no answer in time, the drive of the path is not connected, or
/// another error than "not found", such as a host that is down or an access that is denied.
pub async fn path_exists_with_timeout(
    path: String,
    timeout_ms: u64,
    directory_only: bool,
) -> Option<bool> {
    probe_path(timeout_ms, move || {
        let path = Path::new(&path);
        match fs::metadata(path) {
            Ok(metadata) => Some(!directory_only || metadata.is_dir()),
            Err(error) if is_missing_error(&error) => drive_root(path)
                .is_none_or(|root| root.exists())
                .then_some(false),
            Err(_) => None,
        }
    })
    .await
    .ok()
    .flatten()
    .flatten()
}

/// A part of the path does not exist, or is a file where a folder is needed.
fn is_missing_error(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// The folder that is missing while the drive or network folder of the path is not connected.
/// None for paths where that cannot be seen, such as a mount folder that stays when empty.
#[cfg(target_os = "linux")]
fn drive_root(path: &Path) -> Option<PathBuf> {
    let gvfs_root = super::linux_gvfs_root();
    let share = path.strip_prefix(&gvfs_root).ok()?.iter().next()?;
    Some(gvfs_root.join(share))
}

#[cfg(windows)]
fn drive_root(path: &Path) -> Option<PathBuf> {
    path.ancestors().last().map(Path::to_path_buf)
}

async fn probe_path<T: Send + 'static>(
    timeout_ms: u64,
    probe: impl FnOnce() -> T + Send + 'static,
) -> Result<Option<T>, Elapsed> {
    time::timeout(Duration::from_millis(timeout_ms), async move {
        let permit = path_exists_semaphore().acquire_owned().await.ok()?;
        tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            probe()
        })
        .await
        .ok()
    })
    .await
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FavoritePathProbe {
    Resolved { is_file: bool },
    Missing,
    TimedOut,
    Unavailable,
}

fn favorite_path_type(path: &Path) -> FavoritePathProbe {
    let metadata = fs::metadata(path).or_else(|error| {
        if error.kind() == ErrorKind::NotFound {
            // A broken link still exists and can be opened in its parent folder.
            fs::symlink_metadata(path)
        } else {
            Err(error)
        }
    });
    match metadata {
        Ok(metadata) => FavoritePathProbe::Resolved {
            is_file: metadata.is_file(),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => FavoritePathProbe::Missing,
        Err(_) => FavoritePathProbe::Unavailable,
    }
}

pub async fn probe_favorite_path(path: String) -> FavoritePathProbe {
    match probe_path(2500, move || favorite_path_type(Path::new(&path))).await {
        Ok(Some(result)) => result,
        Ok(None) => FavoritePathProbe::Unavailable,
        Err(_) => FavoritePathProbe::TimedOut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn exists(path: &Path) -> Option<bool> {
        path_exists_with_timeout(path.to_string_lossy().into_owned(), 10_000, false).await
    }

    #[tokio::test]
    async fn a_missing_local_file_does_not_exist() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(exists(temp.path()).await, Some(true));
        assert_eq!(exists(&temp.path().join("a.txt")).await, Some(false));
    }

    #[tokio::test]
    async fn only_a_clear_answer_counts_as_missing() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a.txt");
        fs::write(&file, "a").unwrap();
        assert_eq!(exists(&file.join("b")).await, Some(false));
        let file = file.to_string_lossy().into_owned();
        assert_eq!(
            path_exists_with_timeout(file, 10_000, true).await,
            Some(false)
        );

        #[cfg(unix)]
        {
            // Stands for any error that says nothing about the path, also when run as root.
            let link = temp.path().join("link");
            std::os::unix::fs::symlink(&link, &link).unwrap();
            assert_eq!(exists(&link).await, None);
            assert_eq!(exists(&link.join("b")).await, None);

            for (code, is_missing) in [
                (libc::ENOENT, true),
                (libc::ENOTDIR, true),
                (libc::EHOSTDOWN, false),
                (libc::ENOTCONN, false),
                (libc::ESTALE, false),
                (libc::EACCES, false),
                (libc::EIO, false),
            ] {
                let error = std::io::Error::from_raw_os_error(code);
                assert_eq!(is_missing_error(&error), is_missing, "{error}");
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_file_on_a_share_that_is_not_connected_is_unknown() {
        let share = crate::dir_reader::linux_gvfs_root().join("smb-share:server=vela-test,share=a");
        assert_eq!(drive_root(&share.join("b/c.txt")), Some(share.clone()));
        assert_eq!(exists(&share.join("b/c.txt")).await, None);
        assert_eq!(exists(&share).await, None);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_file_on_a_drive_that_is_not_connected_is_unknown() {
        let root_of = |path: &str| drive_root(Path::new(path)).unwrap();
        assert_eq!(root_of("C:/a/b.txt"), Path::new("C:/"));
        assert_eq!(root_of("//nas/media/a/b.txt"), Path::new("//nas/media/"));

        let free_root = (b'D'..=b'Z')
            .map(|letter| PathBuf::from(format!("{}:/", letter as char)))
            .find(|root| !root.exists())
            .unwrap();
        assert_eq!(exists(&free_root.join("a/b.txt")).await, None);
    }
}
