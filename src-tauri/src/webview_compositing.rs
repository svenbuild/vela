// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

#[cfg(any(test, target_os = "linux"))]
fn compositing_mode_value_disables_compositing(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|value| value != "0")
}

/// The same check WebKitGTK makes before it turns hardware acceleration on: a GL context for a
/// throwaway popup window. Without it WebKitGTK runs without compositing.
#[cfg(target_os = "linux")]
fn gtk_can_use_gl() -> bool {
    use gtk::prelude::*;

    let window = gtk::Window::new(gtk::WindowType::Popup);
    window.realize();
    let can_use_gl = window
        .window()
        .and_then(|gdk_window| gdk_window.create_gl_context().ok())
        .is_some_and(|context| context.realize().is_ok());
    // SAFETY: the window was created here and is not used after this.
    unsafe { window.destroy() };
    can_use_gl
}

/// WebKitGTK crashes on view transitions when compositing is off, so the frontend skips them in
/// that mode. Compositing is off when `WEBKIT_DISABLE_COMPOSITING_MODE` is set (any value except
/// "0") or when GTK cannot create a GL context (no GPU driver, a VM, remote X).
/// Not async, so it runs on the main thread that GTK needs.
#[tauri::command]
pub fn webview_compositing_disabled() -> bool {
    #[cfg(target_os = "linux")]
    {
        static DISABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *DISABLED.get_or_init(|| {
            compositing_mode_value_disables_compositing(
                std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").as_deref(),
            ) || !gtk_can_use_gl()
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::compositing_mode_value_disables_compositing;
    use std::ffi::OsStr;

    fn value_disables_compositing(value: &str) -> bool {
        compositing_mode_value_disables_compositing(Some(OsStr::new(value)))
    }

    #[test]
    fn compositing_stays_on_when_the_variable_is_unset_or_zero() {
        assert!(!compositing_mode_value_disables_compositing(None));
        assert!(!value_disables_compositing("0"));
    }
}
