// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use super::server;
use super::types::{LanShareResult, LAN_SHARE_APP};

#[tauri::command]
pub async fn start_lan_share(
    app: tauri::AppHandle,
    path: String,
    share_mode: String,
    hub_paths: Option<Vec<String>>,
    host_name: String,
    replace_id: Option<String>,
) -> Result<LanShareResult, String> {
    LAN_SHARE_APP.get_or_init(|| app);
    server::start_lan_share(path, share_mode, hub_paths, host_name, replace_id).await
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
pub async fn set_lan_share_host_name(host_name: String) -> Result<Vec<LanShareResult>, String> {
    server::set_lan_share_host_name(host_name).await
}
