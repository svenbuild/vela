// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(not(target_os = "linux"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_os = "linux"))]
use std::sync::OnceLock;
#[cfg(not(target_os = "linux"))]
use std::thread;
#[cfg(not(target_os = "linux"))]
use std::time::Duration;

use tauri::AppHandle;
#[cfg(not(target_os = "linux"))]
use tauri::Emitter;

#[cfg(not(target_os = "linux"))]
use crate::clipboard_source;
#[cfg(not(target_os = "linux"))]
use crate::system_clipboard;

#[cfg(not(target_os = "linux"))]
static WATCHER_STARTED: AtomicBool = AtomicBool::new(false);
#[cfg(not(target_os = "linux"))]
static WATCHER_APP: OnceLock<AppHandle> = OnceLock::new();

#[cfg(not(target_os = "linux"))]
const POLL_INTERVAL_MS: u64 = 400;

#[cfg(not(target_os = "linux"))]
pub fn ensure_clipboard_watcher(app: AppHandle) {
    let _ = WATCHER_APP.get_or_init(|| app);

    if WATCHER_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let app_handle = WATCHER_APP
        .get()
        .expect("clipboard watcher app handle must be initialized")
        .clone();

    thread::spawn(move || {
        let mut last_token =
            system_clipboard::read_clipboard_change_token_sync().unwrap_or_default();

        loop {
            thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));

            let next_token = match system_clipboard::read_clipboard_change_token_sync() {
                Ok(token) => token,
                Err(_) => continue,
            };

            if next_token == last_token {
                continue;
            }

            clipboard_source::snapshot_clipboard_source_context();
            last_token = next_token.clone();
            let _ = app_handle.emit("system-clipboard-changed", next_token);
        }
    });
}

#[cfg(target_os = "linux")]
pub fn ensure_clipboard_watcher(app: AppHandle) {
    gtk::glib::idle_add_once(move || {
        static WATCHER: std::sync::Once = std::sync::Once::new();
        WATCHER.call_once(|| {
            if let Err(error) = crate::system_clipboard::watch(app) {
                log::warn!("Could not watch the clipboard: {error}");
            }
        });
    });
}

#[tauri::command]
pub fn ensure_system_clipboard_watcher(app: AppHandle) {
    ensure_clipboard_watcher(app);
}
