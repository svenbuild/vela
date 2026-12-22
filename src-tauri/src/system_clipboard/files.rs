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

/// What Vela itself put on the clipboard last, and the clipboard's sequence number for it. As long
/// as the number is the same, nothing else is on the clipboard.
#[cfg(windows)]
static LAST_FILE_OFFER: std::sync::Mutex<Option<(u32, SystemClipboardFiles)>> =
    std::sync::Mutex::new(None);

#[cfg(windows)]
fn last_file_offer() -> std::sync::MutexGuard<'static, Option<(u32, SystemClipboardFiles)>> {
    LAST_FILE_OFFER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Vela's own files, when they are still what is on the clipboard.
#[cfg(windows)]
fn own_files_on_clipboard(sequence: u32) -> Option<SystemClipboardFiles> {
    last_file_offer()
        .as_ref()
        .filter(|(offered, _)| sequence != 0 && *offered == sequence)
        .map(|(_, files)| files.clone())
}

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
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::DataExchange::{
            EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber,
        };

        let owner = HWND(owner as _);
        with_open_clipboard(Some(owner), || unsafe {
            let sequence = GetClipboardSequenceNumber();
            if own_files_on_clipboard(sequence).is_none()
                || token.parse() != Ok(sequence)
                || GetClipboardOwner().ok() != Some(owner)
            {
                return Ok(None);
            }
            if paths.is_empty() {
                EmptyClipboard().map_err(|error| format!("EmptyClipboard failed: {error}"))?;
                *last_file_offer() = None;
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

pub(crate) fn read_system_clipboard_files_sync(
    #[cfg(windows)] owner: isize,
) -> Result<SystemClipboardFiles, String> {
    #[cfg(target_os = "windows")]
    {
        windows_read_file_clipboard(owner)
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
    *last_file_offer() = None;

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
    let files = SystemClipboardFiles {
        paths: hdrop_paths,
        operation: if is_move { "move" } else { "copy" }.to_string(),
        token: Some(sequence.to_string()),
    };
    *last_file_offer() = Some((sequence, files));
    Ok(sequence.to_string())
}

/// The paths of a `CF_HDROP`. Asking Windows for one path after the other reads the list from its
/// start each time, which takes minutes for 100,000 files.
#[cfg(windows)]
fn decode_hdrop_paths(data: &[u8]) -> Vec<String> {
    use windows::Win32::Globalization::{
        MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS,
    };

    // The start of `DROPFILES`: where the list begins, and at its end whether it is Unicode.
    let number_at = |start: usize| {
        let bytes = data.get(start..start + 4)?;
        Some(u32::from_ne_bytes(bytes.try_into().ok()?))
    };
    let (Some(start), Some(is_wide)) = (number_at(0), number_at(16)) else {
        return Vec::new();
    };
    let list = data.get(start as usize..).unwrap_or_default();
    let wide: Vec<u16> = if is_wide != 0 {
        list.chunks_exact(2)
            .map(|unit| u16::from_ne_bytes([unit[0], unit[1]]))
            .collect()
    } else {
        let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
        let mut wide = vec![0; list.len()];
        let length = unsafe { MultiByteToWideChar(CP_ACP, flags, list, Some(&mut wide)) };
        wide.truncate(length.max(0) as usize);
        wide
    };

    wide.split(|unit| *unit == 0)
        .take_while(|path| !path.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(target_os = "windows")]
fn windows_read_file_clipboard(owner: isize) -> Result<SystemClipboardFiles, String> {
    use windows::core::w;
    use windows::Win32::Foundation::{HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
        RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_MOVE};

    // Other programs read a new clipboard too, and need seconds for some thousand files.
    if let Some(files) = own_files_on_clipboard(unsafe { GetClipboardSequenceNumber() }) {
        return Ok(files);
    }

    let read_format = |format: u32| unsafe {
        let handle = HGLOBAL(
            GetClipboardData(format)
                .map_err(|error| error.to_string())?
                .0,
        );
        let pointer = GlobalLock(handle);
        if pointer.is_null() {
            return Err("GlobalLock failed".to_string());
        }
        let data = std::slice::from_raw_parts(pointer.cast::<u8>(), GlobalSize(handle)).to_vec();
        let _ = GlobalUnlock(handle);
        Ok(data)
    };

    // Only copies the data while the clipboard is open, as no other program can use it meanwhile.
    // Without a window as its owner, another reader could take the open clipboard away.
    let (drop_files, drop_effect, token) =
        super::windows::with_open_clipboard(Some(HWND(owner as _)), || unsafe {
            if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_err() {
                return Ok((Vec::new(), Vec::new(), GetClipboardSequenceNumber()));
            }
            let drop_files = read_format(CF_HDROP.0 as u32)
                .map_err(|error| format!("GetClipboardData CF_HDROP failed: {error}"))?;
            let drop_effect_format = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            let drop_effect = if IsClipboardFormatAvailable(drop_effect_format).is_ok() {
                read_format(drop_effect_format)
                    .map_err(|error| format!("GetClipboardData drop effect failed: {error}"))?
            } else {
                Vec::new()
            };
            // Last, as the number can change while another program hands over its data.
            Ok((drop_files, drop_effect, GetClipboardSequenceNumber()))
        })?;

    let is_move = drop_effect
        .first_chunk()
        .is_some_and(|effect| u32::from_ne_bytes(*effect) & DROPEFFECT_MOVE.0 != 0);
    Ok(SystemClipboardFiles {
        paths: decode_hdrop_paths(&drop_files),
        operation: if is_move { "move" } else { "copy" }.to_string(),
        token: Some(token.to_string()),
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

    #[cfg(windows)]
    fn hdrop(is_wide: bool, list: &[u8]) -> Vec<u8> {
        let mut data = 20u32.to_ne_bytes().to_vec();
        data.extend([0; 12]);
        data.extend(u32::from(is_wide).to_ne_bytes());
        data.extend(list);
        data
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_paths_of_a_file_drop() {
        let paths = [
            "C:\\folder\\Grün 😀.txt".to_string(),
            "D:\\b.txt".to_string(),
        ];
        let mut list: Vec<u8> = encode_hdrop_paths(&paths)
            .into_iter()
            .flat_map(u16::to_ne_bytes)
            .collect();
        // Windows may hand out more memory than was asked for
        list.extend([1; 7]);

        assert_eq!(super::decode_hdrop_paths(&hdrop(true, &list)), paths);
        assert_eq!(
            super::decode_hdrop_paths(&hdrop(false, b"C:\\a.txt\0D:\\b.txt\0\0rest")),
            ["C:\\a.txt", "D:\\b.txt"]
        );
        assert!(super::decode_hdrop_paths(&hdrop(true, &[0, 0])).is_empty());
        assert!(super::decode_hdrop_paths(&[20, 0, 0]).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn reads_a_very_long_file_drop_at_once() {
        let paths: Vec<_> = (0..100_000)
            .map(|index| format!("C:\\a folder with many files\\file {index}.txt"))
            .collect();
        let list: Vec<u8> = encode_hdrop_paths(&paths)
            .into_iter()
            .flat_map(u16::to_ne_bytes)
            .collect();
        let started = std::time::Instant::now();

        assert!(super::decode_hdrop_paths(&hdrop(true, &list)) == paths);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[cfg(windows)]
    #[test]
    fn own_files_count_only_until_the_clipboard_changes() {
        let files = super::SystemClipboardFiles {
            paths: vec!["C:\\a.txt".to_string()],
            operation: "move".to_string(),
            token: Some("7".to_string()),
        };

        *super::last_file_offer() = Some((7, files.clone()));
        let own = super::own_files_on_clipboard(7).unwrap();
        assert_eq!(
            (own.paths, own.operation),
            (files.paths.clone(), files.operation.clone())
        );
        assert!(super::own_files_on_clipboard(8).is_none());
        // Zero means that Windows does not tell the number
        *super::last_file_offer() = Some((0, files));
        assert!(super::own_files_on_clipboard(0).is_none());
        *super::last_file_offer() = None;
        assert!(super::own_files_on_clipboard(7).is_none());
    }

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
