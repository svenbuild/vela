// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! Shell extensions that can hang a process (see `shell_blocklist`) are loaded in a short
//! child process of Vela, never in Vela itself. If the extension hangs, only the child
//! stops: a menu request kills it after a timeout and shows Vela's own entries only.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DispatchMessageW, EnumWindows, GetForegroundWindow,
    GetWindowThreadProcessId, IsWindowVisible, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
};

use crate::open_with::types::{GetShellContextMenuResult, OpenWithResult};

/// Command line flag of the child. The request comes as JSON on stdin, the result goes
/// as one line of JSON to stdout.
pub const SHELL_HELPER_FLAG: &str = "--shell-extension-helper";

const CREATE_NO_WINDOW: u32 = 0x08000000;
const MENU_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MENU_OUTPUT_BYTES: u64 = 16 * 1024 * 1024;
/// A command may show a modal dialog first; Vela waits for its answer this long.
const INVOKE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Windows a command opened keep the child alive for at most this long.
const WINDOWS_LIFETIME: Duration = Duration::from_secs(30 * 60);
/// Time a command gets to open its windows from another thread after it returned.
const WINDOWS_GRACE: Duration = Duration::from_secs(3);

static IN_HELPER: AtomicBool = AtomicBool::new(false);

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

/// Owner of dialogs opened by menu commands. In the child no window of Vela is used: a
/// dialog owned across processes would disable Vela's window while it is open.
pub fn dialog_owner() -> HWND {
    if IN_HELPER.load(Ordering::Relaxed) {
        HWND::default()
    } else {
        unsafe { GetForegroundWindow() }
    }
}

/// In the child: runs the request from stdin and prints its result. Exit code 2 means the
/// request could not be read, 1 that the result could not be written. The child ends
/// without cleaning up, because unloading the extension can hang as well.
pub fn run_shell_helper() -> i32 {
    let code = run_request();
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    code
}

fn run_request() -> i32 {
    IN_HELPER.store(true, Ordering::Relaxed);
    // COM stays initialized until the end: the handlers' own CoUninitialize then does not
    // unload the extension, which could hang before the result is written.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let mut input = String::new();
    let request = std::io::stdin()
        .read_to_string(&mut input)
        .ok()
        .and_then(|_| serde_json::from_str::<ShellHelperRequest>(&input).ok());
    let Some(request) = request else {
        return 2;
    };
    let is_invoke = matches!(
        request,
        ShellHelperRequest::LegacyInvoke { .. } | ShellHelperRequest::ModernInvoke { .. }
    );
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
    let Ok(json) = output else {
        return 1;
    };
    let mut stdout = std::io::stdout();
    let _ = writeln!(stdout, "{json}");
    let _ = stdout.flush();

    if is_invoke {
        keep_command_windows_open();
    }
    0
}

/// A command can open windows that live in the child (dialogs, progress). They stay until
/// the user closes them; the child handles their messages meanwhile.
fn keep_command_windows_open() {
    let started = Instant::now();
    while started.elapsed() < WINDOWS_LIFETIME {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if started.elapsed() > WINDOWS_GRACE && !has_visible_window() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn has_visible_window() -> bool {
    unsafe extern "system" fn check(window: HWND, found: LPARAM) -> BOOL {
        let mut process_id = 0;
        GetWindowThreadProcessId(window, Some(&mut process_id));
        if process_id == GetCurrentProcessId() && IsWindowVisible(window).as_bool() {
            *(found.0 as *mut bool) = true;
            return false.into();
        }
        true.into()
    }
    let mut found = false;
    unsafe {
        let _ = EnumWindows(Some(check), LPARAM(&mut found as *mut bool as isize));
    }
    found
}

fn helper_command(request: &ShellHelperRequest) -> Result<(Command, String), String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let json = serde_json::to_string(request).map_err(|error| error.to_string())?;
    let mut command = Command::new(exe);
    command.arg(SHELL_HELPER_FLAG);
    Ok((command, json))
}

/// The menu read by the child. When the child fails or hangs, the menu has no shell
/// entries, like before: Vela's own entries stay usable.
pub fn menu_in_helper(request: &ShellHelperRequest) -> GetShellContextMenuResult {
    let read = || -> Result<GetShellContextMenuResult, String> {
        let (command, json) = helper_command(request)?;
        let output = crate::process_runner::run_command_captured_until(
            command,
            Some(&json),
            MENU_TIMEOUT,
            MAX_MENU_OUTPUT_BYTES,
            &|| false,
        )
        .map_err(|error| error.describe("shell extension helper"))?;
        if !output.is_success() {
            return Err(format!(
                "shell extension helper failed ({}): {}",
                output.status,
                output.error_text()
            ));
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

/// Runs a menu command in the child and returns its result once the command returned.
/// Windows the command left open keep the child running; it is killed after their lifetime.
pub fn invoke_in_helper(request: &ShellHelperRequest) -> OpenWithResult {
    let mut child = match spawn_invoke(request) {
        Ok(child) => child,
        Err(error) => return crate::open_with::failed_result(error),
    };
    // A dialog of the command may come to the front over Vela
    unsafe {
        let _ = AllowSetForegroundWindow(child.id());
    }
    let stdout = child.stdout.take();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        if let Some(stdout) = stdout {
            let _ = BufReader::new(stdout).read_line(&mut line);
        }
        let _ = sender.send(line);
    });

    let (result, lifetime) = match receiver.recv_timeout(INVOKE_TIMEOUT) {
        Ok(line) => (
            serde_json::from_str(line.trim()).unwrap_or_else(|_| {
                crate::open_with::failed_result("shell extension helper failed".to_string())
            }),
            WINDOWS_LIFETIME,
        ),
        Err(_) => (
            crate::open_with::failed_result("shell extension helper did not answer".to_string()),
            Duration::ZERO,
        ),
    };
    std::thread::spawn(move || end_child(child, lifetime));
    result
}

fn spawn_invoke(request: &ShellHelperRequest) -> Result<Child, String> {
    let (mut command, json) = helper_command(request)?;
    // Without a console window in debug builds, which would also count as a window of the command
    command.creation_flags(CREATE_NO_WINDOW);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let written = child
        .stdin
        .take()
        .map(|mut stdin| stdin.write_all(json.as_bytes()));
    if let Some(Err(error)) = written {
        let _ = child.kill();
        return Err(error.to_string());
    }
    Ok(child)
}

fn end_child(mut child: Child, lifetime: Duration) {
    let started = Instant::now();
    while started.elapsed() < lifetime {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    log::warn!("shell extension helper still running, stopped");
    let _ = child.kill();
    let _ = child.wait();
}
