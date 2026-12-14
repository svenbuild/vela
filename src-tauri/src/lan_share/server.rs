// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

use axum::Router;
use tokio_util::sync::CancellationToken;

use super::handlers::{
    build_ftp_router, build_stream_dir_router, build_stream_router, build_web_router,
};
use super::mdns::{register_mdns, unregister_mdns, Registration};
use super::network::{bind_available_port, format_http_url, format_https_url, get_local_ipv4};
use super::shares::{
    build_share_dispatch_router, new_share_id, new_share_name, password_hash, remove_share,
    share_url_path,
};
use super::streaming::canonicalize_hub_paths;
use super::tls::{generate_self_signed_tls, reload_self_signed_tls};
use super::types::{
    LanShareOptionsUpdate, LanShareResult, RunningServer, Share, ShareState, SharedOptions,
    HTTPS_DEFAULT_PORT, HTTP_DEFAULT_PORT, LAN_SERVER, ON_LINKS_CHANGED, ON_SHARE_STOPPED,
    SHUTDOWN_GRACE, STOP_CHECK_INTERVAL,
};

/// Lowercase letters, digits and hyphens, 1 to 63 characters, no hyphen at either end.
pub fn is_valid_host_name(host_name: &str) -> bool {
    (1..=63).contains(&host_name.len())
        && host_name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !host_name.starts_with('-')
        && !host_name.ends_with('-')
}

fn check_host_name(host_name: &str) -> Result<(), String> {
    if is_valid_host_name(host_name) {
        Ok(())
    } else {
        Err(format!("Invalid host name: {host_name}"))
    }
}

/// The router of one share; it reads `options` on every request.
fn build_share_router(
    path: String,
    share_mode: &str,
    hub_paths: Option<Vec<String>>,
    options: SharedOptions,
) -> Result<Router, String> {
    let hub_paths = hub_paths.filter(|paths| paths.len() >= 2);
    let render_html = share_mode == "web";

    let state = if let Some(paths) = hub_paths {
        if share_mode != "stream" {
            return Err("Multi-file share requires stream mode".into());
        }
        let canonical = canonicalize_hub_paths(&paths)?;
        let share_path = canonical[0]
            .parent()
            .ok_or_else(|| "Invalid hub path".to_string())?
            .to_path_buf();
        ShareState {
            share_path,
            file_hub: Some(canonical),
            options,
            render_html,
        }
    } else {
        let share_path = PathBuf::from(&path);
        if !share_path.exists() {
            return Err("Path does not exist".into());
        }
        ShareState {
            share_path,
            file_hub: None,
            options,
            render_html,
        }
    };

    let is_directory = state.share_path.is_dir();
    Ok(match share_mode {
        "stream" if state.file_hub.is_some() || is_directory => build_stream_dir_router(state),
        "stream" | "web" if !is_directory => build_stream_router(state),
        "web" => build_web_router(state),
        "ftp" => build_ftp_router(state),
        _ => return Err(format!("Unknown share mode: {share_mode}")),
    })
}

/// Starts the HTTP server, the HTTPS server when TLS works, and the mDNS name when `mdns` is on.
async fn start_server(host_name: &str, mdns: bool) -> Result<RunningServer, String> {
    let local_ip = get_local_ipv4()?;
    let (http_listener, http_port) = bind_available_port(HTTP_DEFAULT_PORT, &[])?;
    let shares = Arc::new(RwLock::new(Vec::new()));
    let router = build_share_dispatch_router(Arc::clone(&shares), false);
    let https_router = build_share_dispatch_router(Arc::clone(&shares), true);

    // axum-server closes open connections when the grace time is over; axum::serve would wait
    // for every running download, so stopping the share could hang.
    let http_server = axum_server::from_tcp(http_listener)
        .map_err(|err| format!("Failed to bind HTTP port {http_port}: {err}"))?;
    let http_handle = axum_server::Handle::new();
    let http_serve_handle = http_handle.clone();

    let http_task = tokio::spawn(async move {
        http_server
            .handle(http_serve_handle)
            .serve(router.into_make_service())
            .await
            .ok();
    });

    // HTTPS is optional: without a bound port or a certificate, only HTTP links are shown.
    let mut https_port = None;
    let mut https_handle = None;
    let mut https_task = None;
    let mut tls_config = None;
    match bind_available_port(HTTPS_DEFAULT_PORT, &[http_port]) {
        Ok((listener, port)) => match generate_self_signed_tls(local_ip, host_name).await {
            Ok(config) => match axum_server::from_tcp_rustls(listener, config.clone()) {
                Ok(server) => {
                    let handle = axum_server::Handle::new();
                    let serve_handle = handle.clone();
                    https_task = Some(tokio::spawn(async move {
                        server
                            .handle(serve_handle)
                            .serve(https_router.into_make_service())
                            .await
                            .ok();
                    }));
                    https_handle = Some(handle);
                    https_port = Some(port);
                    tls_config = Some(config);
                }
                Err(err) => log::warn!("HTTPS setup failed (HTTP still works): {err}"),
            },
            Err(err) => log::warn!("TLS setup failed (HTTP still works): {err}"),
        },
        Err(err) => log::warn!("No HTTPS port (HTTP still works): {err}"),
    }

    Ok(RunningServer {
        http_handle,
        http_task,
        https_handle,
        https_task,
        tls_config,
        mdns_daemon: mdns
            .then(|| start_mdns(host_name, http_port, local_ip))
            .flatten(),
        host_name: host_name.to_string(),
        link_host: host_name.to_string(),
        local_ip,
        http_port,
        https_port,
        shares,
        stop_checker: start_stop_checker(),
    })
}

/// Stops shares whose stop time has passed. It compares with the wall clock, so a share also
/// stops on time after the computer slept.
fn start_stop_checker() -> CancellationToken {
    let token = CancellationToken::new();
    let cancelled = token.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                () = cancelled.cancelled() => return,
                () = tokio::time::sleep(STOP_CHECK_INTERVAL) => stop_expired_shares(SystemTime::now()).await,
            }
        }
    });
    token
}

async fn stop_expired_shares(now: SystemTime) {
    let mut server_lock = LAN_SERVER.lock().await;
    let Some(server) = server_lock.as_ref() else {
        return;
    };
    let expired: Vec<String> = server
        .shares
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|share| {
            share
                .options
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .stop_at
                .is_some_and(|stop_at| stop_at <= now)
        })
        .map(|share| share.id.clone())
        .collect();
    for id in expired {
        stop_share(&mut server_lock, &id).await;
        if let Some(on_share_stopped) = ON_SHARE_STOPPED.get() {
            on_share_stopped(id);
        }
    }
}

fn start_mdns(host_name: &str, http_port: u16, local_ip: Ipv4Addr) -> Option<Registration> {
    // Exercise link creation and renaming without sending multicast announcements.
    if cfg!(test) {
        return Some(Registration::Simulated);
    }
    match register_mdns(host_name, http_port, local_ip) {
        Ok(daemon) => {
            watch_mdns_renames(&daemon, host_name);
            Some(Registration::Active(daemon))
        }
        Err(err) => {
            log::warn!("mDNS registration failed (sharing still works via IP): {err}");
            None
        }
    }
}

/// The host name mDNS took instead of `<host_name>.local` after a clash in the network.
fn renamed_host(original: &str, new_name: &str, host_name: &str) -> Option<String> {
    if original != format!("{host_name}.local.") {
        return None;
    }
    new_name
        .strip_suffix(".local.")
        .filter(|name| *name != host_name && is_valid_host_name(name))
        .map(str::to_string)
}

/// mDNS renames the host when another device already uses the name; the links follow it.
fn watch_mdns_renames(daemon: &mdns_sd::ServiceDaemon, host_name: &str) {
    let Ok(events) = daemon.monitor() else {
        return;
    };
    let host_name = host_name.to_string();
    // Ends when the daemon shuts down.
    std::thread::spawn(move || {
        while let Ok(event) = events.recv() {
            if let mdns_sd::DaemonEvent::NameChange(change) = event {
                if let Some(new_host) = renamed_host(&change.original, &change.new_name, &host_name)
                {
                    tauri::async_runtime::spawn(follow_mdns_rename(host_name.clone(), new_host));
                }
            }
        }
    });
}

async fn follow_mdns_rename(host_name: String, new_host: String) {
    let mut server_lock = LAN_SERVER.lock().await;
    let Some(server) = server_lock.as_mut() else {
        return;
    };
    if server.host_name != host_name || server.link_host == new_host {
        return;
    }
    if let Some(config) = &server.tls_config {
        if let Err(err) = reload_self_signed_tls(config, server.local_ip, &new_host).await {
            log::warn!("Certificate for the renamed mDNS host failed: {err}");
        }
    }
    log::info!("mDNS name {host_name}.local is taken, links use {new_host}.local");
    server.link_host = new_host;

    if let Some(on_links_changed) = ON_LINKS_CHANGED.get() {
        on_links_changed(current_results(server));
    }
}

/// The links and options of a share. With HTTPS only, all links use HTTPS.
fn share_result(server: &RunningServer, share: &Share) -> LanShareResult {
    let options = share.options.read().unwrap_or_else(PoisonError::into_inner);
    let path = share_url_path(&share.name);
    let ip = server.local_ip.to_string();
    let mdns_host = format!("{}.local", server.link_host);
    let secure_host = if server.mdns_daemon.is_some() {
        mdns_host.clone()
    } else {
        ip.clone()
    };
    let https_port = server.https_port.filter(|_| options.https_only);
    let link = |host: &str| match https_port {
        Some(port) => format_https_url(host, port) + &path,
        None => format_http_url(host, server.http_port) + &path,
    };
    // Results are built under the server lock, so a higher revision is always the newer state.
    static REVISION: AtomicU64 = AtomicU64::new(0);
    LanShareResult {
        id: share.id.clone(),
        name: share.name.clone(),
        revision: REVISION.fetch_add(1, Ordering::Relaxed) + 1,
        address: link(&ip),
        mdns_address: server.mdns_daemon.as_ref().map(|_| link(&mdns_host)),
        ios_address: server
            .https_port
            .filter(|_| !options.https_only)
            .map(|port| format_https_url(&secure_host, port) + &path),
        has_password: options.password_hash.is_some(),
        allow_upload: options.allow_upload,
        https_only: options.https_only,
        https_available: server.https_port.is_some(),
        stop_after_secs: options.stop_after_secs,
    }
}

const STALE_SHARE: &str = "This share is no longer running";
/// The stop times the app offers: 1, 8 and 24 hours.
const STOP_TIMES_SECS: [u64; 3] = [3600, 8 * 3600, 24 * 3600];

/// Adds a share. The servers start with the first share and keep their ports for the next ones.
/// `replace_id` names a running share that the new one takes over (mode switch); its link name
/// stays. A replace of a share that is no longer running fails.
pub async fn start_lan_share(
    path: String,
    share_mode: String,
    hub_paths: Option<Vec<String>>,
    host_name: String,
    mdns: bool,
    replace_id: Option<String>,
) -> Result<LanShareResult, String> {
    check_host_name(&host_name)?;

    // Held until the share is stored, so a quick stop cannot close the server under it.
    let mut server_lock = LAN_SERVER.lock().await;
    // A mode switch keeps the options of the share it replaces; a new share starts with none.
    let options = match &replace_id {
        Some(id) => find_options(server_lock.as_ref(), id).ok_or(STALE_SHARE)?,
        None => SharedOptions::default(),
    };
    let router = build_share_router(path, &share_mode, hub_paths, Arc::clone(&options))?;
    if share_mode != "ftp" {
        // Only FTP shows the upload switch; leaving FTP turns upload off, so it does not come
        // back unseen with the next switch to FTP.
        let mut options = options.write().unwrap_or_else(PoisonError::into_inner);
        if options.allow_upload {
            options.allow_upload = false;
            std::mem::take(&mut options.upload_stop).cancel();
        }
    }
    if server_lock.is_none() {
        *server_lock = Some(start_server(&host_name, mdns).await?);
    }
    let server = server_lock
        .as_ref()
        .ok_or_else(|| "LAN share server is not running".to_string())?;

    let mut shares = server
        .shares
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let new_share = |id: String, name: String| Share {
        id,
        name,
        router,
        cancel: CancellationToken::new(),
        options,
    };
    let index = match replace_id {
        // Mode switch: the entry keeps its place, its id and its link name.
        Some(id) => {
            let Some(index) = shares.iter().position(|share| share.id == id) else {
                return Err(STALE_SHARE.into());
            };
            let name = shares[index].name.clone();
            let replaced = std::mem::replace(&mut shares[index], new_share(id, name));
            cancel_after_grace(replaced);
            index
        }
        None => {
            let name = new_share_name(&shares)?;
            shares.push(new_share(new_share_id(), name));
            shares.len() - 1
        }
    };
    let result = share_result(server, &shares[index]);
    drop(shares);
    Ok(result)
}

fn find_options(server: Option<&RunningServer>, id: &str) -> Option<SharedOptions> {
    let shares = server?
        .shares
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    shares
        .iter()
        .find(|share| share.id == id)
        .map(|share| Arc::clone(&share.options))
}

/// Changes the options of a running share. Its router and running transfers stay; a new stop
/// time counts from now and only when the stop time itself changed.
pub async fn set_lan_share_options(
    id: String,
    update: LanShareOptionsUpdate,
) -> Result<LanShareResult, String> {
    let server_lock = LAN_SERVER.lock().await;
    let server = server_lock.as_ref().ok_or(STALE_SHARE)?;
    if update.https_only && server.https_port.is_none() {
        return Err("HTTPS is not available".into());
    }
    if update
        .stop_after_secs
        .is_some_and(|secs| !STOP_TIMES_SECS.contains(&secs))
    {
        return Err("Unknown stop time".into());
    }
    let options = find_options(Some(server), &id).ok_or(STALE_SHARE)?;
    {
        let mut options = options.write().unwrap_or_else(PoisonError::into_inner);
        if options.allow_upload && !update.allow_upload {
            std::mem::take(&mut options.upload_stop).cancel();
        }
        options.allow_upload = update.allow_upload;
        options.https_only = update.https_only;
        if options.stop_after_secs != update.stop_after_secs {
            options.stop_after_secs = update.stop_after_secs;
            options.stop_at = update
                .stop_after_secs
                .map(|secs| SystemTime::now() + Duration::from_secs(secs));
        }
        match update.password.as_deref() {
            None => {}
            Some("") => options.password_hash = None,
            Some(password) => options.password_hash = Some(password_hash(password)),
        }
    }
    let shares = server.shares.read().unwrap_or_else(PoisonError::into_inner);
    let share = shares
        .iter()
        .find(|share| share.id == id)
        .ok_or(STALE_SHARE)?;
    Ok(share_result(server, share))
}

fn current_results(server: &RunningServer) -> Vec<LanShareResult> {
    let shares = server.shares.read().unwrap_or_else(PoisonError::into_inner);
    shares
        .iter()
        .map(|share| share_result(server, share))
        .collect()
}

/// New requests to a removed share already get 404; running transfers end after the grace time.
fn cancel_after_grace(share: Share) {
    tokio::spawn(async move {
        tokio::time::sleep(SHUTDOWN_GRACE).await;
        share.cancel.cancel();
    });
}

/// Stops one share. Its running transfers get the grace time; the last share closes the ports.
pub async fn stop_lan_share(id: &str) -> Result<(), String> {
    let mut server_lock = LAN_SERVER.lock().await;
    stop_share(&mut server_lock, id).await;
    Ok(())
}

async fn stop_share(server_lock: &mut Option<RunningServer>, id: &str) {
    let Some(server) = server_lock.as_ref() else {
        return;
    };

    if let Some(share) = remove_share(&server.shares, id) {
        cancel_after_grace(share);
    }

    let is_empty = server
        .shares
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty();
    if is_empty {
        if let Some(server) = server_lock.take() {
            shut_down(server).await;
        }
    }
}

pub async fn stop_all_lan_shares() -> Result<(), String> {
    let mut server_lock = LAN_SERVER.lock().await;
    if let Some(server) = server_lock.take() {
        shut_down(server).await;
    }
    Ok(())
}

/// Moves the running shares to a new mDNS name, or turns mDNS on or off, and returns their new
/// links.
pub async fn set_lan_share_mdns(
    host_name: String,
    mdns: bool,
) -> Result<Vec<LanShareResult>, String> {
    check_host_name(&host_name)?;
    let mut server_lock = LAN_SERVER.lock().await;
    let Some(server) = server_lock.as_mut() else {
        return Ok(Vec::new());
    };

    if server.host_name != host_name || server.mdns_daemon.is_some() != mdns {
        // The certificate first, so no link with the new name is published with the old one.
        // `link_host` also differs after a clash rename (`explorer-2`), which the certificate
        // followed.
        if server.link_host != host_name {
            if let Some(config) = &server.tls_config {
                reload_self_signed_tls(config, server.local_ip, &host_name).await?;
            }
        }
        if let Some(daemon) = server.mdns_daemon.take() {
            unregister_mdns(&daemon, &server.host_name);
        }
        server.mdns_daemon = mdns
            .then(|| start_mdns(&host_name, server.http_port, server.local_ip))
            .flatten();
        server.link_host = host_name.clone();
        server.host_name = host_name;
    }

    Ok(current_results(server))
}

async fn shut_down(server: RunningServer) {
    server.stop_checker.cancel();
    server.http_handle.graceful_shutdown(Some(SHUTDOWN_GRACE));
    if let Some(handle) = server.https_handle {
        handle.graceful_shutdown(Some(SHUTDOWN_GRACE));
    }
    if let Some(ref daemon) = server.mdns_daemon {
        unregister_mdns(daemon, &server.host_name);
    }
    let _ = server.http_task.await;
    if let Some(task) = server.https_task {
        let _ = task.await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    /// Port and path of a share link such as `http://192.168.1.5:55000/fotos/`.
    fn port_and_path(address: &str) -> (u16, String) {
        let host_and_path = address.strip_prefix("http://").unwrap();
        let (host, path) = host_and_path.split_at(host_and_path.find('/').unwrap());
        let port = host.rsplit(':').next().unwrap().parse().unwrap_or(80);
        (port, path.to_string())
    }

    /// Status line of a plain GET to the local server, or None when nothing listens.
    fn status_of(port: u16, path: &str) -> Option<String> {
        let mut stream =
            std::net::TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                .ok()?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        )
        .ok()?;
        let mut response = String::new();
        stream.read_to_string(&mut response).ok()?;
        response.lines().next().map(str::to_string)
    }

    #[test]
    fn test_mdns_never_announces_even_an_explicit_lan_address() {
        assert!(matches!(
            start_mdns("test", HTTP_DEFAULT_PORT, Ipv4Addr::new(192, 0, 2, 1)),
            Some(Registration::Simulated)
        ));
    }

    #[test]
    fn links_follow_an_mdns_rename_of_the_host_only() {
        assert_eq!(
            renamed_host("explorer.local.", "explorer-2.local.", "explorer").as_deref(),
            Some("explorer-2")
        );
        // The service instance name or another host is not the link host.
        assert_eq!(
            renamed_host(
                "explorer._http._tcp.local.",
                "explorer (2)._http._tcp.local.",
                "explorer"
            ),
            None
        );
        assert_eq!(
            renamed_host("office.local.", "office-2.local.", "explorer"),
            None
        );
        assert_eq!(
            renamed_host("explorer.local.", "explorer.local.", "explorer"),
            None
        );
    }

    #[test]
    fn host_names_are_checked() {
        for valid in ["explorer", "a", "pc-2", &"x".repeat(63)] {
            assert!(is_valid_host_name(valid), "{valid}");
        }
        for invalid in [
            "",
            "Explorer",
            "-pc",
            "pc-",
            "pc.local",
            "pc_2",
            "pc 2",
            &"x".repeat(64),
        ] {
            assert!(!is_valid_host_name(invalid), "{invalid}");
        }
    }

    // The only test that starts the real servers: they are one global state.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shares_run_side_by_side_and_the_last_stop_closes_the_port() {
        let dir = tempfile::tempdir().unwrap();
        let file_a = dir.path().join("a.txt");
        let file_b = dir.path().join("b.txt");
        std::fs::write(&file_a, "a").unwrap();
        std::fs::write(&file_b, "b").unwrap();
        let start = |file: &std::path::Path| {
            start_lan_share(
                file.to_string_lossy().to_string(),
                "stream".into(),
                None,
                "explorer".into(),
                true,
                None,
            )
        };

        let (first, second) = tokio::join!(start(&file_a), start(&file_b));
        let (first, second) = (first.unwrap(), second.unwrap());
        assert!(matches!(
            LAN_SERVER.lock().await.as_ref().unwrap().mdns_daemon,
            Some(Registration::Simulated)
        ));
        let (port, path_a) = port_and_path(&first.address);
        let (second_port, path_b) = port_and_path(&second.address);
        assert_eq!(port, second_port, "both shares use the same port");
        assert_ne!(path_a, path_b);

        let ok = Some("HTTP/1.1 200 OK".to_string());
        let not_found = Some("HTTP/1.1 404 Not Found".to_string());
        let status = |path: String| tokio::task::spawn_blocking(move || status_of(port, &path));
        assert_eq!(status(path_a.clone()).await.unwrap(), ok);
        assert_eq!(status(path_b.clone()).await.unwrap(), ok);
        assert_eq!(status("/".into()).await.unwrap(), not_found);

        // The same item again gets its own random name; a mode switch keeps the name.
        let again = start(&file_a).await.unwrap();
        assert_ne!(again.name, first.name);
        assert!(!again.address.contains("a.txt"));
        let protected = set_lan_share_options(
            again.id.clone(),
            LanShareOptionsUpdate {
                allow_upload: true,
                https_only: false,
                stop_after_secs: Some(3600),
                password: Some("geheim".into()),
            },
        )
        .await
        .unwrap();
        assert!(protected.has_password && protected.allow_upload);
        assert_eq!(protected.address, again.address);
        let options = |https_only: bool, stop_after_secs: Option<u64>| LanShareOptionsUpdate {
            allow_upload: true,
            https_only,
            stop_after_secs,
            password: None,
        };
        assert!(
            set_lan_share_options(again.id.clone(), options(false, Some(60)))
                .await
                .is_err(),
            "only the offered stop times"
        );
        if protected.https_available {
            let secure = set_lan_share_options(again.id.clone(), options(true, Some(3600)))
                .await
                .unwrap();
            assert!(secure.address.starts_with("https://"));
            assert!(secure.mdns_address.unwrap().starts_with("https://"));
            assert!(secure.ios_address.is_none());
            set_lan_share_options(again.id.clone(), options(false, Some(3600)))
                .await
                .unwrap();
        }
        let switched = start_lan_share(
            dir.path().to_string_lossy().to_string(),
            "ftp".into(),
            None,
            "explorer".into(),
            true,
            Some(again.id.clone()),
        )
        .await
        .unwrap();
        assert_eq!(switched.id, again.id);
        assert_eq!(
            switched.address, again.address,
            "a mode switch keeps the link"
        );
        assert!(switched.has_password, "a mode switch keeps the options");
        assert!(switched.allow_upload, "FTP keeps upload");
        let streamed = start_lan_share(
            file_a.to_string_lossy().to_string(),
            "stream".into(),
            None,
            "explorer".into(),
            true,
            Some(again.id.clone()),
        )
        .await
        .unwrap();
        assert!(!streamed.allow_upload, "leaving FTP turns upload off");
        let switched = start_lan_share(
            dir.path().to_string_lossy().to_string(),
            "ftp".into(),
            None,
            "explorer".into(),
            true,
            Some(again.id.clone()),
        )
        .await
        .unwrap();
        assert!(!switched.allow_upload);
        assert_eq!(
            status(port_and_path(&switched.address).1 + "api/list")
                .await
                .unwrap(),
            Some("HTTP/1.1 401 Unauthorized".to_string())
        );
        let stale = start_lan_share(
            file_a.to_string_lossy().to_string(),
            "stream".into(),
            None,
            "explorer".into(),
            true,
            Some("gone".into()),
        )
        .await;
        assert!(stale.is_err(), "a replace of a stopped share fails");

        let moved = set_lan_share_mdns("office-pc".into(), true).await.unwrap();
        assert_eq!(moved.len(), 3);
        assert!(moved.iter().all(|share| share
            .mdns_address
            .as_deref()
            .is_some_and(|address| address.contains("://office-pc.local"))));
        let quiet = set_lan_share_mdns("office-pc".into(), false).await.unwrap();
        assert!(quiet.iter().all(|share| share.mdns_address.is_none()));
        assert!(quiet.iter().all(|share| !share.address.contains(".local")));

        // The stop time stops only that share.
        stop_expired_shares(SystemTime::now() + Duration::from_secs(3500)).await;
        assert_eq!(
            current_results(LAN_SERVER.lock().await.as_ref().unwrap()).len(),
            3
        );
        stop_expired_shares(SystemTime::now() + Duration::from_secs(3601)).await;
        let left = current_results(LAN_SERVER.lock().await.as_ref().unwrap());
        assert!(left.iter().all(|share| share.id != switched.id));
        assert_eq!(left.len(), 2);

        stop_lan_share(&first.id).await.unwrap();
        assert_eq!(status(path_a).await.unwrap(), not_found);
        assert_eq!(status(path_b.clone()).await.unwrap(), ok);

        stop_lan_share(&second.id).await.unwrap();
        assert_eq!(status(path_b).await.unwrap(), None, "port still open");
        assert!(LAN_SERVER.lock().await.is_none());

        // A switch for a share that was stopped must not replace a newer share with its name.
        let folder = |parent: &str| {
            let path = dir.path().join(parent).join("Fotos");
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("who.txt"), parent).unwrap();
            path.to_string_lossy().to_string()
        };
        let start_ftp = |path: String, replace_id: Option<String>| {
            start_lan_share(
                path,
                "ftp".into(),
                None,
                "explorer".into(),
                true,
                replace_id,
            )
        };
        let old = start_ftp(folder("A"), None).await.unwrap();
        stop_all_lan_shares().await.unwrap();
        let new = start_ftp(folder("B"), None).await.unwrap();
        assert_ne!(new.id, old.id);
        assert!(start_ftp(folder("A"), Some(old.id)).await.is_err());
        let (port, path) = port_and_path(&new.address);
        let who = tokio::task::spawn_blocking(move || {
            let mut stream =
                std::net::TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
                    .unwrap();
            write!(
                stream,
                "GET {path}files/who.txt HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        })
        .await
        .unwrap();
        assert!(who.ends_with("\r\n\r\nB"), "{who}");
        stop_all_lan_shares().await.unwrap();
    }
}
