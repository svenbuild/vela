// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::{
    NetworkLocation, NetworkProtocol, NetworkWork, PendingMount, CONNECTION_CANCELLED,
    CONNECTION_TIMED_OUT, CONNECTION_TIMEOUT, MOUNT_CHANGED,
};
use crate::utils::normalize_path;
use std::time::Instant;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use windows::core::{HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, ERROR_ACCESS_DENIED, ERROR_ALREADY_ASSIGNED, ERROR_BAD_USERNAME, ERROR_CANCELLED,
    ERROR_DEVICE_ALREADY_REMEMBERED, ERROR_EXTENDED_ERROR, ERROR_INVALID_PASSWORD,
    ERROR_LOGON_FAILURE, ERROR_MORE_DATA, HANDLE, HWND, NO_ERROR, WIN32_ERROR,
};
use windows::Win32::NetworkManagement::NetManagement::{
    NERR_UseNotFound, NetApiBufferFree, NetUseGetInfo, USE_INFO_0,
};
use windows::Win32::NetworkManagement::WNet::{
    WNetAddConnection3W, WNetCancelConnection2W, WNetCloseEnum, WNetEnumResourceW,
    WNetGetConnectionW, WNetGetLastErrorW, WNetOpenEnumW, CONNECT_INTERACTIVE, CONNECT_TEMPORARY,
    CONNECT_UPDATE_PROFILE, NETRESOURCEW, RESOURCETYPE_DISK, RESOURCEUSAGE_NONE,
    RESOURCE_CONNECTED,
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
    if error_code == ERROR_CANCELLED {
        return CONNECTION_CANCELLED.into();
    }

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

pub(in crate::dir_reader) fn drive_letter_remote_name(drive_letter: &str) -> Option<String> {
    let local_name = to_wide(drive_letter);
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

/// UNC paths of the share connections that have no drive letter.
pub(in crate::dir_reader) fn deviceless_connections() -> Vec<String> {
    let mut handle = HANDLE::default();
    let opened = unsafe {
        WNetOpenEnumW(
            RESOURCE_CONNECTED,
            RESOURCETYPE_DISK,
            RESOURCEUSAGE_NONE,
            None,
            &mut handle,
        )
    };
    if opened != NO_ERROR {
        return Vec::new();
    }

    let mut remotes = Vec::new();
    // u64 keeps the NETRESOURCEW entries at the start of the buffer aligned.
    let mut buffer = vec![0u64; 2048];
    loop {
        let mut count = u32::MAX;
        let mut size = (buffer.len() * 8) as u32;
        let result =
            unsafe { WNetEnumResourceW(handle, &mut count, buffer.as_mut_ptr().cast(), &mut size) };
        if result == ERROR_MORE_DATA {
            buffer.resize(size as usize / 8 + 1, 0);
            continue;
        }
        if result != NO_ERROR {
            break;
        }
        let resources = unsafe {
            std::slice::from_raw_parts(buffer.as_ptr().cast::<NETRESOURCEW>(), count as usize)
        };
        for resource in resources {
            let has_letter = !resource.lpLocalName.is_null()
                && !unsafe { resource.lpLocalName.as_wide() }.is_empty();
            if !has_letter && !resource.lpRemoteName.is_null() {
                if let Ok(remote) = unsafe { resource.lpRemoteName.to_string() } {
                    remotes.push(remote);
                }
            }
        }
    }
    unsafe {
        let _ = WNetCloseEnum(handle);
    }
    remotes
}

fn is_mapping_for(letter: &str, unc: &str) -> bool {
    drive_letter_remote_name(letter).is_some_and(|remote| same_unc(&remote, unc))
}

fn same_unc(left: &str, right: &str) -> bool {
    left.trim_end_matches('\\').to_lowercase() == right.trim_end_matches('\\').to_lowercase()
}

fn deviceless_connection(unc: &str) -> Option<bool> {
    let name = to_wide(unc);
    let mut buffer = std::ptr::null_mut();
    unsafe {
        match NetUseGetInfo(PCWSTR::null(), PCWSTR(name.as_ptr()), 0, Some(&mut buffer)) {
            NERR_UseNotFound => Some(false),
            0 if !buffer.is_null() => {
                let info = &*buffer.cast::<USE_INFO_0>();
                let deviceless = info.ui0_local.is_null() || info.ui0_local.as_wide().is_empty();
                let remote = (!info.ui0_remote.is_null())
                    .then(|| info.ui0_remote.to_string().ok())
                    .flatten();
                NetApiBufferFree(Some(buffer.cast()));
                remote
                    .filter(|remote| deviceless && same_unc(remote, unc))
                    .map(|_| true)
            }
            _ => None,
        }
    }
}

pub(in crate::dir_reader) fn drive_root(access_name: &str) -> String {
    normalize_path(&format!("{}\\", access_name.trim_end_matches('\\')))
}

struct NewMapping {
    letter: Option<String>,
    unc: String,
    work: Option<NetworkWork>,
}

impl Drop for NewMapping {
    fn drop(&mut self) {
        if let Some(work) = self.work.take() {
            let letter = self.letter.take();
            let unc = std::mem::take(&mut self.unc);
            tauri::async_runtime::spawn_blocking(move || {
                let _work = work;
                let _ = disconnect_network_drive(
                    letter.as_deref(),
                    &unc,
                    Instant::now() + CONNECTION_TIMEOUT,
                );
            });
        }
    }
}

pub(super) async fn connect(
    window: tauri::Window,
    location: &NetworkLocation,
    token: CancellationToken,
    pause: watch::Sender<bool>,
) -> Result<PendingMount, String> {
    if location.protocol != NetworkProtocol::Smb || location.port.is_some_and(|port| port != 445) {
        return Err("networkLocations.errors.windowsSmb".to_string());
    }

    let (share, subfolder) = location
        .remote_path
        .split_once('/')
        .unwrap_or((&location.remote_path, ""));
    let unc = format!(r"\\{}\{}", location.host, share);
    let subfolder = subfolder.to_owned();
    let username = location.username.clone();
    let map_drive = location.map_drive;
    let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as isize;
    let work = NetworkWork::start(unc.trim_end_matches('\\').to_lowercase())?;
    let worker_token = token.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let hwnd = HWND(hwnd as *mut _);
        let token = worker_token;
        let mut work = Some(work);
        check_cancelled(&token)?;
        let (root, mapping) = if map_drive {
            let (letter, new) = map_network_drive(hwnd, &unc, username.as_deref(), &token, &pause)?;
            let root = drive_root(&letter);
            let mapping = new.then(|| NewMapping {
                letter: Some(letter),
                unc,
                work: work.take(),
            });
            (root, mapping)
        } else {
            let root = drive_root(&unc);
            let was_absent = deviceless_connection(&unc) == Some(false);
            check_cancelled(&token)?;
            let result = add_connection(hwnd, &unc, None, username.as_deref(), &pause);
            if result != NO_ERROR {
                return Err(describe_error(result));
            }
            let mapping = was_absent.then(|| NewMapping {
                letter: None,
                unc,
                work: work.take(),
            });
            (root, mapping)
        };
        check_cancelled(&token)?;

        let path = format!("{root}{subfolder}");
        if !std::fs::metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
            return Err("networkLocations.errors.cannotOpen".to_string());
        }

        check_cancelled(&token)?;
        Ok(match mapping {
            Some(mut mapping) => PendingMount::new(path, move |commit| {
                if commit {
                    drop(mapping.work.take());
                }
            }),
            None => PendingMount::existing(path),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

fn check_cancelled(token: &CancellationToken) -> Result<(), String> {
    if token.is_cancelled() {
        return Err(CONNECTION_CANCELLED.into());
    }
    Ok(())
}

fn add_connection(
    hwnd: HWND,
    unc: &str,
    letter: Option<&str>,
    username: Option<&str>,
    pause: &watch::Sender<bool>,
) -> WIN32_ERROR {
    let mut remote_name = to_wide(unc);
    let mut local_name = letter.map(to_wide);
    let username = username.map(to_wide);
    let username = username
        .as_ref()
        .map_or(PCWSTR::null(), |wide| PCWSTR(wide.as_ptr()));
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpLocalName: local_name
            .as_mut()
            .map_or(PWSTR::null(), |wide| PWSTR(wide.as_mut_ptr())),
        lpRemoteName: PWSTR(remote_name.as_mut_ptr()),
        ..Default::default()
    };
    let connect =
        |flags| unsafe { WNetAddConnection3W(hwnd, &resource, PCWSTR::null(), username, flags) };
    // The network part runs without a prompt, so the deadline still bounds it.
    let result = connect(CONNECT_TEMPORARY);
    if !needs_credentials(result) {
        return result;
    }
    // Only the credential prompt pauses the deadline.
    pause.send_replace(true);
    let result = connect(CONNECT_INTERACTIVE | CONNECT_TEMPORARY);
    pause.send_replace(false);
    result
}

fn needs_credentials(error: WIN32_ERROR) -> bool {
    matches!(
        error,
        ERROR_ACCESS_DENIED | ERROR_LOGON_FAILURE | ERROR_INVALID_PASSWORD | ERROR_BAD_USERNAME
    )
}

fn map_network_drive(
    hwnd: HWND,
    unc: &str,
    username: Option<&str>,
    token: &CancellationToken,
    pause: &watch::Sender<bool>,
) -> Result<(String, bool), String> {
    let used_drives = unsafe { GetLogicalDrives() };
    for offset in 0..26 {
        if used_drives & (1 << offset) != 0 {
            check_cancelled(token)?;
            let letter = format!("{}:", char::from(b'A' + offset));
            if is_mapping_for(&letter, unc) {
                return Ok((letter, false));
            }
        }
    }

    for letter in ('D'..='Z').rev() {
        if used_drives & (1 << (letter as u32 - 'A' as u32)) != 0 {
            continue;
        }

        check_cancelled(token)?;
        let local_name = format!("{letter}:");
        match add_connection(hwnd, unc, Some(&local_name), username, pause) {
            NO_ERROR => return Ok((local_name, true)),
            ERROR_ALREADY_ASSIGNED | ERROR_DEVICE_ALREADY_REMEMBERED => continue,
            other => return Err(describe_error(other)),
        }
    }

    Err("networkLocations.errors.noDriveLetter".to_string())
}

/// Disconnects a share mapped to `letter`, or the connection without a letter when it is `None`.
pub(in crate::dir_reader) async fn disconnect(
    letter: Option<String>,
    unc: String,
) -> Result<(), String> {
    let deadline = Instant::now() + CONNECTION_TIMEOUT;
    let work = NetworkWork::start(unc.trim_end_matches('\\').to_lowercase())?;
    tokio::time::timeout(CONNECTION_TIMEOUT, async move {
        tauri::async_runtime::spawn_blocking(move || {
            let _work = work;
            disconnect_network_drive(letter.as_deref(), &unc, deadline)
        })
        .await
        .map_err(|error| error.to_string())?
    })
    .await
    .unwrap_or_else(|_| Err(CONNECTION_TIMED_OUT.into()))
}

fn disconnect_network_drive(
    drive_letter: Option<&str>,
    unc: &str,
    deadline: Instant,
) -> Result<(), String> {
    if Instant::now() >= deadline {
        return Err(CONNECTION_TIMED_OUT.into());
    }
    let connected = match drive_letter {
        Some(letter) => is_mapping_for(letter, unc),
        None => deviceless_connection(unc) == Some(true),
    };
    if !unc.starts_with(r"\\") || !connected {
        return Err(MOUNT_CHANGED.into());
    }
    if Instant::now() >= deadline {
        return Err(CONNECTION_TIMED_OUT.into());
    }

    let name = to_wide(drive_letter.unwrap_or(unc));
    let result = unsafe {
        WNetCancelConnection2W(
            PCWSTR(name.as_ptr()),
            CONNECT_UPDATE_PROFILE,
            BOOL::from(false),
        )
    };

    if result != NO_ERROR {
        return Err(describe_error(result));
    }

    Ok(())
}
