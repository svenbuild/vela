// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod associated_programs;
mod explorer_command;
mod icon_utils;
mod open_path;
mod shell_helper;
mod shell_menu;
mod utils;

pub use associated_programs::get_associated_programs_impl;
pub use associated_programs::invoke_handler_for_files;
pub use explorer_command::get_modern_context_menu_impl;
pub use explorer_command::invoke_modern_context_menu_item_impl;
pub use icon_utils::icon_location_to_data_uri;
pub use open_path::open_paths_default_impl;
pub use shell_helper::{
    invoke_in_helper, menu_in_helper, run_shell_helper, ShellHelperRequest, SHELL_HELPER_FLAG,
};
pub use shell_menu::get_shell_context_menu_impl;
pub use shell_menu::invoke_shell_command;
pub use shell_menu::open_native_properties_impl;

use crate::open_with::types::OpenWithResult;
use crate::open_with::utils::{path_for_selection, prepare_shell_path};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, E_ABORT,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

// Only retry a shell launch when the handler failed. A refusal ends the action,
// including the rest of a multi-file selection.
fn shell_attempt(
    result: windows::core::Result<()>,
) -> Result<OpenWithResult, windows::core::Error> {
    match result {
        Ok(()) => Ok(super::successful_result()),
        // A cancelled action has no error message and must not count as an opened file.
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() || error.code() == E_ABORT => {
            Ok(OpenWithResult {
                success: false,
                error: None,
            })
        }
        Err(error)
            if error.code() == ERROR_ACCESS_DENIED.to_hresult()
                || error.code() == ERROR_ELEVATION_REQUIRED.to_hresult() =>
        {
            Ok(super::failed_result(error.to_string()))
        }
        Err(error) => Err(error),
    }
}

pub fn open_native_open_with_dialog_impl(file_path: &str) -> OpenWithResult {
    let native_path = path_for_selection(file_path);
    let file = Path::new(&native_path);
    if !file.exists() {
        return OpenWithResult {
            success: false,
            error: Some(format!("File not found: {}", file_path)),
        };
    }

    let absolute_path = prepare_shell_path(file_path);

    let verb_wide: Vec<u16> = std::ffi::OsStr::new("openas")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let file_wide: Vec<u16> = std::ffi::OsStr::new(&absolute_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.lpVerb = PCWSTR(verb_wide.as_ptr());
        sei.lpFile = PCWSTR(file_wide.as_ptr());
        sei.nShow = SW_SHOWNORMAL.0;
        sei.fMask = SEE_MASK_INVOKEIDLIST;

        // The shell verb would load the file's shell extensions in Vela; OpenAs_RunDLL runs outside
        let shell_result = if crate::shell_blocklist::has_blocked_shell_extension(file) {
            None
        } else {
            shell_attempt(ShellExecuteExW(&mut sei)).ok()
        };
        if let Some(result) = shell_result {
            result
        } else {
            use std::os::windows::process::CommandExt;
            let result = Command::new("rundll32.exe")
                .args(["shell32.dll,OpenAs_RunDLL", &absolute_path])
                .creation_flags(0x08000000)
                .spawn();

            match result {
                Ok(_) => OpenWithResult {
                    success: true,
                    error: None,
                },
                Err(spawn_error) => OpenWithResult {
                    success: false,
                    error: Some(format!("Failed to open dialog: {}", spawn_error)),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_NO_ASSOCIATION;

    #[test]
    fn shell_refusal_stops_without_launching_a_fallback() {
        for code in [
            ERROR_CANCELLED.to_hresult(),
            E_ABORT,
            ERROR_ACCESS_DENIED.to_hresult(),
            ERROR_ELEVATION_REQUIRED.to_hresult(),
        ] {
            let result = shell_attempt(Err(windows::core::Error::from_hresult(code)))
                .expect("a refusal must end the action");
            assert!(!result.success);
            assert_eq!(
                result.error.is_none(),
                code == ERROR_CANCELLED.to_hresult() || code == E_ABORT
            );
        }
    }

    #[test]
    fn shell_fallback_stays_available_for_missing_associations() {
        assert!(shell_attempt(Ok(())).unwrap().success);
        let error = windows::core::Error::from_hresult(ERROR_NO_ASSOCIATION.to_hresult());
        assert!(shell_attempt(Err(error)).is_err());
    }
}
