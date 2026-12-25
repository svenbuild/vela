// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

mod text_save;

#[cfg(all(test, target_os = "linux"))]
pub(crate) use text_save::content_hash;
pub use text_save::SaveTextFileOutcome;
pub(crate) use text_save::{file_content_hash, hex};

#[derive(Debug, Serialize)]
pub struct ReadTextPreviewResult {
    pub bytes: Vec<u8>,
    pub truncated: bool,
    /// Hash of the whole file, as `save_text_file` expects it. None when `bytes` is only its start.
    pub content_hash: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlatformInfo {
    pub os: String,
}

const MAX_TEXT_PREVIEW_BYTES: u64 = 16 * 1024 * 1024;
const TEXT_SNIFF_BYTES: u64 = 8 * 1024;

fn absolute_path(path: &str) -> Result<PathBuf, String> {
    let resolved_path = PathBuf::from(path);
    if !resolved_path.is_absolute() {
        return Err(format!("Path is not absolute: {}", path));
    }
    Ok(resolved_path)
}

fn existing_file_path(path: &str) -> Result<PathBuf, String> {
    let resolved_path = absolute_path(path)?;
    if !resolved_path.exists() {
        return Err(crate::smb_share::explain_missing(&resolved_path)
            .unwrap_or_else(|| format!("File not found: {}", path)));
    }
    if !resolved_path.is_file() {
        return Err(format!("Path is not a file: {}", path));
    }
    Ok(resolved_path)
}

#[tauri::command]
pub async fn read_text_preview(
    path: String,
    max_bytes: u64,
) -> Result<ReadTextPreviewResult, String> {
    let resolved_path = existing_file_path(&path)?;
    let max_bytes = max_bytes.min(MAX_TEXT_PREVIEW_BYTES);

    let mut file = fs::File::open(&resolved_path)
        .map_err(|error| format!("Failed to open file: {}", error))?;

    let mut buffer = Vec::new();
    let read_amount = (&mut file)
        .take(max_bytes)
        .read_to_end(&mut buffer)
        .map_err(|error| format!("Failed to read file: {}", error))?;

    let truncated = if read_amount as u64 == max_bytes && max_bytes > 0 {
        let mut probe = [0u8; 1];
        match file.read(&mut probe) {
            Ok(extra) => extra > 0,
            Err(error) => return Err(format!("Failed to read file: {}", error)),
        }
    } else {
        false
    };

    Ok(ReadTextPreviewResult {
        content_hash: (!truncated).then(|| text_save::content_hash(&buffer)),
        bytes: buffer,
        truncated,
    })
}

fn looks_like_text(bytes: &[u8]) -> bool {
    // UTF-16 with BOM, but not UTF-32LE (FF FE 00 00), which the viewer cannot decode.
    if (bytes.starts_with(&[0xFF, 0xFE]) && !bytes.starts_with(&[0xFF, 0xFE, 0, 0]))
        || bytes.starts_with(&[0xFE, 0xFF])
    {
        return true;
    }

    let control_bytes = bytes
        .iter()
        .filter(|&&byte| byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r' | 0x0C | 0x1A | 0x1B))
        .count();

    !bytes.contains(&0) && control_bytes * 100 <= bytes.len()
}

#[tauri::command]
pub async fn is_text_file(path: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let resolved_path = existing_file_path(&path)?;
        let mut buffer = Vec::new();
        fs::File::open(&resolved_path)
            .map_err(|error| format!("Failed to open file: {}", error))?
            .take(TEXT_SNIFF_BYTES)
            .read_to_end(&mut buffer)
            .map_err(|error| format!("Failed to read file: {}", error))?;
        Ok(looks_like_text(&buffer))
    })
    .await
    .map_err(|error| format!("Text check failed: {}", error))?
}

#[tauri::command]
pub async fn read_file_binary(path: String) -> Result<Vec<u8>, String> {
    let resolved_path = existing_file_path(&path)?;
    fs::read(&resolved_path).map_err(|error| format!("Failed to read file: {}", error))
}

#[tauri::command]
pub async fn write_file_binary(path: String, data: Vec<u8>) -> Result<(), String> {
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    let resolved_path = absolute_path(&path)?;
    let parent_directory = resolved_path
        .parent()
        .ok_or_else(|| "Invalid target path".to_string())?;

    if !parent_directory.exists() {
        fs::create_dir_all(parent_directory)
            .map_err(|error| format!("Failed to create parent directory: {}", error))?;
    }

    fs::write(&resolved_path, data).map_err(|error| format!("Failed to write file: {}", error))
}

static RUNNING_SAVES: AtomicUsize = AtomicUsize::new(0);

struct RunningSave;

impl RunningSave {
    fn start() -> Self {
        RUNNING_SAVES.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for RunningSave {
    fn drop(&mut self) {
        RUNNING_SAVES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether Quick View saves a text. It closes itself then, once it knows that the save worked.
#[tauri::command]
pub fn is_text_save_running() -> bool {
    RUNNING_SAVES.load(Ordering::SeqCst) > 0
}

/// Saves an edited text file, see [`text_save::save`].
#[tauri::command]
pub async fn save_text_file(
    path: String,
    data: Vec<u8>,
    expected_content_hash: Option<String>,
) -> Result<SaveTextFileOutcome, String> {
    let _save = RunningSave::start();
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    let resolved_path = absolute_path(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        text_save::save(&resolved_path, &data, expected_content_hash.as_deref())
    })
    .await
    .map_err(|error| format!("Saving failed: {}", error))?
}

/// Saves the text as a new file next to `path` and returns the path of that copy.
#[tauri::command]
pub async fn save_text_file_copy(path: String, data: Vec<u8>) -> Result<String, String> {
    let _save = RunningSave::start();
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    let resolved_path = absolute_path(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        text_save::save_copy(&resolved_path, &data)
            .map(|copy_path| copy_path.to_string_lossy().to_string())
    })
    .await
    .map_err(|error| format!("Saving failed: {}", error))?
}

#[tauri::command]
pub fn get_platform_info() -> PlatformInfo {
    PlatformInfo {
        os: std::env::consts::OS.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn text_preview_reports_truncation() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("note.txt");
        fs::write(&file_path, b"hello world").unwrap();
        let path = file_path.to_string_lossy().to_string();

        let short = read_text_preview(path.clone(), 5).await.unwrap();
        assert_eq!(short.bytes, b"hello");
        assert!(short.truncated);

        let full = read_text_preview(path, 64).await.unwrap();
        assert_eq!(full.bytes, b"hello world");
        assert!(!full.truncated);
        assert!(short.content_hash.is_none());
    }

    #[tokio::test]
    async fn text_file_is_saved_with_the_hash_of_its_preview() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("note.txt");
        fs::write(&file_path, b"loaded").unwrap();
        let path = file_path.to_string_lossy().to_string();
        let loaded = read_text_preview(path.clone(), 64).await.unwrap();

        let first = save_text_file(path.clone(), b"first".to_vec(), loaded.content_hash.clone())
            .await
            .unwrap();
        let second = save_text_file(path.clone(), b"second".to_vec(), loaded.content_hash)
            .await
            .unwrap();

        let saved_hash = read_text_preview(path.clone(), 64)
            .await
            .unwrap()
            .content_hash;
        assert_eq!(
            first,
            SaveTextFileOutcome::Saved {
                content_hash: saved_hash.clone().unwrap(),
                warning: None,
            }
        );
        assert_eq!(
            second,
            SaveTextFileOutcome::Conflict {
                disk_content_hash: saved_hash
            }
        );
        assert_eq!(fs::read(&file_path).unwrap(), b"first");

        let copy_path = save_text_file_copy(path, b"second".to_vec()).await.unwrap();
        assert_eq!(fs::read(copy_path).unwrap(), b"second");
    }

    #[test]
    fn text_sniff_accepts_text_and_rejects_binary() {
        assert!(looks_like_text(b"PROGRAM TEST\r\n\tVALUE=1\r\n"));
        assert!(looks_like_text("Grösse für Länge".as_bytes()));
        assert!(looks_like_text(&[b'G', b'r', 0xF6, b's', b's', b'e']));
        assert!(looks_like_text(&[0xFF, 0xFE, b'A', 0, b'B', 0]));
        assert!(!looks_like_text(&[0xFF, 0xFE, 0, 0, b'A', 0, 0, 0]));
        assert!(looks_like_text(b""));
        assert!(!looks_like_text(&[0x4D, 0x5A, 0x90, 0x00, 0x03]));
        assert!(!looks_like_text(&[0x01, 0x02, 0x03, 0x04, b'a']));
    }

    #[tokio::test]
    async fn is_text_file_reads_only_the_start() {
        let temp_dir = tempfile::tempdir().unwrap();
        let text_path = temp_dir.path().join("program.TUI");
        let mut content = vec![b'a'; TEXT_SNIFF_BYTES as usize];
        content.push(0);
        fs::write(&text_path, &content).unwrap();
        let binary_path = temp_dir.path().join("data.bin");
        fs::write(&binary_path, [0x00u8, 0x01, 0x02]).unwrap();

        assert!(is_text_file(text_path.to_string_lossy().to_string())
            .await
            .unwrap());
        assert!(!is_text_file(binary_path.to_string_lossy().to_string())
            .await
            .unwrap());
    }

    #[tokio::test]
    async fn binary_write_creates_parent_directory() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("nested").join("data.bin");
        let path = file_path.to_string_lossy().to_string();

        write_file_binary(path.clone(), vec![1, 2, 3])
            .await
            .unwrap();

        assert_eq!(read_file_binary(path).await.unwrap(), vec![1, 2, 3]);
    }

    #[tokio::test]
    async fn relative_paths_are_rejected() {
        assert!(read_text_preview("note.txt".to_string(), 5).await.is_err());
        assert!(read_file_binary("note.txt".to_string()).await.is_err());
        assert!(write_file_binary("note.txt".to_string(), vec![1])
            .await
            .is_err());
        assert!(save_text_file("note.txt".to_string(), vec![1], None)
            .await
            .is_err());
        assert!(save_text_file_copy("note.txt".to_string(), vec![1])
            .await
            .is_err());
    }
}
