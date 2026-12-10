// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use tauri::Emitter;

use super::server;
use super::types::{LanShareOptionsUpdate, LanShareResult, ON_LINKS_CHANGED, ON_SHARE_STOPPED};

/// Event with the new links of all shares after mDNS renamed the host.
const LINKS_CHANGED_EVENT: &str = "lan-share-links-changed";
/// Event with the id of a share that stopped at its stop time.
const SHARE_STOPPED_EVENT: &str = "lan-share-stopped";

#[tauri::command]
pub async fn start_lan_share(
    app: tauri::AppHandle,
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
            let _ = stopped_app.emit(SHARE_STOPPED_EVENT, &id);
        })
    });
    server::start_lan_share(path, share_mode, hub_paths, host_name, mdns, replace_id).await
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
    server::stop_lan_share(&id).await
}

#[tauri::command]
pub async fn stop_all_lan_shares() -> Result<(), String> {
    server::stop_all_lan_shares().await
}

#[tauri::command]
pub async fn set_lan_share_mdns(
    host_name: String,
    mdns: bool,
) -> Result<Vec<LanShareResult>, String> {
    server::set_lan_share_mdns(host_name, mdns).await
}
