// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(not(any(target_os = "linux", windows)))]
use super::files::read_system_clipboard_files_sync;
#[cfg(not(any(target_os = "linux", windows)))]
use super::image::read_system_clipboard_image_info_sync;

#[cfg(target_os = "windows")]
use super::windows::ensure_windows_ole_initialized;

pub fn read_clipboard_change_token_sync() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        ensure_windows_ole_initialized();

        unsafe {
            use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

            return Ok(GetClipboardSequenceNumber().to_string());
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        unix_read_clipboard_change_token()
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn unix_read_clipboard_change_token() -> Result<String, String> {
    let files = read_system_clipboard_files_sync()?;
    if !files.paths.is_empty() {
        let files_hash = fnv1a_hash(files.paths.join("\0").as_bytes());
        return Ok(format!("files:{files_hash}|operation:{}", files.operation));
    }

    let image_info = read_system_clipboard_image_info_sync().unwrap_or_default();
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    let text = clipboard.get_text().unwrap_or_default();

    let image_hash = image_info.as_ref().map_or(0, |info| {
        fnv1a_hash(format!("{}x{}x{}", info.width, info.height, info.size_bytes).as_bytes())
    });

    let text_hash = fnv1a_hash_str_sample(&text, 4096);

    Ok(format!(
        "image:{image_hash}|text:{text_hash}|text_len:{}",
        text.len(),
    ))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn fnv1a_hash(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let mut hash = OFFSET;

    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }

    hash
}

#[cfg(not(any(target_os = "linux", windows)))]
fn fnv1a_hash_str_sample(text: &str, max_bytes: usize) -> u64 {
    let bytes = text.as_bytes();

    if bytes.len() <= max_bytes {
        return fnv1a_hash(bytes);
    }

    let half = max_bytes / 2;
    let mut sample = Vec::with_capacity(max_bytes);
    sample.extend_from_slice(&bytes[..half]);
    sample.extend_from_slice(&bytes[bytes.len() - half..]);
    fnv1a_hash(&sample)
}
