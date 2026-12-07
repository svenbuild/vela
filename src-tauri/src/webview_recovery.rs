// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

//! When the WebKitGTK web process of a window dies (a GStreamer or GPU driver abort, the memory
//! limit), the window stays black until the page is reloaded. Vela reloads it on its own.

use std::cell::Cell;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use webkit2gtk::{WebProcessTerminationReason, WebViewExt};

/// A page that dies again this soon after a reload is not reloaded again, so a page that
/// crashes on load does not loop.
const MIN_TIME_BETWEEN_RELOADS: Duration = Duration::from_secs(15);

static WATCHED_WEBVIEWS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn should_reload(reason: WebProcessTerminationReason, last_reload: Option<Instant>) -> bool {
    let unexpected = matches!(
        reason,
        WebProcessTerminationReason::Crashed | WebProcessTerminationReason::ExceededMemoryLimit
    );
    unexpected && last_reload.is_none_or(|time| time.elapsed() >= MIN_TIME_BETWEEN_RELOADS)
}

/// Runs once per webview; later page loads of the same webview are ignored.
pub fn watch<R: tauri::Runtime>(webview: &tauri::Webview<R>) {
    let label = webview.label().to_owned();
    {
        let mut watched = WATCHED_WEBVIEWS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if watched.contains(&label) {
            return;
        }
        watched.push(label.clone());
    }
    let _ = webview.with_webview(move |platform_webview| {
        let last_reload = Cell::new(None::<Instant>);
        platform_webview
            .inner()
            .connect_web_process_terminated(move |view, reason| {
                if !should_reload(reason, last_reload.get()) {
                    log::error!("The web process of {label} ended ({reason:?}), not reloading");
                    return;
                }
                log::warn!("The web process of {label} ended ({reason:?}), reloading the page");
                last_reload.set(Some(Instant::now()));
                view.reload();
            });
    });
}

pub fn forget(label: &str) {
    WATCHED_WEBVIEWS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|watched| watched != label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloads_after_a_crash_but_not_in_a_loop() {
        assert!(should_reload(WebProcessTerminationReason::Crashed, None));
        assert!(should_reload(
            WebProcessTerminationReason::ExceededMemoryLimit,
            None
        ));
        assert!(!should_reload(
            WebProcessTerminationReason::Crashed,
            Some(Instant::now())
        ));
        assert!(!should_reload(
            WebProcessTerminationReason::TerminatedByApi,
            None
        ));
    }
}
