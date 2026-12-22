// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod custom;
#[cfg(target_os = "windows")]
mod jsonc;
#[cfg(target_os = "linux")]
mod linux;
mod types;
#[cfg(target_os = "windows")]
mod windows;

#[allow(unused_imports)]
pub use types::{GetAvailableTerminalsResult, OpenTerminalResult, TerminalInfo};

#[cfg(target_os = "windows")]
use crate::process_runner::command_succeeds;
use std::collections::HashMap;
use std::path::Path;
#[cfg(target_os = "windows")]
use std::time::Duration;

#[cfg(target_os = "windows")]
pub(super) const COMMAND_LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);

#[tauri::command]
pub async fn get_available_terminals() -> GetAvailableTerminalsResult {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "windows")]
        {
            windows::get_available_terminals_windows()
        }
        #[cfg(target_os = "linux")]
        {
            linux::get_available_terminals_linux()
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            GetAvailableTerminalsResult {
                success: false,
                terminals: vec![],
                error: Some("Terminal detection is not supported on this platform".to_string()),
            }
        }
    })
    .await
    .unwrap_or_else(|join_error| GetAvailableTerminalsResult {
        success: false,
        terminals: vec![],
        error: Some(format!("Failed to detect terminals: {join_error}")),
    })
}

#[tauri::command]
pub async fn open_terminal(
    directory_path: String,
    terminal_id: String,
    as_admin: bool,
) -> OpenTerminalResult {
    let path_string = directory_path.clone();
    let path_exists_and_is_dir = tauri::async_runtime::spawn_blocking(move || {
        let path = Path::new(&path_string);
        path.exists() && path.is_dir()
    })
    .await
    .unwrap_or(false);

    if !path_exists_and_is_dir {
        return OpenTerminalResult::failed(format!("Directory not found: {directory_path}"));
    }

    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        {
            windows::open_terminal_windows(&directory_path, &terminal_id, as_admin)
        }
        #[cfg(target_os = "linux")]
        {
            linux::open_terminal_linux(&directory_path, &terminal_id, as_admin)
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            let _ = (directory_path, terminal_id, as_admin);
            OpenTerminalResult::failed("Opening terminal is not supported on this platform")
        }
    })
    .await
    .unwrap_or_else(|join_error| {
        OpenTerminalResult::failed(format!("Failed to open terminal: {join_error}"))
    })
}

#[tauri::command]
pub async fn open_custom_terminal(
    directory_path: String,
    program: String,
    args: Vec<String>,
    as_admin: bool,
) -> OpenTerminalResult {
    tauri::async_runtime::spawn_blocking(move || {
        custom::open_custom_terminal(&directory_path, &program, &args, as_admin)
    })
    .await
    .unwrap_or_else(|join_error| {
        OpenTerminalResult::failed(format!("Failed to open terminal: {join_error}"))
    })
}

#[tauri::command]
pub async fn validate_custom_terminal_program(program: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || {
        custom::custom_terminal_program_is_available(&program)
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
pub async fn get_terminal_icons() -> HashMap<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "windows")]
        {
            windows::get_terminal_icons_windows()
        }
        #[cfg(not(target_os = "windows"))]
        {
            HashMap::new()
        }
    })
    .await
    .unwrap_or_default()
}

pub(super) fn command_exists(cmd: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        command_succeeds("where", &[cmd], COMMAND_LOOKUP_TIMEOUT)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("PATH")
            .is_some_and(|path| program_in_folders(cmd, std::env::split_paths(&path)))
    }
}

/// Whether one of the `PATH` folders holds the program, by the rules of `which`.
#[cfg(not(target_os = "windows"))]
fn program_in_folders(cmd: &str, folders: impl IntoIterator<Item = std::path::PathBuf>) -> bool {
    use std::os::unix::ffi::OsStrExt;

    !cmd.is_empty()
        && folders.into_iter().any(|folder| {
            let program = folder.join(cmd);
            program.is_file()
                && std::ffi::CString::new(program.as_os_str().as_bytes())
                    // SAFETY: the name ends with a zero byte.
                    .is_ok_and(|name| unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 })
        })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn finds_the_programs_that_which_finds() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("bin");
        std::fs::create_dir_all(folder.join("folder")).unwrap();
        for (name, mode) in [("program", 0o755), ("text", 0o644)] {
            std::fs::write(folder.join(name), "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(folder.join(name), PermissionsExt::from_mode(mode)).unwrap();
        }
        symlink("program", folder.join("link")).unwrap();
        symlink("text", folder.join("text-link")).unwrap();
        symlink("missing", folder.join("broken")).unwrap();

        for (name, expected) in [
            ("program", true),
            ("link", true),
            ("text", false),
            ("text-link", false),
            ("folder", false),
            ("broken", false),
            ("missing", false),
            ("", false),
        ] {
            let folders = [temp.path().join("none"), folder.clone()];
            assert_eq!(program_in_folders(name, folders), expected, "{name}");
            if let Some(which) = crate::sandbox::find_program("which") {
                let mut which = std::process::Command::new(which);
                let output = which.arg(name).env("PATH", &folder).output().unwrap();
                assert_eq!(output.status.success(), expected, "which {name}");
            }
        }
    }
}
