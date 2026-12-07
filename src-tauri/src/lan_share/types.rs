// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use axum::Router;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

pub(super) const MDNS_SERVICE_TYPE: &str = "_http._tcp.local.";
pub(super) const HTTP_DEFAULT_PORT: u16 = 80;
pub(super) const HTTPS_DEFAULT_PORT: u16 = 443;
pub(super) const PORT_RANGE_START: u16 = 55000;
pub(super) const PORT_RANGE_END: u16 = 55999;
/// How long a stopped share lets running transfers finish before it closes them.
pub(super) const SHUTDOWN_GRACE: std::time::Duration = std::time::Duration::from_secs(2);
pub(super) const FTP_MAX_UPLOAD_BYTES: usize = 512 * 1024 * 1024;

pub(super) static FTP_HTML: &str = include_str!("../../assets/lan_share/lan_share_ftp.html");
pub(super) static STREAM_HTML: &str = include_str!("../../assets/lan_share/lan_share_stream.html");

#[derive(Clone)]
pub(super) struct ShareState {
    pub(super) share_path: PathBuf,
    pub(super) file_hub: Option<Vec<PathBuf>>,
}

/// One running share: its own router, reached only under `/<name>/`.
#[derive(Clone)]
pub(super) struct Share {
    /// Never reused, unlike the name: a stop or mode switch for a share that is gone cannot
    /// reach a newer share that got the same name.
    pub(super) id: String,
    pub(super) name: String,
    pub(super) router: Router,
    /// Ends the running transfers of this share after it was stopped.
    pub(super) cancel: CancellationToken,
}

pub(super) type ShareList = Arc<RwLock<Vec<Share>>>;

/// The HTTP and HTTPS servers that carry every share. They run only while a share runs.
pub(super) struct RunningServer {
    pub(super) http_handle: axum_server::Handle<SocketAddr>,
    pub(super) http_task: tokio::task::JoinHandle<()>,
    pub(super) https_handle: Option<axum_server::Handle<SocketAddr>>,
    pub(super) https_task: Option<tokio::task::JoinHandle<()>>,
    /// Kept to swap the certificate when the host name changes.
    pub(super) tls_config: Option<axum_server::tls_rustls::RustlsConfig>,
    pub(super) mdns_daemon: Option<mdns_sd::ServiceDaemon>,
    /// mDNS name without `.local`, set in the settings.
    pub(super) host_name: String,
    /// mDNS name in the links: `host_name`, or the name mDNS picked after a clash (`explorer-2`).
    pub(super) link_host: String,
    pub(super) local_ip: Ipv4Addr,
    pub(super) http_port: u16,
    pub(super) https_port: Option<u16>,
    pub(super) shares: ShareList,
}

pub(super) type LinksChanged = Box<dyn Fn(Vec<LanShareResult>) + Send + Sync>;

/// Set by the commands; tells the app about links that changed by themselves. A callback keeps
/// the tauri event code out of the server, so the test binary does not link the webview runtime
/// (on Windows it then fails to start with STATUS_ENTRYPOINT_NOT_FOUND).
pub(super) static ON_LINKS_CHANGED: std::sync::OnceLock<LinksChanged> = std::sync::OnceLock::new();

pub(super) static LAN_SERVER: once_cell::sync::Lazy<Mutex<Option<RunningServer>>> =
    once_cell::sync::Lazy::new(|| Mutex::new(None));

#[derive(Serialize)]
pub struct LanShareResult {
    /// The app stops and switches the share by this id.
    pub id: String,
    /// The link name, `/<name>/`.
    pub name: String,
    pub address: String,
    pub mdns_address: Option<String>,
    pub ios_address: Option<String>,
}

#[derive(Serialize)]
pub(super) struct DirEntryInfo {
    pub(super) name: String,
    pub(super) is_dir: bool,
    pub(super) size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "fileId")]
    pub(super) file_id: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ListQuery {
    pub(super) path: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UploadQuery {
    pub(super) path: Option<String>,
}
