// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

use crate::main_window_state;

pub const LABEL: &str = "main";
/// Further full windows (Settings > General > Allow multiple windows) are `main-1`, `main-2`, ...
const SECONDARY_PREFIX: &str = "main-";
/// Offset of a further window from the main window, so both stay visible.
const SECONDARY_OFFSET: f64 = 32.0;

static ALLOW_MULTIPLE_WINDOWS: AtomicBool = AtomicBool::new(false);
/// The main window was closed from outside while further windows were open, so it only hid.
static MAIN_CLOSED_WITH_SECONDARIES: AtomicBool = AtomicBool::new(false);
/// Further windows asked to close whose page has not answered yet, each request with its own id.
static PENDING_SECONDARY_CLOSES: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
static NEXT_CLOSE_REQUEST: AtomicUsize = AtomicUsize::new(1);
const SECONDARY_CLOSE_EVENT: &str = "secondary-window:close-requested";
/// A page that does not answer a close request in this time (still loading, hung) is closed by Vela.
const SECONDARY_CLOSE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
static NEXT_SECONDARY: AtomicUsize = AtomicUsize::new(1);

static CREATION: Mutex<()> = Mutex::new(());

/// Started only to answer a file dialog, Vela runs without its main window until the user opens it.
pub fn defer_creation<R: Runtime>(context: &mut tauri::Context<R>) {
    for window in &mut context.config_mut().app.windows {
        if window.label == LABEL {
            window.create = false;
        }
    }
}

/// Blocks until the window exists, so it must not run on the main thread: building a webview
/// from an event handler there deadlocks on Windows. `None` when the window already existed.
fn create(app: &AppHandle) -> Result<Option<WebviewWindow>, String> {
    let _creation = CREATION.lock().unwrap_or_else(PoisonError::into_inner);
    if app.get_webview_window(LABEL).is_some() {
        return Ok(None);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .ok_or("the main window is missing from the config")?;
    WebviewWindowBuilder::from_config(app, config)
        .and_then(|builder| builder.build())
        .map(Some)
        .map_err(|error| error.to_string())
}

pub fn is_secondary(label: &str) -> bool {
    label.strip_prefix(SECONDARY_PREFIX).is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

pub fn has_secondary_windows(app: &AppHandle) -> bool {
    app.webview_windows()
        .keys()
        .any(|label| is_secondary(label))
}

/// The page tells Vela the setting at startup and on every change.
#[tauri::command]
pub fn set_allow_multiple_windows(enabled: bool) {
    ALLOW_MULTIPLE_WINDOWS.store(enabled, Ordering::Relaxed);
}

pub fn allows_multiple_windows() -> bool {
    ALLOW_MULTIPLE_WINDOWS.load(Ordering::Relaxed)
}

pub fn next_secondary_label() -> String {
    format!(
        "{SECONDARY_PREFIX}{}",
        NEXT_SECONDARY.fetch_add(1, Ordering::Relaxed)
    )
}

/// Builds a further full window from the main window's config, a bit offset from the main
/// window. Like `create`, it must not run on the main thread.
pub fn create_secondary(app: &AppHandle, label: &str) -> Result<WebviewWindow, String> {
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .ok_or("the main window is missing from the config")?
        .clone();
    config.label = label.to_owned();
    config.create = false;
    // A minimized window reports a position far off screen, so the new window is then centered
    if let Some(main_window) = app
        .get_webview_window(LABEL)
        .filter(|window| !window.is_minimized().unwrap_or(true))
    {
        let scale = main_window.scale_factor().unwrap_or(1.0);
        if let (Ok(position), Ok(size)) = (main_window.outer_position(), main_window.inner_size()) {
            let position = position.to_logical::<f64>(scale);
            let size = size.to_logical::<f64>(scale);
            config.center = false;
            config.x = Some(position.x + SECONDARY_OFFSET);
            config.y = Some(position.y + SECONDARY_OFFSET);
            config.width = size.width;
            config.height = size.height;
        }
    }
    WebviewWindowBuilder::from_config(app, &config)
        .and_then(|builder| builder.build())
        .map_err(|error| error.to_string())
}

fn pending_secondary_closes() -> std::sync::MutexGuard<'static, Vec<(String, usize)>> {
    PENDING_SECONDARY_CLOSES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// A further window closes through its page, which waits for its file operations. A page that
/// does not answer in time is closed by Vela.
pub fn request_secondary_close(window: &tauri::Window) {
    let label = window.label().to_owned();
    let request = NEXT_CLOSE_REQUEST.fetch_add(1, Ordering::Relaxed);
    {
        let mut pending = pending_secondary_closes();
        if pending
            .iter()
            .any(|(pending_label, _)| *pending_label == label)
        {
            return;
        }
        pending.push((label.clone(), request));
    }
    let _ = window.emit_to(label.as_str(), SECONDARY_CLOSE_EVENT, ());
    let app = window.app_handle().clone();
    std::thread::spawn(move || {
        std::thread::sleep(SECONDARY_CLOSE_TIMEOUT);
        // Only this request: a later one of the same window has its own timeout
        let unanswered = {
            let mut pending = pending_secondary_closes();
            let before = pending.len();
            pending.retain(|entry| *entry != (label.clone(), request));
            pending.len() != before
        };
        if unanswered {
            if let Some(window) = app.get_webview_window(&label) {
                let _ = window.destroy();
            }
        }
    });
}

fn take_pending_close(label: &str) {
    pending_secondary_closes().retain(|(pending_label, _)| pending_label != label);
}

/// The page keeps its window open (file operations still run) and has told the user.
#[tauri::command]
pub fn keep_secondary_window_open(window: tauri::WebviewWindow) {
    take_pending_close(window.label());
}

/// The main window is on screen again, so closing the last further window no longer quits.
pub fn main_window_shown() {
    MAIN_CLOSED_WITH_SECONDARIES.store(false, Ordering::Relaxed);
}

/// Closing the main window from outside while further windows are open only hides it.
pub fn hide_main_for_secondaries(window: &tauri::Window) {
    MAIN_CLOSED_WITH_SECONDARIES.store(true, Ordering::Relaxed);
    let _ = window.hide();
}

/// After the last further window closed, a main window closed meanwhile closes too: Vela quits.
pub fn handle_secondary_destroyed(app: &AppHandle, label: &str) {
    take_pending_close(label);
    let others_open = app
        .webview_windows()
        .keys()
        .any(|other| other != label && is_secondary(other));
    let main_hidden = app
        .get_webview_window(LABEL)
        .is_some_and(|window| !window.is_visible().unwrap_or(true));
    if !others_open && main_hidden && MAIN_CLOSED_WITH_SECONDARIES.swap(false, Ordering::Relaxed) {
        #[cfg(windows)]
        crate::system_tray::request_close(app, crate::system_tray::CloseAction::QuitOrHide);
    }
}

/// Runs `then` with the main window, creating the window first when it isn't there yet.
pub fn with_main_window(app: &AppHandle, then: impl FnOnce(WebviewWindow) + Send + 'static) {
    if let Some(window) = app.get_webview_window(LABEL) {
        then(window);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let created_window = match create(&app) {
            Ok(created_window) => created_window,
            Err(error) => {
                log::error!("Failed to open the main window: {error}");
                return;
            }
        };
        let main_thread_app = app.clone();
        // On the main thread, as at startup: restoring the saved frame from another thread
        // deadlocks with the window-state plugin, which handles the window's events there.
        let _ = app.run_on_main_thread(move || {
            if let Some(window) = created_window {
                main_window_state::restore_main_window_state(&window);
                #[cfg(windows)]
                crate::url_drop::setup(&main_thread_app);
            }
            if let Some(window) = main_thread_app.get_webview_window(LABEL) {
                then(window);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbered_main_labels_are_further_windows() {
        assert!(is_secondary("main-1"));
        assert!(is_secondary("main-12"));
        assert!(!is_secondary("main"));
        assert!(!is_secondary("main-"));
        assert!(!is_secondary("main-quick"));
        assert!(!is_secondary("quick-view"));
    }

    #[test]
    fn further_window_labels_count_up() {
        let first = next_secondary_label();
        let second = next_secondary_label();
        assert!(is_secondary(&first) && is_secondary(&second));
        assert_ne!(first, second);
    }
}
