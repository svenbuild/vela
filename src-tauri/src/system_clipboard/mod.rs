// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod files;
mod image;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(target_os = "linux"))]
mod text;
mod types;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::watch;

#[cfg(not(target_os = "linux"))]
pub use text::read_clipboard_change_token_sync;
pub use types::{
    SystemClipboardFiles, SystemClipboardImageInfo, SystemClipboardImagePasteResult,
    SystemClipboardSavedImage,
};

#[tauri::command]
pub async fn set_system_clipboard_files(
    window: tauri::WebviewWindow,
    paths: Vec<String>,
    operation: String,
) -> Result<Option<String>, String> {
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    #[cfg(not(windows))]
    let _ = window;

    tauri::async_runtime::spawn_blocking(move || {
        files::set_system_clipboard_files_sync(
            paths,
            operation,
            #[cfg(windows)]
            owner,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn read_system_clipboard_files() -> Result<SystemClipboardFiles, String> {
    tauri::async_runtime::spawn_blocking(files::read_system_clipboard_files_sync)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn stage_system_clipboard_virtual_files() -> Result<Vec<String>, String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(files::stage_clipboard_virtual_files_sync)
            .await
            .map_err(|error| error.to_string())?
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

#[tauri::command]
pub async fn discard_staged_virtual_files(paths: Vec<String>) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            crate::virtual_files::discard_staged_virtual_files(&paths)
        })
        .await
        .map_err(|error| error.to_string())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = paths;
        Ok(())
    }
}

#[tauri::command]
pub async fn replace_system_clipboard_files_if(
    window: tauri::WebviewWindow,
    token: String,
    paths: Vec<String>,
    operation: String,
) -> Result<Option<String>, String> {
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    #[cfg(not(windows))]
    let _ = window;

    tauri::async_runtime::spawn_blocking(move || {
        files::replace_system_clipboard_files_if_sync(
            token,
            paths,
            operation,
            #[cfg(windows)]
            owner,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn read_system_clipboard_image_info() -> Result<Option<SystemClipboardImageInfo>, String>
{
    tauri::async_runtime::spawn_blocking(image::read_system_clipboard_image_info_sync)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn paste_system_clipboard_image(
    destination_path: String,
) -> Result<SystemClipboardImagePasteResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        image::paste_system_clipboard_image_sync(&destination_path)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn save_system_clipboard_image_to_temp(
) -> Result<Option<SystemClipboardSavedImage>, String> {
    tauri::async_runtime::spawn_blocking(image::save_system_clipboard_image_to_temp_sync)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn paste_saved_clipboard_image(
    source_path: String,
    destination_path: String,
) -> Result<SystemClipboardImagePasteResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        image::paste_saved_clipboard_image_sync(&source_path, &destination_path)
    })
    .await
    .map_err(|error| error.to_string())?
}
