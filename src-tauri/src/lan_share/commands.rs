// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use tauri::Emitter;

use super::server;
use super::types::{LanShareOptionsUpdate, LanShareResult, ON_LINKS_CHANGED, ON_SHARE_STOPPED};

/// Event with the new links of all shares after mDNS renamed the host.
const LINKS_CHANGED_EVENT: &str = "lan-share-links-changed";
/// Event with the id of a share that stopped at its stop time.
const SHARE_STOPPED_EVENT: &str = "lan-share-stopped";

/// The window that started each share: only this window shows it and can stop it.
#[derive(Default)]
struct ShareWindows {
    /// Share id to window label.
    owners: HashMap<String, String>,
    /// Closed further windows. Their labels are never used again.
    closed: HashSet<String>,
}

impl ShareWindows {
    /// Notes the window of a new share; false when the window closed while the share started.
    fn add(&mut self, id: &str, label: &str, replaced: Option<&str>) -> bool {
        if let Some(replaced) = replaced {
            self.owners.remove(replaced);
        }
        if self.closed.contains(label) {
            return false;
        }
        self.owners.insert(id.to_owned(), label.to_owned());
        true
    }

    fn take(&mut self, label: &str) -> Vec<String> {
        self.owners
            .extract_if(|_, window| window == label)
            .map(|(id, _)| id)
            .collect()
    }

    fn close(&mut self, label: &str) -> Vec<String> {
        self.closed.insert(label.to_owned());
        self.take(label)
    }
}

static SHARE_WINDOWS: LazyLock<Mutex<ShareWindows>> =
    LazyLock::new(|| Mutex::new(ShareWindows::default()));

fn share_windows() -> MutexGuard<'static, ShareWindows> {
    SHARE_WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn stop_shares(ids: Vec<String>) {
    for id in ids {
        let _ = server::stop_lan_share(&id).await;
    }
}

/// Stops the shares a closed further window started, so none goes on without a window that shows it.
pub async fn stop_closed_window_lan_shares(label: String) {
    let ids = share_windows().close(&label);
    stop_shares(ids).await;
}

/// Stops every share when the main window is gone.
pub async fn stop_every_lan_share() {
    share_windows().owners.clear();
    let _ = server::stop_all_lan_shares().await;
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn start_lan_share(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    path: String,
    share_mode: String,
    hub_paths: Option<Vec<String>>,
    host_name: String,
    mdns: bool,
    replace_id: Option<String>,
) -> Result<LanShareResult, String> {
    let stopped_app = app.clone();
    ON_LINKS_CHANGED.get_or_init(|| {
        Box::new(move |results| {
            let _ = app.emit(LINKS_CHANGED_EVENT, &results);
        })
    });
    ON_SHARE_STOPPED.get_or_init(|| {
        Box::new(move |id| {
            share_windows().owners.remove(&id);
            let _ = stopped_app.emit(SHARE_STOPPED_EVENT, &id);
        })
    });
    let result = server::start_lan_share(
        path,
        share_mode,
        hub_paths,
        host_name,
        mdns,
        replace_id.clone(),
    )
    .await?;

    let is_open = share_windows().add(&result.id, window.label(), replace_id.as_deref());
    if !is_open {
        stop_shares(vec![result.id.clone()]).await;
    }
    Ok(result)
}

#[tauri::command]
pub async fn set_lan_share_options(
    id: String,
    options: LanShareOptionsUpdate,
) -> Result<LanShareResult, String> {
    server::set_lan_share_options(id, options).await
}

/// Bytes of shared files sent since the app started.
#[tauri::command]
pub fn get_lan_share_bytes_sent() -> u64 {
    super::streaming::lan_bytes_sent()
}

#[tauri::command]
pub async fn stop_lan_share(id: String) -> Result<(), String> {
    share_windows().owners.remove(&id);
    server::stop_lan_share(&id).await
}

/// Stops the shares of the calling window; other windows keep theirs.
#[tauri::command]
pub async fn stop_all_lan_shares(window: tauri::WebviewWindow) {
    let ids = share_windows().take(window.label());
    stop_shares(ids).await;
}

#[tauri::command]
pub async fn set_lan_share_mdns(
    host_name: String,
    mdns: bool,
) -> Result<Vec<LanShareResult>, String> {
    server::set_lan_share_mdns(host_name, mdns).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_window_stops_only_its_own_shares() {
        let mut windows = ShareWindows::default();
        for (id, label) in [
            ("a", "main"),
            ("b", "main-1"),
            ("c", "main-1"),
            ("d", "main-12"),
        ] {
            assert!(windows.add(id, label, None));
        }

        let mut stopped = windows.close("main-1");
        stopped.sort();

        assert_eq!(stopped, ["b", "c"]);
        assert_eq!(windows.take("main"), ["a"]);
        assert_eq!(windows.take("main-12"), ["d"]);
    }

    #[test]
    fn a_share_that_starts_while_its_window_closes_is_not_kept() {
        let mut windows = ShareWindows::default();
        assert!(windows.close("main-1").is_empty());

        assert!(!windows.add("late", "main-1", None));
        assert!(windows.owners.is_empty());
    }

    #[test]
    fn a_mode_switch_replaces_the_old_share() {
        let mut windows = ShareWindows::default();
        windows.add("old", "main", None);
        windows.add("new", "main", Some("old"));

        assert_eq!(windows.take("main"), ["new"]);
    }
}
