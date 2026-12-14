// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

use super::{hex_digest, releases_url_override, MAX_INSTALLER_DOWNLOAD_BYTES};
use semver::Version;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use tempfile::TempDir;
use vela_maintenance::{copy_with_digest, verified_file};

struct PendingUpdate {
    folder: TempDir,
    payload: PathBuf,
    digest: String,
}

static PENDING: Mutex<Option<PendingUpdate>> = Mutex::new(None);

pub(super) static QUICK_VIEW_EDITS: AtomicBool = AtomicBool::new(false);
static WRITES: AtomicUsize = AtomicUsize::new(0);

/// Writes outside the copy, delete and archive job registries.
pub(crate) struct ActiveWrite;

impl ActiveWrite {
    pub(crate) fn start() -> Self {
        WRITES.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for ActiveWrite {
    fn drop(&mut self) {
        WRITES.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) fn discard_pending() {
    PENDING.lock().unwrap().take();
}

pub(super) fn restart_blocker() -> Option<&'static str> {
    if QUICK_VIEW_EDITS.load(Ordering::Acquire) {
        Some("editing")
    } else if WRITES.load(Ordering::Acquire) != 0 || crate::system_tray::has_running_file_jobs() {
        Some("busy")
    } else {
        None
    }
}

// The webview supplies download arguments. Only the matching asset and checksum list
// from the same newer Vela release may become executable.
pub(super) fn validate_release(
    current: &Version,
    portable: bool,
    name: &str,
    download: &str,
    checksums: &str,
) -> Result<(), String> {
    let suffix = if portable {
        super::WINDOWS_PORTABLE_ASSET_SUFFIX
    } else {
        "-windows-setup.exe"
    };
    let version = name
        .strip_prefix("Vela-")
        .and_then(|s| s.strip_suffix(suffix))
        .and_then(|s| Version::parse(s).ok())
        .filter(|v| v > current)
        .ok_or("Invalid Windows update version or package")?;
    if let Some(feed) = releases_url_override() {
        if [download, checksums]
            .iter()
            .all(|url| reqwest::Url::parse(url).is_ok_and(|u| u.origin() == feed.origin()))
        {
            return Ok(());
        }
    }
    let base = format!("https://github.com/svenbuild/vela/releases/download/v{version}");
    if download != format!("{base}/{name}") || checksums != format!("{base}/SHA256SUMS") {
        return Err("Invalid Vela release URLs".into());
    }
    Ok(())
}

pub(super) fn staging_folder(app: &tauri::AppHandle) -> Result<TempDir, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let cache =
        crate::app_dirs::resolve(app, crate::app_dirs::AppDir::Cache).map_err(|e| e.to_string())?;
    if [&exe, &cache]
        .iter()
        .any(|path| crate::dir_reader::path_is_on_network_volume(&path.to_string_lossy()))
    {
        return Err("Cannot install updates on a network drive".into());
    }
    if !crate::app_dirs::is_portable() && !exe.with_file_name("uninstall.exe").is_file() {
        return Err("Vela setup installation not found".into());
    }
    fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    tempfile::Builder::new()
        .prefix("vela-update-")
        .tempdir_in(cache)
        .map_err(|e| e.to_string())
}

fn extract_portable(zip_path: &Path, expected: &str, target: &Path) -> io::Result<String> {
    let file = verified_file(zip_path, expected)?;
    let mut zip = zip::ZipArchive::new(file)?;
    let entry = zip.by_name("vela.exe")?;
    let size = entry.size();
    if !entry.is_file() || size == 0 || size > MAX_INSTALLER_DOWNLOAD_BYTES {
        return Err(io::Error::other("Invalid portable executable"));
    }
    // Never use an archive path as a destination or unpack files into vela-data.
    let mut out = File::create_new(target)?;
    let (written, digest) = copy_with_digest(entry.take(size + 1), &mut out)?;
    if written != size {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
    }
    out.sync_all()?;
    Ok(digest)
}

pub(super) fn prepare(folder: TempDir, download: &Path, expected: String) -> Result<(), String> {
    let (payload, digest) = if crate::app_dirs::is_portable() {
        let payload = folder.path().join("portable.exe");
        let digest = extract_portable(download, &expected, &payload).map_err(|e| e.to_string())?;
        fs::remove_file(download).map_err(|e| e.to_string())?;
        (payload, digest)
    } else {
        let payload = folder.path().join("setup.exe");
        fs::rename(download, &payload).map_err(|e| e.to_string())?;
        (payload, expected)
    };
    *PENDING.lock().unwrap() = Some(PendingUpdate {
        folder,
        payload,
        digest,
    });
    Ok(())
}

pub(super) fn install(app: &tauri::AppHandle, failure: String) -> Result<&'static str, String> {
    if let Some(reason) = restart_blocker() {
        return Ok(reason);
    }
    let mut pending = PENDING.lock().unwrap();
    let update = pending.as_ref().ok_or("No Windows update is ready")?;
    let cache = update.folder.path().parent().unwrap();
    let helper = cache.join("vela-maintenance.exe");
    let mut file = tempfile::NamedTempFile::new_in(cache).map_err(|e| e.to_string())?;
    file.write_all(vela_helper_artifacts::UPDATE_HELPER_BYTES)
        .map_err(|e| e.to_string())?;
    drop(file.persist(&helper).map_err(|e| e.to_string())?);
    let expected = hex_digest(&Sha256::digest(vela_helper_artifacts::UPDATE_HELPER_BYTES));
    let _verified = verified_file(&helper, &expected).map_err(|e| e.to_string())?;
    if let Some(reason) = restart_blocker() {
        return Ok(reason);
    }
    Command::new(helper)
        .arg(std::process::id().to_string())
        .arg(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg(&update.payload)
        .arg(&update.digest)
        .arg(failure)
        .spawn()
        .map_err(|e| e.to_string())?;
    // The helper owns the staged files once it starts.
    let _ = pending.take().unwrap().folder.keep();
    drop(pending);
    crate::system_tray::quit_app(app);
    Ok("started")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_writes_and_quick_view_edits_block_restart() {
        let write = ActiveWrite::start();
        assert_eq!(restart_blocker(), Some("busy"));
        QUICK_VIEW_EDITS.store(true, Ordering::Release);
        drop(write);
        assert_eq!(restart_blocker(), Some("editing"));
        QUICK_VIEW_EDITS.store(false, Ordering::Release);
    }

    #[test]
    fn windows_release_must_match_repo_version_and_install_type() {
        let current = Version::new(1, 0, 10);
        let base = "https://github.com/svenbuild/vela/releases/download/v1.0.11";
        let name = "Vela-1.0.11-windows-setup.exe";
        let url = format!("{base}/{name}");
        let sums = format!("{base}/SHA256SUMS");
        assert!(validate_release(&current, false, name, &url, &sums).is_ok());
        assert!(validate_release(&current, true, name, &url, &sums).is_err());
        assert!(validate_release(
            &current,
            false,
            name,
            &url.replace("svenbuild", "other"),
            &sums
        )
        .is_err());
        assert!(validate_release(
            &current,
            false,
            name,
            &url,
            &sums.replace("1.0.11", "1.0.12")
        )
        .is_err());
        assert!(validate_release(&Version::new(1, 0, 11), false, name, &url, &sums).is_err());
    }

    #[test]
    fn portable_extracts_only_verified_root_executable() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("update.zip");
        let target = dir.path().join("portable.exe");
        let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
        for name in ["vela-data/settings", "../other", "vela.exe"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        let hash = hex_digest(&Sha256::digest(fs::read(&archive).unwrap()));
        assert!(extract_portable(&archive, "invalid", &target).is_err());
        assert!(!target.exists());
        let digest = extract_portable(&archive, &hash, &target).unwrap();
        assert_eq!(digest, hex_digest(&Sha256::digest(b"vela.exe")));
        assert_eq!(fs::read(&target).unwrap(), b"vela.exe");
        assert!(!dir.path().join("vela-data").exists());
    }
}
