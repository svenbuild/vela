// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct ReadTextPreviewResult {
    pub bytes: Vec<u8>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct PlatformInfo {
    pub os: String,
    pub arch: String,
}

fn existing_file_path(path: &str) -> Result<PathBuf, String> {
    let resolved_path = PathBuf::from(path);
    if !resolved_path.exists() {
        return Err(format!("File not found: {}", path));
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
    let max_bytes = usize::try_from(max_bytes)
        .map_err(|_| "max_bytes is too large for this platform".to_string())?;

    let mut file = fs::File::open(&resolved_path)
        .map_err(|error| format!("Failed to open file: {}", error))?;

    let mut buffer = vec![0u8; max_bytes];
    let read_amount = file
        .read(&mut buffer)
        .map_err(|error| format!("Failed to read file: {}", error))?;
    buffer.truncate(read_amount);

    let truncated = if read_amount == max_bytes && max_bytes > 0 {
        let mut probe = [0u8; 1];
        match file.read(&mut probe) {
            Ok(extra) => extra > 0,
            Err(error) => return Err(format!("Failed to read file: {}", error)),
        }
    } else {
        false
    };

    Ok(ReadTextPreviewResult {
        bytes: buffer,
        truncated,
    })
}

#[tauri::command]
pub async fn read_file_binary(path: String) -> Result<Vec<u8>, String> {
    let resolved_path = existing_file_path(&path)?;
    fs::read(&resolved_path).map_err(|error| format!("Failed to read file: {}", error))
}

#[tauri::command]
pub async fn write_file_binary(path: String, data: Vec<u8>) -> Result<(), String> {
    let resolved_path = PathBuf::from(&path);
    let parent_directory = resolved_path
        .parent()
        .ok_or_else(|| "Invalid target path".to_string())?;

    if !parent_directory.exists() {
        fs::create_dir_all(parent_directory)
            .map_err(|error| format!("Failed to create parent directory: {}", error))?;
    }

    fs::write(&resolved_path, data).map_err(|error| format!("Failed to write file: {}", error))
}

#[tauri::command]
pub fn get_platform_info() -> PlatformInfo {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };

    PlatformInfo {
        os: std::env::consts::OS.to_string(),
        arch: arch.to_string(),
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
    }

    #[tokio::test]
    async fn binary_write_creates_parent_directory() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("nested").join("data.bin");
        let path = file_path.to_string_lossy().to_string();

        write_file_binary(path.clone(), vec![1, 2, 3]).await.unwrap();

        assert_eq!(read_file_binary(path).await.unwrap(), vec![1, 2, 3]);
    }
}
