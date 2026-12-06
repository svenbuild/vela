// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(not(any(target_os = "linux", windows)))]
use std::path::PathBuf;

#[cfg(not(any(target_os = "linux", windows)))]
use std::collections::HashSet;
#[cfg(not(any(target_os = "linux", windows)))]
use std::sync::Mutex;

#[cfg(target_os = "windows")]
use std::iter::once;

use super::types::SystemClipboardFiles;

#[cfg(target_os = "windows")]
use super::windows::{set_windows_clipboard_bytes, with_windows_clipboard};

#[cfg(windows)]
static LAST_FILE_OFFER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn set_system_clipboard_files_sync(
    paths: Vec<String>,
    operation: String,
    #[cfg(windows)] owner: isize,
) -> Result<Option<String>, String> {
    if paths.is_empty() {
        return Ok(None);
    }

    #[cfg(windows)]
    {
        use super::windows::with_open_clipboard;
        use windows::Win32::Foundation::HWND;

        with_open_clipboard(Some(HWND(owner as _)), || unsafe {
            windows_write_open_clipboard(&paths, operation == "move").map(Some)
        })
    }

    #[cfg(target_os = "linux")]
    {
        super::linux::set_files(paths, operation).map(Some)
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        unix_set_file_clipboard(&paths, &operation)?;
        Ok(None)
    }
}

pub(crate) fn replace_system_clipboard_files_if_sync(
    token: String,
    paths: Vec<String>,
    operation: String,
    #[cfg(windows)] owner: isize,
) -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        use super::windows::with_open_clipboard;
        use std::sync::atomic::Ordering;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::DataExchange::{
            EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber,
        };

        let owner = HWND(owner as _);
        with_open_clipboard(Some(owner), || unsafe {
            let sequence = GetClipboardSequenceNumber();
            if sequence == 0
                || sequence != LAST_FILE_OFFER.load(Ordering::Relaxed)
                || token.parse() != Ok(sequence)
                || GetClipboardOwner().ok() != Some(owner)
            {
                return Ok(None);
            }
            if paths.is_empty() {
                EmptyClipboard().map_err(|error| format!("EmptyClipboard failed: {error}"))?;
                LAST_FILE_OFFER.store(0, Ordering::Relaxed);
                Ok(Some(GetClipboardSequenceNumber().to_string()))
            } else {
                windows_write_open_clipboard(&paths, operation == "move").map(Some)
            }
        })
    }

    #[cfg(target_os = "linux")]
    {
        super::linux::replace_files_if(token, paths, operation)
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (token, paths, operation);
        Ok(None)
    }
}

pub(crate) fn read_system_clipboard_files_sync() -> Result<SystemClipboardFiles, String> {
    #[cfg(target_os = "windows")]
    {
        windows_read_file_clipboard()
    }

    #[cfg(target_os = "linux")]
    {
        super::linux::read_files()
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        unix_read_file_clipboard()
    }
}

// The system file list carries no cut/copy flag here, and it holds resolved paths instead of the
// links that were selected, so remember what the app itself put there.
#[cfg(not(any(target_os = "linux", windows)))]
static LAST_SET_FILES: Mutex<Option<SystemClipboardFiles>> = Mutex::new(None);

#[cfg(not(any(target_os = "linux", windows)))]
fn remember_set_files(files: Option<SystemClipboardFiles>) {
    if let Ok(mut last_set_files) = LAST_SET_FILES.lock() {
        *last_set_files = files;
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn files_match_clipboard(files: &SystemClipboardFiles, clipboard_paths: &[PathBuf]) -> bool {
    let resolved = |path: &PathBuf| path.canonicalize().unwrap_or_else(|_| path.clone());
    let set_paths: HashSet<PathBuf> = files
        .paths
        .iter()
        .map(|path| resolved(&PathBuf::from(path)))
        .collect();
    let read_paths: HashSet<PathBuf> = clipboard_paths.iter().map(resolved).collect();

    !set_paths.is_empty() && set_paths == read_paths
}

#[cfg(not(any(target_os = "linux", windows)))]
fn unix_set_file_clipboard(paths: &[String], operation: &str) -> Result<(), String> {
    remember_set_files(None);
    let path_bufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    clipboard
        .set()
        .file_list(&path_bufs)
        .map_err(|error| error.to_string())?;
    remember_set_files(Some(SystemClipboardFiles {
        paths: paths.to_vec(),
        operation: operation.to_string(),
        token: None,
    }));
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn unix_read_file_clipboard() -> Result<SystemClipboardFiles, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    let file_paths = match clipboard.get().file_list() {
        Ok(paths) => paths,
        Err(arboard::Error::ContentNotAvailable) => Vec::new(),
        Err(error) => return Err(error.to_string()),
    };

    if let Ok(last_set_files) = LAST_SET_FILES.lock() {
        if let Some(files) = last_set_files
            .as_ref()
            .filter(|files| files_match_clipboard(files, &file_paths))
        {
            return Ok(files.clone());
        }
    }

    let paths = file_paths
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();

    Ok(SystemClipboardFiles {
        paths,
        operation: "copy".to_string(),
        token: None,
    })
}

#[cfg(any(windows, test))]
fn format_hdrop_path(path: &str) -> String {
    let path = if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    };
    path.replace('/', "\\")
}

#[cfg(any(windows, test))]
fn encode_hdrop_paths(paths: &[String]) -> Vec<u16> {
    paths
        .iter()
        .flat_map(|path| path.encode_utf16().chain([0]))
        .chain([0])
        .collect()
}

#[cfg(target_os = "windows")]
unsafe fn windows_write_open_clipboard(paths: &[String], is_move: bool) -> Result<String, String> {
    use std::sync::atomic::Ordering;
    use windows::core::w;
    use windows::Win32::Foundation::{BOOL, HANDLE, POINT};
    use windows::Win32::System::DataExchange::{
        EmptyClipboard, GetClipboardSequenceNumber, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
    use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::DROPFILES;

    let hdrop_paths: Vec<_> = paths.iter().map(|path| format_hdrop_path(path)).collect();
    EmptyClipboard().map_err(|error| format!("EmptyClipboard failed: {error}"))?;
    LAST_FILE_OFFER.store(0, Ordering::Relaxed);

    let dropfiles_header_size = std::mem::size_of::<DROPFILES>();
    let wide_buffer = encode_hdrop_paths(&hdrop_paths);
    let allocation_size = dropfiles_header_size + wide_buffer.len() * 2;
    let global_handle = GlobalAlloc(GHND, allocation_size)
        .map_err(|error| format!("GlobalAlloc failed: {error}"))?;
    let locked_pointer = GlobalLock(global_handle);
    if locked_pointer.is_null() {
        return Err("GlobalLock failed".to_string());
    }

    let dropfiles = DROPFILES {
        pFiles: dropfiles_header_size as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };

    *(locked_pointer as *mut DROPFILES) = dropfiles;
    std::ptr::copy_nonoverlapping(
        wide_buffer.as_ptr(),
        locked_pointer.add(dropfiles_header_size) as *mut u16,
        wide_buffer.len(),
    );
    let _ = GlobalUnlock(global_handle);

    SetClipboardData(CF_HDROP.0 as u32, HANDLE(global_handle.0))
        .map_err(|error| format!("SetClipboardData CF_HDROP failed: {error}"))?;

    if let Some(first_path) = hdrop_paths.first() {
        let file_name_w_format = RegisterClipboardFormatW(w!("FileNameW"));
        let file_name_w: Vec<u16> = first_path.encode_utf16().chain(once(0)).collect();
        let file_name_w_bytes =
            std::slice::from_raw_parts(file_name_w.as_ptr() as *const u8, file_name_w.len() * 2);
        set_windows_clipboard_bytes(file_name_w_format, file_name_w_bytes)?;

        let file_name_format = RegisterClipboardFormatW(w!("FileName"));
        let file_name = format!("{first_path}\0");
        set_windows_clipboard_bytes(file_name_format, file_name.as_bytes())?;
    }

    let preferred_drop_effect_format = RegisterClipboardFormatW(w!("Preferred DropEffect"));
    let drop_effect = if is_move {
        DROPEFFECT_MOVE.0
    } else {
        DROPEFFECT_COPY.0
    };

    set_windows_clipboard_bytes(preferred_drop_effect_format, &drop_effect.to_ne_bytes())?;

    let text: Vec<u16> = hdrop_paths
        .join("\r\n")
        .encode_utf16()
        .chain(once(0))
        .collect();
    let text_bytes = std::slice::from_raw_parts(text.as_ptr().cast::<u8>(), text.len() * 2);
    set_windows_clipboard_bytes(CF_UNICODETEXT.0 as u32, text_bytes)?;
    let sequence = GetClipboardSequenceNumber();
    LAST_FILE_OFFER.store(sequence, Ordering::Relaxed);
    Ok(sequence.to_string())
}

#[cfg(target_os = "windows")]
fn windows_read_file_clipboard() -> Result<SystemClipboardFiles, String> {
    use windows::core::w;
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
        RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_MOVE};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    super::windows::with_open_clipboard(None, || unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_err() {
            return Ok(SystemClipboardFiles {
                paths: Vec::new(),
                operation: "copy".to_string(),
                token: Some(GetClipboardSequenceNumber().to_string()),
            });
        }

        let clipboard_handle = GetClipboardData(CF_HDROP.0 as u32)
            .map_err(|error| format!("GetClipboardData CF_HDROP failed: {error}"))?;
        let hdrop = HDROP(clipboard_handle.0);
        let file_count = DragQueryFileW(hdrop, 0xffffffff, None);
        let mut paths = Vec::with_capacity(file_count as usize);

        for file_index in 0..file_count {
            let required_length = DragQueryFileW(hdrop, file_index, None);
            let mut wide_buffer = vec![0u16; required_length as usize + 1];
            let copied_length = DragQueryFileW(hdrop, file_index, Some(&mut wide_buffer));
            if copied_length > 0 {
                wide_buffer.truncate(copied_length as usize);
                paths.push(String::from_utf16_lossy(&wide_buffer));
            }
        }

        let preferred_drop_effect_format = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        let mut operation = "copy".to_string();
        if IsClipboardFormatAvailable(preferred_drop_effect_format).is_ok() {
            let effect_handle = GetClipboardData(preferred_drop_effect_format)
                .map_err(|error| format!("GetClipboardData drop effect failed: {error}"))?;
            let effect_handle = HGLOBAL(effect_handle.0);
            if GlobalSize(effect_handle) >= std::mem::size_of::<u32>() {
                let effect_pointer = GlobalLock(effect_handle);
                if !effect_pointer.is_null() {
                    let drop_effect = *(effect_pointer as *const u32);
                    if drop_effect & DROPEFFECT_MOVE.0 != 0 {
                        operation = "move".to_string();
                    }
                    let _ = GlobalUnlock(effect_handle);
                }
            }
        }

        Ok(SystemClipboardFiles {
            paths,
            operation,
            token: Some(GetClipboardSequenceNumber().to_string()),
        })
    })
}

#[cfg(target_os = "windows")]
pub(crate) fn stage_clipboard_virtual_files_sync() -> Result<Vec<String>, String> {
    use std::thread::sleep;
    use std::time::Duration;
    use windows::Win32::System::Ole::{OleGetClipboard, OleInitialize, OleUninitialize};

    const CLIPBOARD_BUSY: windows::core::HRESULT = windows::core::HRESULT(0x800401D0_u32 as i32);

    std::thread::spawn(|| {
        with_windows_clipboard(|| unsafe {
            let is_ole_initialized = OleInitialize(None).is_ok();
            let mut data_object_result = OleGetClipboard();

            for _ in 0..8 {
                match &data_object_result {
                    Err(error) if error.code() == CLIPBOARD_BUSY => {
                        sleep(Duration::from_millis(15));
                        data_object_result = OleGetClipboard();
                    }
                    _ => break,
                }
            }

            let result = data_object_result
                .map_err(|error| format!("OleGetClipboard failed: {error}"))
                .and_then(|data_object| crate::virtual_files::stage_virtual_files(&data_object));

            if is_ole_initialized {
                OleUninitialize();
            }

            result
        })
    })
    .join()
    .map_err(|_| "Failed to read virtual files from the clipboard".to_string())?
}

#[cfg(all(test, unix, not(target_os = "linux")))]
mod unix_tests {
    use super::*;

    #[test]
    fn set_files_match_the_resolved_paths_the_clipboard_returns() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("target.txt");
        let link = temp.path().join("link.txt");
        std::fs::write(&target, b"x").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let files = SystemClipboardFiles {
            paths: vec![link.to_string_lossy().into_owned()],
            operation: "move".to_string(),
            token: None,
        };

        assert!(files_match_clipboard(
            &files,
            &[target.canonicalize().unwrap()]
        ));
        assert!(!files_match_clipboard(
            &files,
            &[temp.path().join("other.txt")]
        ));
        assert!(!files_match_clipboard(&files, &[]));
    }
}

#[cfg(test)]
mod tests {
    use super::{encode_hdrop_paths, format_hdrop_path};

    #[test]
    fn encodes_windows_file_drop_with_selected_paths_and_two_final_nuls() {
        let paths = [
            r"\\?\C:\folder\source-link",
            r"\\?\UNC\server\share\Grün.txt",
            "D:/a b.txt",
        ];
        let paths: Vec<_> = paths.iter().map(|path| format_hdrop_path(path)).collect();
        let encoded = encode_hdrop_paths(&paths);
        assert_eq!(
            String::from_utf16(&encoded).unwrap(),
            "C:\\folder\\source-link\0\\\\server\\share\\Grün.txt\0D:\\a b.txt\0\0",
        );
    }
}
