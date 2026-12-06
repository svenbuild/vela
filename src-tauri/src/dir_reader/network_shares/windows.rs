// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{NetworkLocation, NetworkProtocol};
use crate::utils::normalize_path;
use windows::core::{HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, ERROR_ALREADY_ASSIGNED, ERROR_DEVICE_ALREADY_REMEMBERED, ERROR_EXTENDED_ERROR, NO_ERROR,
    WIN32_ERROR,
};
use windows::Win32::NetworkManagement::WNet::{
    WNetAddConnection2W, WNetCancelConnection2W, WNetGetConnectionW, WNetGetLastErrorW,
    CONNECT_INTERACTIVE, CONNECT_TEMPORARY, CONNECT_UPDATE_PROFILE, NETRESOURCEW, RESOURCETYPE_DISK,
};
use windows::Win32::Storage::FileSystem::GetLogicalDrives;

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buffer: &[u16]) -> String {
    let length = buffer
        .iter()
        .position(|&character| character == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

fn describe_error(error_code: WIN32_ERROR) -> String {
    if error_code == ERROR_EXTENDED_ERROR {
        let mut provider_error = 0u32;
        let mut message_buffer = [0u16; 512];
        let mut provider_buffer = [0u16; 128];
        let lookup_result = unsafe {
            WNetGetLastErrorW(
                &mut provider_error,
                &mut message_buffer,
                &mut provider_buffer,
            )
        };

        if lookup_result == NO_ERROR {
            let message = from_wide(&message_buffer);

            if !message.trim().is_empty() {
                return message.trim().to_string();
            }
        }
    }

    let message = HRESULT::from_win32(error_code.0).message();

    if message.trim().is_empty() {
        format!("Windows error {}", error_code.0)
    } else {
        message.trim().to_string()
    }
}

fn drive_letter_remote_name(drive_letter: char) -> Option<String> {
    let local_name = to_wide(&format!("{}:", drive_letter));
    let mut remote_buffer = vec![0u16; 1024];
    let mut buffer_length = remote_buffer.len() as u32;
    let result = unsafe {
        WNetGetConnectionW(
            PCWSTR(local_name.as_ptr()),
            PWSTR(remote_buffer.as_mut_ptr()),
            &mut buffer_length,
        )
    };

    if result != NO_ERROR {
        return None;
    }

    Some(from_wide(&remote_buffer))
}

fn find_mapped_drive_letter(unc_path: &str) -> Option<char> {
    let wanted = unc_path.trim_end_matches('\\').to_lowercase();

    ('A'..='Z').find(|&drive_letter| {
        drive_letter_remote_name(drive_letter)
            .map(|remote_name| remote_name.trim_end_matches('\\').to_lowercase() == wanted)
            .unwrap_or(false)
    })
}

fn drive_root(access_name: &str) -> String {
    normalize_path(&format!("{}\\", access_name.trim_end_matches('\\')))
}

pub(super) fn mount(location: &NetworkLocation) -> Result<String, String> {
    if location.protocol != NetworkProtocol::Smb || location.port.is_some_and(|port| port != 445) {
        return Err("networkLocations.errors.windowsSmb".to_string());
    }

    let (share, subfolder) = location
        .remote_path
        .split_once('/')
        .unwrap_or((&location.remote_path, ""));
    let unc = format!(r"\\{}\{}", location.host, share);
    let (root, new_mapping) = if location.map_drive {
        map_network_drive(&unc, location.username.as_deref())?
    } else {
        (drive_root(&unc), None)
    };
    let path = format!("{root}{subfolder}");

    if !std::fs::metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
        if let Some(letter) = new_mapping {
            let _ = disconnect_network_drive(&format!("{letter}:"));
        }
        return Err("networkLocations.errors.cannotOpen".to_string());
    }

    Ok(path)
}

fn map_network_drive(unc: &str, username: Option<&str>) -> Result<(String, Option<char>), String> {
    if let Some(letter) = find_mapped_drive_letter(unc) {
        return Ok((drive_root(&format!("{letter}:")), None));
    }

    let mut remote_name = to_wide(unc);
    let username = username.map(to_wide);
    let username = username
        .as_ref()
        .map_or(PCWSTR::null(), |wide| PCWSTR(wide.as_ptr()));
    let used_drives = unsafe { GetLogicalDrives() };

    for letter in ('D'..='Z').rev() {
        if used_drives & (1 << (letter as u32 - 'A' as u32)) != 0 {
            continue;
        }

        let mut local_name = to_wide(&format!("{letter}:"));
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_DISK,
            lpLocalName: PWSTR(local_name.as_mut_ptr()),
            lpRemoteName: PWSTR(remote_name.as_mut_ptr()),
            ..Default::default()
        };
        let result = unsafe {
            WNetAddConnection2W(
                &resource,
                PCWSTR::null(),
                username,
                CONNECT_INTERACTIVE | CONNECT_TEMPORARY,
            )
        };

        match result {
            NO_ERROR => return Ok((drive_root(&format!("{letter}:")), Some(letter))),
            ERROR_ALREADY_ASSIGNED | ERROR_DEVICE_ALREADY_REMEMBERED => continue,
            other => return Err(describe_error(other)),
        }
    }

    Err("networkLocations.errors.noDriveLetter".to_string())
}

pub fn disconnect_network_drive(drive_letter: &str) -> Result<(), String> {
    let local_name = to_wide(drive_letter);
    let result = unsafe {
        WNetCancelConnection2W(
            PCWSTR(local_name.as_ptr()),
            CONNECT_UPDATE_PROFILE,
            BOOL::from(false),
        )
    };

    if result != NO_ERROR {
        return Err(describe_error(result));
    }

    Ok(())
}
