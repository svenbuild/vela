// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, RwLock};
use std::time::{Duration, SystemTime};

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
/// How often the servers look for shares whose stop time has passed.
pub(super) const STOP_CHECK_INTERVAL: Duration = Duration::from_secs(30);
/// Wait after a wrong password, so guessing is slow.
pub(super) const WRONG_PASSWORD_DELAY: Duration = Duration::from_secs(1);

pub(super) static FTP_HTML: LazyLock<String> =
    LazyLock::new(|| with_shared_parts(include_str!("../../assets/lan_share/lan_share_ftp.html")));
pub(super) static STREAM_HTML: LazyLock<String> = LazyLock::new(|| {
    with_shared_parts(include_str!("../../assets/lan_share/lan_share_stream.html"))
});

fn with_shared_parts(page: &str) -> String {
    page.replace(
        "/* SHARED_CSS */",
        include_str!("../../assets/lan_share/lan_share_shared.css"),
    )
    .replace(
        "/* SHARED_JS */",
        include_str!("../../assets/lan_share/lan_share_shared.js"),
    )
}

/// The options of one share. They change while it runs, without a new router, so running
/// transfers go on.
#[derive(Default)]
pub(super) struct ShareOptions {
    pub(super) allow_upload: bool,
    pub(super) https_only: bool,
    /// SHA-256 of the password; None means no password.
    pub(super) password_hash: Option<[u8; 32]>,
    pub(super) stop_after_secs: Option<u64>,
    pub(super) stop_at: Option<SystemTime>,
    /// Cancelled (and replaced) when upload is turned off; ends the running uploads.
    pub(super) upload_stop: CancellationToken,
    /// Every password try passes it one after another; a wrong one holds it for a second.
    pub(super) wrong_password_gate: Arc<Mutex<()>>,
}

pub(super) type SharedOptions = Arc<RwLock<ShareOptions>>;

#[derive(Clone)]
pub(super) struct ShareState {
    pub(super) share_path: PathBuf,
    pub(super) file_hub: Option<Vec<PathBuf>>,
    pub(super) options: SharedOptions,
    /// Web mode: HTML is shown in the browser instead of downloaded.
    pub(super) render_html: bool,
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
    /// The same options as in the state of `router`; a mode switch hands them on.
    pub(super) options: SharedOptions,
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
    pub(super) mdns_daemon: Option<super::mdns::Registration>,
    /// mDNS name without `.local`, set in the settings.
    pub(super) host_name: String,
    /// mDNS name in the links: `host_name`, or the name mDNS picked after a clash (`explorer-2`).
    pub(super) link_host: String,
    pub(super) local_ip: Ipv4Addr,
    pub(super) http_port: u16,
    pub(super) https_port: Option<u16>,
    pub(super) shares: ShareList,
    /// Ends the task that stops shares at their stop time.
    pub(super) stop_checker: CancellationToken,
}

pub(super) type LinksChanged = Box<dyn Fn(Vec<LanShareResult>) + Send + Sync>;

/// Set by the commands; tells the app about links that changed by themselves. A callback keeps
/// the tauri event code out of the server, so the test binary does not link the webview runtime
/// (on Windows it then fails to start with STATUS_ENTRYPOINT_NOT_FOUND).
pub(super) static ON_LINKS_CHANGED: std::sync::OnceLock<LinksChanged> = std::sync::OnceLock::new();

pub(super) type ShareStopped = Box<dyn Fn(String) + Send + Sync>;

/// Set by the commands; tells the app the id of a share that stopped at its stop time.
pub(super) static ON_SHARE_STOPPED: std::sync::OnceLock<ShareStopped> = std::sync::OnceLock::new();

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
    /// Counts up with every result; the app ignores a result older than the one it has.
    pub revision: u64,
    pub has_password: bool,
    pub allow_upload: bool,
    pub https_only: bool,
    pub https_available: bool,
    pub stop_after_secs: Option<u64>,
}

/// New options for a running share. `password`: None keeps it, empty removes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanShareOptionsUpdate {
    pub allow_upload: bool,
    pub https_only: bool,
    pub stop_after_secs: Option<u64>,
    pub password: Option<String>,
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
