// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! Shell extensions that can hang a process (see `shell_blocklist`) are loaded in a short
//! child process of Vela, never in Vela itself. If the extension hangs, only the child
//! stops: a menu request kills it after a timeout and shows Vela's own entries only.

use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::open_with::types::{GetShellContextMenuResult, OpenWithResult};

/// Command line flag of the child: `--shell-extension-helper <request as JSON>`.
pub const SHELL_HELPER_FLAG: &str = "--shell-extension-helper";

const MENU_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MENU_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum ShellHelperRequest {
    LegacyMenu {
        file_path: String,
    },
    ModernMenu {
        file_paths: Vec<String>,
    },
    LegacyInvoke {
        file_path: String,
        command_id: u32,
        command_verb: Option<String>,
        command_name: Option<String>,
    },
    ModernInvoke {
        file_paths: Vec<String>,
        command_id: u32,
        command_name: Option<String>,
    },
}

/// In the child: runs the request and prints its result as JSON. Returns the exit code.
pub fn run_shell_helper(args: &[String]) -> i32 {
    let Some(request) = args
        .first()
        .and_then(|json| serde_json::from_str::<ShellHelperRequest>(json).ok())
    else {
        return 2;
    };
    let output = match request {
        ShellHelperRequest::LegacyMenu { file_path } => {
            serde_json::to_string(&super::get_shell_context_menu_impl(&file_path))
        }
        ShellHelperRequest::ModernMenu { file_paths } => {
            serde_json::to_string(&super::get_modern_context_menu_impl(&file_paths))
        }
        ShellHelperRequest::LegacyInvoke {
            file_path,
            command_id,
            command_verb,
            command_name,
        } => serde_json::to_string(&super::invoke_shell_command(
            &file_path,
            command_id,
            command_verb.as_deref(),
            command_name.as_deref(),
        )),
        ShellHelperRequest::ModernInvoke {
            file_paths,
            command_id,
            command_name,
        } => serde_json::to_string(&super::invoke_modern_context_menu_item_impl(
            &file_paths,
            command_id,
            command_name.as_deref(),
        )),
    };
    match output {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(_) => 1,
    }
}

fn helper_command(request: &ShellHelperRequest) -> Result<Command, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let json = serde_json::to_string(request).map_err(|error| error.to_string())?;
    let mut command = Command::new(exe);
    command.arg(SHELL_HELPER_FLAG).arg(json);
    Ok(command)
}

/// The menu read by the child. When the child fails or hangs, the menu has no shell
/// entries, like before: Vela's own entries stay usable.
pub fn menu_in_helper(request: &ShellHelperRequest) -> GetShellContextMenuResult {
    let read = || -> Result<GetShellContextMenuResult, String> {
        let output = crate::process_runner::run_command_captured_until(
            helper_command(request)?,
            None,
            MENU_TIMEOUT,
            MAX_MENU_OUTPUT_BYTES,
            &|| false,
        )
        .map_err(|error| error.describe("shell extension helper"))?;
        if !output.is_success() {
            return Err(format!("shell extension helper failed ({})", output.status));
        }
        serde_json::from_str(output.stdout.trim()).map_err(|error| error.to_string())
    };
    read().unwrap_or_else(|error| {
        log::warn!("shell menu without extensions: {error}");
        GetShellContextMenuResult {
            success: true,
            items: vec![],
            error: None,
        }
    })
}

/// Runs a menu command in the child. The command may open a dialog that stays open as
/// long as the user needs, so Vela does not wait for the child.
pub fn invoke_in_helper(request: &ShellHelperRequest) -> OpenWithResult {
    use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    let child = helper_command(request)
        .and_then(|mut command| command.spawn().map_err(|error| error.to_string()));
    match child {
        Ok(child) => {
            // A dialog of the command may come to the front over Vela.
            unsafe {
                let _ = AllowSetForegroundWindow(child.id());
            }
            crate::open_with::successful_result()
        }
        Err(error) => crate::open_with::failed_result(error),
    }
}
