// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Manager, Runtime, WebviewWindow, WebviewWindowBuilder};

use crate::main_window_state;

pub const LABEL: &str = "main";
/// Further full windows (Settings > General > Allow multiple windows) are `main-1`, `main-2`, ...
const SECONDARY_PREFIX: &str = "main-";
/// Offset of a further window from the main window, so both stay visible.
const SECONDARY_OFFSET: f64 = 32.0;

static ALLOW_MULTIPLE_WINDOWS: AtomicBool = AtomicBool::new(false);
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
    if let Some(main_window) = app.get_webview_window(LABEL) {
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
