// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use axum::Router;
use tokio_util::sync::CancellationToken;

use super::handlers::{build_ftp_router, build_stream_dir_router, build_stream_router};
use super::mdns::{register_mdns, unregister_mdns};
use super::network::{bind_available_port, format_http_url, format_https_url, get_local_ipv4};
use super::shares::{
    base_share_name, build_share_dispatch_router, new_share_id, remove_share, share_url_path,
    unique_share_name,
};
use super::streaming::canonicalize_hub_paths;
use super::tls::{generate_self_signed_tls, reload_self_signed_tls};
use super::types::{
    LanShareResult, RunningServer, Share, ShareState, HTTPS_DEFAULT_PORT, HTTP_DEFAULT_PORT,
    LAN_SERVER, LAN_SHARE_APP, LINKS_CHANGED_EVENT, SHUTDOWN_GRACE,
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

/// The router of one share and the base of its link name.
fn build_share_router(
    path: String,
    share_mode: &str,
    hub_paths: Option<Vec<String>>,
) -> Result<(Router, String), String> {
    let hub_paths = hub_paths.filter(|paths| paths.len() >= 2);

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
        }
    } else {
        let share_path = PathBuf::from(&path);
        if !share_path.exists() {
            return Err("Path does not exist".into());
        }
        ShareState {
            share_path,
            file_hub: None,
        }
    };

    let name = match &state.file_hub {
        Some(files) => base_share_name(&files[0], files.len()),
        None => base_share_name(&state.share_path, 1),
    };
    let is_directory = state.share_path.is_dir();
    let router = match share_mode {
        "stream" if state.file_hub.is_some() || is_directory => build_stream_dir_router(state),
        "stream" => build_stream_router(state),
        "ftp" => build_ftp_router(state),
        _ => return Err(format!("Unknown share mode: {share_mode}")),
    };
    Ok((router, name))
}

/// Starts the HTTP server, the HTTPS server when TLS works, and the mDNS name.
async fn start_server(host_name: &str) -> Result<RunningServer, String> {
    let local_ip = get_local_ipv4()?;
    let (http_listener, http_port) = bind_available_port(HTTP_DEFAULT_PORT, &[])?;
    let shares = Arc::new(RwLock::new(Vec::new()));
    let router = build_share_dispatch_router(Arc::clone(&shares));
    let https_router = router.clone();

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
        mdns_daemon: start_mdns(host_name, http_port, local_ip),
        host_name: host_name.to_string(),
        link_host: host_name.to_string(),
        local_ip,
        http_port,
        https_port,
        shares,
    })
}

fn start_mdns(
    host_name: &str,
    http_port: u16,
    local_ip: Ipv4Addr,
) -> Option<mdns_sd::ServiceDaemon> {
    match register_mdns(host_name, http_port, local_ip) {
        Ok(daemon) => {
            watch_mdns_renames(&daemon, host_name);
            Some(daemon)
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

    if let Some(app) = LAN_SHARE_APP.get() {
        use tauri::Emitter;
        let _ = app.emit(LINKS_CHANGED_EVENT, current_results(server));
    }
}

fn share_result(server: &RunningServer, id: &str, name: &str) -> LanShareResult {
    let path = share_url_path(name);
    let mdns_host = format!("{}.local", server.link_host);
    let secure_host = if server.mdns_daemon.is_some() {
        mdns_host.clone()
    } else {
        server.local_ip.to_string()
    };
    LanShareResult {
        id: id.to_string(),
        name: name.to_string(),
        address: format_http_url(&server.local_ip.to_string(), server.http_port) + &path,
        mdns_address: server
            .mdns_daemon
            .as_ref()
            .map(|_| format_http_url(&mdns_host, server.http_port) + &path),
        ios_address: server
            .https_port
            .map(|port| format_https_url(&secure_host, port) + &path),
    }
}

const STALE_SHARE: &str = "This share is no longer running";

/// Adds a share. The servers start with the first share and keep their ports for the next ones.
/// `replace_id` names a running share that the new one takes over (mode switch); its link name
/// stays. A replace of a share that is no longer running fails.
pub async fn start_lan_share(
    path: String,
    share_mode: String,
    hub_paths: Option<Vec<String>>,
    host_name: String,
    replace_id: Option<String>,
) -> Result<LanShareResult, String> {
    check_host_name(&host_name)?;
    let (router, base_name) = build_share_router(path, &share_mode, hub_paths)?;

    // Held until the share is stored, so a quick stop cannot close the server under it.
    let mut server_lock = LAN_SERVER.lock().await;
    if server_lock.is_none() {
        if replace_id.is_some() {
            return Err(STALE_SHARE.into());
        }
        *server_lock = Some(start_server(&host_name).await?);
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
    };
    let (id, name) = match replace_id {
        // Mode switch: the entry keeps its place, its id and its link name.
        Some(id) => {
            let Some(index) = shares.iter().position(|share| share.id == id) else {
                return Err(STALE_SHARE.into());
            };
            let name = shares[index].name.clone();
            let replaced =
                std::mem::replace(&mut shares[index], new_share(id.clone(), name.clone()));
            cancel_after_grace(replaced);
            (id, name)
        }
        None => {
            let id = new_share_id();
            let name = unique_share_name(&shares, &base_name);
            shares.push(new_share(id.clone(), name.clone()));
            (id, name)
        }
    };
    drop(shares);

    Ok(share_result(server, &id, &name))
}

fn current_results(server: &RunningServer) -> Vec<LanShareResult> {
    let shares = server.shares.read().unwrap_or_else(PoisonError::into_inner);
    shares
        .iter()
        .map(|share| share_result(server, &share.id, &share.name))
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
    let Some(server) = server_lock.as_ref() else {
        return Ok(());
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
    Ok(())
}

pub async fn stop_all_lan_shares() -> Result<(), String> {
    let mut server_lock = LAN_SERVER.lock().await;
    if let Some(server) = server_lock.take() {
        shut_down(server).await;
    }
    Ok(())
}

/// Moves the running shares to a new mDNS name and returns their new links.
pub async fn set_lan_share_host_name(host_name: String) -> Result<Vec<LanShareResult>, String> {
    check_host_name(&host_name)?;
    let mut server_lock = LAN_SERVER.lock().await;
    let Some(server) = server_lock.as_mut() else {
        return Ok(Vec::new());
    };

    if server.host_name != host_name {
        // The certificate first, so no link with the new name is published with the old one.
        if let Some(config) = &server.tls_config {
            reload_self_signed_tls(config, server.local_ip, &host_name).await?;
        }
        if let Some(daemon) = server.mdns_daemon.take() {
            unregister_mdns(&daemon, &server.host_name);
        }
        server.mdns_daemon = start_mdns(&host_name, server.http_port, server.local_ip);
        server.link_host = host_name.clone();
        server.host_name = host_name;
    }

    Ok(current_results(server))
}

async fn shut_down(server: RunningServer) {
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
        if get_local_ipv4().is_err() {
            return;
        }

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
                None,
            )
        };

        let (first, second) = tokio::join!(start(&file_a), start(&file_b));
        let (first, second) = (first.unwrap(), second.unwrap());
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

        // The same item again gets a numbered name; a mode switch keeps the name.
        let again = start(&file_a).await.unwrap();
        assert_eq!(again.name, "a.txt-2");
        let switched = start_lan_share(
            dir.path().to_string_lossy().to_string(),
            "ftp".into(),
            None,
            "explorer".into(),
            Some(again.id.clone()),
        )
        .await
        .unwrap();
        assert_eq!(switched.id, again.id);
        assert_eq!(
            switched.address, again.address,
            "a mode switch keeps the link"
        );
        assert_eq!(
            status(port_and_path(&switched.address).1 + "api/list")
                .await
                .unwrap(),
            ok
        );
        let stale = start_lan_share(
            file_a.to_string_lossy().to_string(),
            "stream".into(),
            None,
            "explorer".into(),
            Some("gone".into()),
        )
        .await;
        assert!(stale.is_err(), "a replace of a stopped share fails");

        let moved = set_lan_share_host_name("office-pc".into()).await.unwrap();
        assert_eq!(moved.len(), 3);
        stop_lan_share(&switched.id).await.unwrap();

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
            start_lan_share(path, "ftp".into(), None, "explorer".into(), replace_id)
        };
        let old = start_ftp(folder("A"), None).await.unwrap();
        stop_all_lan_shares().await.unwrap();
        let new = start_ftp(folder("B"), None).await.unwrap();
        assert_eq!(new.name, old.name, "the freed name is used again");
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
