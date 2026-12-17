// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

mod types;
mod utils;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub(crate) use linux::find_desktop_file as find_linux_desktop_file;

#[tauri::command]
pub async fn set_default_app_for_mime(desktop_id: String, mime_type: String) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(move || {
        crate::system_integration::mime::set_default(&desktop_id, &mime_type)
    })
    .await
    .map_err(|error| error.to_string())?;

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (desktop_id, mime_type);
        Err("Setting a default app by MIME type is unsupported on this platform".into())
    }
}

pub use types::{GetAssociatedProgramsResult, GetShellContextMenuResult, OpenWithResult};
#[cfg(target_os = "windows")]
pub use windows::{icon_location_to_data_uri, run_shell_helper, SHELL_HELPER_FLAG};

use std::path::Path;
use std::process::Command;
#[cfg(not(windows))]
use utils::canonicalize_path;
#[cfg(windows)]
use utils::{explorer_path, path_for_selection};

/// Runs off the main thread: it starts helper processes on Linux and loads icons.
#[tauri::command]
pub async fn get_associated_programs(file_path: String) -> GetAssociatedProgramsResult {
    tauri::async_runtime::spawn_blocking(move || associated_programs(&file_path))
        .await
        .unwrap_or_else(|error| GetAssociatedProgramsResult {
            success: false,
            recommended_programs: vec![],
            other_programs: vec![],
            default_program: None,
            file_type: None,
            error: Some(error.to_string()),
        })
}

fn associated_programs(file_path: &str) -> GetAssociatedProgramsResult {
    #[cfg(target_os = "windows")]
    {
        windows::get_associated_programs_impl(file_path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::get_associated_programs_impl(file_path)
    }
}

/// The type a default app is stored for: the MIME type on Linux (it can depend on
/// the content), the extension on Windows. Used as the cache key of the app lists.
#[tauri::command]
pub async fn get_association_key(file_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || association_key(Path::new(&file_path)))
        .await
        .map_err(|error| error.to_string())?
}

fn association_key(path: &Path) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        linux::get_mime_type(path)
    }
    #[cfg(target_os = "windows")]
    {
        if path.is_dir() {
            return Ok("Folder".into());
        }
        crate::utils::path_extension_lowercase(path)
            .map(|extension| format!(".{extension}"))
            .ok_or_else(|| "File has no extension".into())
    }
}

/// Every installed app that can open files, for "Choose another app" (Linux only;
/// Windows uses the system dialog).
#[tauri::command]
pub async fn get_installed_apps() -> Result<Vec<types::AssociatedProgram>, String> {
    #[cfg(target_os = "linux")]
    return tauri::async_runtime::spawn_blocking(linux::installed_apps)
        .await
        .map_err(|error| error.to_string());

    #[cfg(not(target_os = "linux"))]
    Err("Listing installed apps is only supported on Linux".into())
}

fn failed_result(error_message: String) -> OpenWithResult {
    OpenWithResult {
        success: false,
        error: Some(error_message),
    }
}

fn successful_result() -> OpenWithResult {
    OpenWithResult {
        success: true,
        error: None,
    }
}

fn absolute_existing_path(file_path: &str) -> Option<String> {
    #[cfg(windows)]
    {
        if !Path::new(&path_for_selection(file_path)).exists() {
            return None;
        }
        Some(explorer_path(file_path))
    }
    #[cfg(not(windows))]
    {
        let file = Path::new(file_path);
        if !file.exists() {
            return None;
        }
        Some(canonicalize_path(file))
    }
}

fn arguments_for_single_file(arguments: &[String], absolute_file_path: &str) -> Vec<String> {
    let mut file_arg_added = false;
    let mut program_arguments: Vec<String> = arguments
        .iter()
        .map(|argument| {
            if argument.contains("%1") {
                file_arg_added = true;
                argument.replace("%1", absolute_file_path)
            } else {
                argument.clone()
            }
        })
        .collect();

    if !file_arg_added {
        program_arguments.push(absolute_file_path.to_string());
    }

    program_arguments
}

fn spawn_program(
    program_path: &str,
    program_arguments: &[String],
    working_file_path: &str,
) -> OpenWithResult {
    let mut command = Command::new(program_path);
    command.args(program_arguments);

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x00000008;
        command.creation_flags(DETACHED_PROCESS);
    }

    if let Some(parent_directory) = Path::new(working_file_path).parent() {
        if parent_directory.exists() {
            command.current_dir(parent_directory);
        }
    }

    match command.spawn() {
        Ok(_) => successful_result(),
        Err(spawn_error) => failed_result(format!("Failed to start program: {}", spawn_error)),
    }
}

/// Runs off the main thread: launching waits for the app to start (Linux) or for COM (Windows).
#[tauri::command]
pub async fn open_with_program(
    file_paths: Vec<String>,
    program_path: String,
    arguments: Vec<String>,
) -> OpenWithResult {
    tauri::async_runtime::spawn_blocking(move || {
        open_with_program_blocking(file_paths, program_path, arguments)
    })
    .await
    .unwrap_or_else(|error| failed_result(error.to_string()))
}

fn open_with_program_blocking(
    file_paths: Vec<String>,
    program_path: String,
    arguments: Vec<String>,
) -> OpenWithResult {
    if file_paths.is_empty() {
        return failed_result("No paths provided".to_string());
    }

    let mut absolute_file_paths: Vec<String> = Vec::with_capacity(file_paths.len());
    for file_path in &file_paths {
        match absolute_existing_path(file_path) {
            Some(absolute_file_path) => absolute_file_paths.push(absolute_file_path),
            None => return failed_result(format!("File not found: {}", file_path)),
        }
    }

    #[cfg(target_os = "windows")]
    if arguments.is_empty() {
        absolute_file_paths =
            match windows::invoke_handler_for_files(&program_path, &absolute_file_paths) {
                Ok(paths) => paths,
                Err(result) => return result,
            };
        if absolute_file_paths.is_empty() {
            return successful_result();
        }
    }

    #[cfg(target_os = "linux")]
    {
        if arguments.is_empty() {
            if let Some(result) = linux::open_with_desktop_id(&program_path, &absolute_file_paths) {
                return result;
            }
        }
    }

    if !Path::new(&program_path).exists() {
        return failed_result(format!("Program not found: {}", program_path));
    }

    let launches_once_per_file = arguments.iter().any(|argument| argument.contains("%1"));

    if !launches_once_per_file {
        let program_arguments: Vec<String> = arguments
            .iter()
            .chain(absolute_file_paths.iter())
            .cloned()
            .collect();
        return spawn_program(&program_path, &program_arguments, &absolute_file_paths[0]);
    }

    for absolute_file_path in &absolute_file_paths {
        let launch_result = spawn_program(
            &program_path,
            &arguments_for_single_file(&arguments, absolute_file_path),
            absolute_file_path,
        );
        if !launch_result.success {
            return launch_result;
        }
    }

    successful_result()
}

#[tauri::command]
pub async fn open_with_default(file_paths: Vec<String>) -> OpenWithResult {
    if file_paths.is_empty() {
        return failed_result("No paths provided".to_string());
    }

    on_shell_worker(
        move || {
            #[cfg(target_os = "windows")]
            {
                windows::open_paths_default_impl(&file_paths)
            }
            #[cfg(target_os = "linux")]
            {
                linux::open_paths_with_default_apps(&file_paths)
            }
        },
        failed_result,
    )
    .await
}

#[tauri::command]
pub fn open_native_open_with_dialog(file_path: String) -> OpenWithResult {
    #[cfg(target_os = "windows")]
    {
        windows::open_native_open_with_dialog_impl(&file_path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = file_path;
        OpenWithResult {
            success: false,
            error: Some("Native Open With dialog is only supported on Windows".to_string()),
        }
    }
}

/// Shell work (menus, opening files, menu commands) runs on a worker thread in its
/// own COM apartment, so a slow or hanging shell extension never blocks the main thread.
async fn on_shell_worker<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    failed: impl FnOnce(String) -> T,
) -> T {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        let initialized = unsafe {
            ::windows::Win32::System::Com::CoInitializeEx(
                None,
                ::windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        }
        .is_ok();
        let result = work();
        #[cfg(target_os = "windows")]
        if initialized {
            unsafe { ::windows::Win32::System::Com::CoUninitialize() };
        }
        result
    })
    .await
    .unwrap_or_else(|error| failed(error.to_string()))
}

fn failed_menu(error: String) -> GetShellContextMenuResult {
    GetShellContextMenuResult {
        success: false,
        items: vec![],
        error: Some(error),
    }
}

/// Shell extensions of these files can hang Vela, so they run in a child process.
#[cfg(target_os = "windows")]
fn needs_shell_helper<S: AsRef<str>>(paths: &[S]) -> bool {
    paths
        .iter()
        .any(|path| crate::shell_blocklist::has_blocked_shell_extension(Path::new(path.as_ref())))
}

#[tauri::command]
pub async fn get_shell_context_menu(file_path: String) -> GetShellContextMenuResult {
    on_shell_worker(
        move || {
            #[cfg(target_os = "windows")]
            {
                if needs_shell_helper(&[&file_path]) {
                    return windows::menu_in_helper(&windows::ShellHelperRequest::LegacyMenu {
                        file_path,
                    });
                }
                windows::get_shell_context_menu_impl(&file_path)
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = file_path;
                GetShellContextMenuResult {
                    success: false,
                    items: vec![],
                    error: Some("Shell context menu is only supported on Windows".to_string()),
                }
            }
        },
        failed_menu,
    )
    .await
}

#[tauri::command]
pub async fn invoke_shell_context_menu_item(
    file_path: String,
    command_id: u32,
    command_verb: Option<String>,
    command_name: Option<String>,
) -> OpenWithResult {
    on_shell_worker(
        move || {
            #[cfg(target_os = "windows")]
            {
                if needs_shell_helper(&[&file_path]) {
                    return windows::invoke_in_helper(&windows::ShellHelperRequest::LegacyInvoke {
                        file_path,
                        command_id,
                        command_verb,
                        command_name,
                    });
                }
                windows::invoke_shell_command(
                    &file_path,
                    command_id,
                    command_verb.as_deref(),
                    command_name.as_deref(),
                )
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = (file_path, command_id, command_verb, command_name);
                failed_result("Shell context menu is only supported on Windows".to_string())
            }
        },
        failed_result,
    )
    .await
}

#[tauri::command]
pub async fn get_modern_context_menu(file_paths: Vec<String>) -> GetShellContextMenuResult {
    on_shell_worker(
        move || {
            #[cfg(target_os = "windows")]
            {
                if needs_shell_helper(&file_paths) {
                    return windows::menu_in_helper(&windows::ShellHelperRequest::ModernMenu {
                        file_paths,
                    });
                }
                windows::get_modern_context_menu_impl(&file_paths)
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = file_paths;
                GetShellContextMenuResult {
                    success: false,
                    items: vec![],
                    error: Some("Modern context menu is only supported on Windows".to_string()),
                }
            }
        },
        failed_menu,
    )
    .await
}

#[tauri::command]
pub fn open_native_properties(file_paths: Vec<String>) -> OpenWithResult {
    #[cfg(target_os = "windows")]
    {
        // The property sheet loads the file's shell extensions in Vela's process.
        if file_paths
            .iter()
            .any(|path| crate::shell_blocklist::has_blocked_shell_extension(Path::new(path)))
        {
            // The frontend shows a translated text for this code.
            return failed_result("unavailableForFileType".to_string());
        }
        windows::open_native_properties_impl(&file_paths)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = file_paths;
        OpenWithResult {
            success: false,
            error: Some("Native properties dialog is only supported on Windows".to_string()),
        }
    }
}

#[tauri::command]
pub async fn invoke_modern_context_menu_item(
    file_paths: Vec<String>,
    command_id: u32,
    command_name: Option<String>,
) -> OpenWithResult {
    on_shell_worker(
        move || {
            #[cfg(target_os = "windows")]
            {
                if needs_shell_helper(&file_paths) {
                    return windows::invoke_in_helper(&windows::ShellHelperRequest::ModernInvoke {
                        file_paths,
                        command_id,
                        command_name,
                    });
                }
                windows::invoke_modern_context_menu_item_impl(
                    &file_paths,
                    command_id,
                    command_name.as_deref(),
                )
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = (file_paths, command_id, command_name);
                failed_result("Modern context menu is only supported on Windows".to_string())
            }
        },
        failed_result,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_work_runs_off_the_calling_thread() {
        let caller = std::thread::current().id();
        let ran_elsewhere = tauri::async_runtime::block_on(on_shell_worker(
            move || std::thread::current().id() != caller,
            |_| false,
        ));

        assert!(ran_elsewhere);
    }
}
