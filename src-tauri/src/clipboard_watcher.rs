// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use tauri::AppHandle;

#[cfg(windows)]
use {crate::clipboard_source, std::time::Duration, tauri::Emitter};

#[cfg(windows)]
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(400);

#[cfg(windows)]
pub fn ensure_clipboard_watcher(app: AppHandle) {
    crate::windows_notifications::start(app);
}

#[cfg(windows)]
pub(crate) struct ClipboardWatcher {
    last_token: u32,
}

#[cfg(windows)]
impl ClipboardWatcher {
    pub(crate) fn new() -> Self {
        Self {
            last_token: clipboard_sequence_number(),
        }
    }

    pub(crate) fn refresh(&mut self, app: &AppHandle) {
        let next_token = clipboard_sequence_number();
        if self.last_token != next_token {
            clipboard_source::snapshot_clipboard_source_context(next_token);
            let _ = app.emit("system-clipboard-changed", next_token.to_string());
            self.last_token = next_token;
        }
    }
}

#[cfg(windows)]
pub(crate) fn clipboard_sequence_number() -> u32 {
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;

    unsafe { GetClipboardSequenceNumber() }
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

#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
pub fn ensure_system_clipboard_watcher(app: AppHandle) {
    ensure_clipboard_watcher(app);
}
