// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tauri::{Manager, Url};
use tokio::{sync::watch, time::Instant};
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "linux")]
pub(super) mod gvfs;
#[cfg(target_os = "linux")]
pub(super) mod linux;
#[cfg(windows)]
pub(super) mod windows;

#[cfg(target_os = "linux")]
use linux::connect as connect_platform;
#[cfg(windows)]
use windows::connect as connect_platform;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum NetworkProtocol {
    Smb,
    Sftp,
    Nfs,
}

impl NetworkProtocol {
    const fn scheme(self) -> &'static str {
        match self {
            Self::Smb => "smb",
            Self::Sftp => "sftp",
            Self::Nfs => "nfs",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NetworkLocation {
    protocol: NetworkProtocol,
    host: String,
    port: Option<u16>,
    username: Option<String>,
    remote_path: String,
    #[serde(default)]
    map_drive: bool,
}

#[derive(Serialize)]
pub struct NetworkConnection {
    path: String,
    location: NetworkLocation,
}

fn decode_url_field(value: &str) -> Result<String, String> {
    urlencoding::decode(value)
        .map(|decoded| decoded.into_owned())
        .map_err(|_| "networkLocations.errors.invalidAddress".to_string())
}

impl NetworkLocation {
    fn normalize(mut self) -> Result<Self, String> {
        let input = self.host.trim();
        let url = parse_address(self.protocol, input)?;
        let host = url
            .host_str()
            .ok_or("networkLocations.errors.invalidAddress")?;
        let host = host.trim_matches(['[', ']']);
        if host.parse::<std::net::Ipv6Addr>().is_err()
            && (host.trim_end_matches('.').is_empty()
                || host.starts_with(['-', '.'])
                || !host
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')))
        {
            return Err("networkLocations.errors.invalidAddress".to_string());
        }

        if url.password().is_some() {
            return Err("networkLocations.errors.passwordInAddress".to_string());
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err("networkLocations.errors.invalidAddress".to_string());
        }

        let mut username = self
            .username
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        if username.is_none() && !url.username().is_empty() {
            let user = decode_url_field(url.username())?;
            username = Some(if self.protocol == NetworkProtocol::Smb {
                user.replace(';', "\\")
            } else {
                user
            });
        }
        if username.as_ref().is_some_and(|user| {
            user.trim().is_empty()
                || user.starts_with('-')
                || user
                    .chars()
                    .any(|character| character.is_control() || matches!(character, ':' | '/' | '@'))
                || (self.protocol != NetworkProtocol::Smb && user.contains('\\'))
        }) {
            return Err("networkLocations.errors.invalidUsername".to_string());
        }

        let port = self.port.or(url.port());
        if port == Some(0) {
            return Err("mountDialog.invalidPort".to_string());
        }
        if self.protocol == NetworkProtocol::Nfs && port.is_some() {
            return Err("networkLocations.errors.nfsPort".to_string());
        }

        let path = if self.remote_path.is_empty() {
            decode_url_path(url.path())?
        } else {
            self.remote_path
        };
        let path = if self.protocol == NetworkProtocol::Smb {
            path.replace('\\', "/")
        } else {
            path
        };
        let path = path.trim_matches('/');
        validate_path(path)?;
        if self.protocol == NetworkProtocol::Smb && path.is_empty() {
            return Err("networkLocations.errors.missingShare".to_string());
        }

        self.host = host.to_ascii_lowercase();
        self.port = port;
        self.username = if self.protocol == NetworkProtocol::Nfs {
            None
        } else {
            username
        };
        self.remote_path = if self.protocol == NetworkProtocol::Smb {
            path.to_string()
        } else {
            format!("/{path}")
        };
        Ok(self)
    }

    #[cfg(target_os = "linux")]
    fn uri(&self) -> String {
        let host = bracket_ipv6(&self.host);
        let port = self.port.map(|port| format!(":{port}")).unwrap_or_default();
        let user = match self.username.as_deref() {
            Some(user) if self.protocol == NetworkProtocol::Smb => {
                if let Some((domain, user)) = user.split_once('\\') {
                    format!(
                        "{};{}@",
                        urlencoding::encode(domain),
                        urlencoding::encode(user)
                    )
                } else {
                    format!("{}@", urlencoding::encode(user))
                }
            }
            Some(user) => format!("{}@", urlencoding::encode(user)),
            None => String::new(),
        };
        let path = encode_path(self.remote_path.trim_start_matches('/'));
        format!("{}://{user}{host}{port}/{path}", self.protocol.scheme())
    }
}

pub(super) fn bracket_ipv6(host: &str) -> String {
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

pub(super) fn encode_path(path: &str) -> String {
    path.split('/')
        .map(|segment| urlencoding::encode(segment).into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn validate_path(path: &str) -> Result<(), String> {
    if path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|part| matches!(part, "." | ".."))
    {
        return Err("networkLocations.errors.invalidPath".to_string());
    }
    Ok(())
}

fn decode_url_path(path: &str) -> Result<String, String> {
    path.split('/')
        .map(|segment| {
            let decoded = decode_url_field(segment)?;
            if decoded.contains(['/', '\\']) {
                return Err("networkLocations.errors.invalidPath".into());
            }
            validate_path(&decoded)?;
            Ok(decoded)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|segments| segments.join("/"))
}

fn parse_address(protocol: NetworkProtocol, input: &str) -> Result<Url, String> {
    let invalid_address = || "networkLocations.errors.invalidAddress".to_string();

    if input.chars().any(char::is_control) {
        return Err(invalid_address());
    }

    if let Some((scheme, rest)) = input.split_once("://") {
        if !scheme.eq_ignore_ascii_case(protocol.scheme()) {
            return Err("networkLocations.errors.wrongProtocol".to_string());
        }
        if rest.is_empty() || rest.starts_with('/') {
            return Err(invalid_address());
        }
        if let Some((_, path)) = rest.split_once('/') {
            decode_url_path(path)?;
        }
        return Url::parse(input).map_err(|_| invalid_address());
    }

    let plain = input.trim_start_matches(['\\', '/']).replace('\\', "/");
    let (authority, path) = plain.split_once('/').unwrap_or((&plain, ""));
    let authority = bracket_ipv6(authority);
    validate_path(path)?;

    if authority.starts_with('-') || authority.contains(['?', '#', '%']) {
        return Err(invalid_address());
    }

    Url::parse(&format!(
        "{}://{authority}/{}",
        protocol.scheme(),
        encode_path(path)
    ))
    .map_err(|_| invalid_address())
}

pub(super) const CONNECTION_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const CONNECTION_TIMED_OUT: &str = "networkLocations.errors.timedOut";
pub(super) const CONNECTION_CANCELLED: &str = "networkLocations.errors.cancelled";
pub(crate) const MOUNT_CHANGED: &str = "networkLocations.errors.mountChanged";

static NETWORK_WORK: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);

pub(super) struct NetworkWork(String);

impl NetworkWork {
    fn start(key: String) -> Result<Self, String> {
        if !NETWORK_WORK.lock().unwrap().insert(key.clone()) {
            return Err("networkLocations.errors.busyMount".into());
        }
        Ok(Self(key))
    }
}

impl Drop for NetworkWork {
    fn drop(&mut self) {
        NETWORK_WORK.lock().unwrap().remove(&self.0);
    }
}

pub(super) struct PendingMount {
    path: String,
    finish: Option<Box<dyn FnOnce(bool) + Send>>,
}

impl PendingMount {
    fn existing(path: String) -> Self {
        Self { path, finish: None }
    }

    fn new(path: String, finish: impl FnOnce(bool) + Send + 'static) -> Self {
        Self {
            path,
            finish: Some(Box::new(finish)),
        }
    }

    fn commit(mut self) {
        if let Some(finish) = self.finish.take() {
            finish(true);
        }
    }
}

impl Drop for PendingMount {
    fn drop(&mut self) {
        if let Some(finish) = self.finish.take() {
            finish(false);
        }
    }
}

#[derive(Default)]
struct ConnectionRequest {
    token: CancellationToken,
    started: bool,
    mount: Option<PendingMount>,
}

#[derive(Default)]
pub struct ConnectionRequests(Mutex<HashMap<(String, String), ConnectionRequest>>);

impl ConnectionRequests {
    pub fn register(&self, window: &tauri::Window, request_id: String) -> Result<(), String> {
        let mut active = self.0.lock().unwrap();
        let key = (window.label().into(), request_id);
        match active.entry(key) {
            std::collections::hash_map::Entry::Occupied(_) => {
                Err("networkLocations.errors.busyMount".into())
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(ConnectionRequest::default());
                Ok(())
            }
        }
    }

    pub fn cancel(&self, window: &tauri::Window, request_id: String) {
        self.remove(&(window.label().into(), request_id));
    }

    pub fn cancel_window(&self, label: &str) {
        self.0.lock().unwrap().retain(|(window, _), request| {
            if window == label {
                request.token.cancel();
                false
            } else {
                true
            }
        });
    }

    fn remove(&self, key: &(String, String)) {
        if let Some(request) = self.0.lock().unwrap().remove(key) {
            request.token.cancel();
        }
    }

    pub fn finish(&self, window: &tauri::Window, request_id: String) -> Result<(), String> {
        let mount = self
            .0
            .lock()
            .unwrap()
            .remove(&(window.label().into(), request_id))
            .and_then(|request| request.mount)
            .ok_or(CONNECTION_CANCELLED)?;
        mount.commit();
        Ok(())
    }
}

async fn noninteractive_timeout(mut paused: watch::Receiver<bool>) {
    let mut remaining = CONNECTION_TIMEOUT;
    loop {
        if *paused.borrow_and_update() {
            if paused.changed().await.is_err() {
                return;
            }
            continue;
        }

        let start = Instant::now();
        tokio::select! {
            biased;
            change = paused.changed() => {
                if change.is_err() {
                    return;
                }
                remaining = remaining.saturating_sub(start.elapsed());
            }
            _ = tokio::time::sleep(remaining) => return,
        }
    }
}

pub async fn with_connection_deadline(
    window: &tauri::Window,
    request_id: String,
    connect: impl AsyncFnOnce(CancellationToken, watch::Sender<bool>) -> Result<PendingMount, String>,
) -> Result<String, String> {
    let requests = window.state::<ConnectionRequests>();
    let key = (window.label().to_string(), request_id);
    let token = {
        let mut active = requests.0.lock().unwrap();
        let request = active.get_mut(&key).ok_or(CONNECTION_CANCELLED)?;
        if request.started {
            return Err("networkLocations.errors.busyMount".into());
        }
        request.started = true;
        request.token.clone()
    };
    let (pause, paused) = watch::channel(false);

    let result = tokio::select! {
        biased;
        _ = token.cancelled() => Err(CONNECTION_CANCELLED.into()),
        result = connect(token.clone(), pause.clone()) => result,
        _ = noninteractive_timeout(paused) => Err(CONNECTION_TIMED_OUT.into()),
    };
    match result {
        Ok(mount) => {
            let path = mount.path.clone();
            let mut active = requests.0.lock().unwrap();
            let request = active
                .get_mut(&key)
                .filter(|request| !request.token.is_cancelled())
                .ok_or(CONNECTION_CANCELLED)?;
            request.mount = Some(mount);
            Ok(path)
        }
        Err(error) => {
            requests.remove(&key);
            Err(error)
        }
    }
}

pub async fn connect(
    window: tauri::Window,
    request_id: String,
    location: NetworkLocation,
) -> Result<NetworkConnection, String> {
    let location = match location.normalize() {
        Ok(location) => location,
        Err(error) => {
            window
                .state::<ConnectionRequests>()
                .cancel(&window, request_id);
            return Err(error);
        }
    };
    let path = with_connection_deadline(&window, request_id, async |token, pause| {
        connect_platform(window.clone(), &location, token, pause).await
    })
    .await?;

    Ok(NetworkConnection { path, location })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn credential_prompt_pauses_only_the_remaining_connection_budget() {
        let (pause, paused) = watch::channel(false);
        let deadline = tokio::spawn(noninteractive_timeout(paused));
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(20)).await;
        pause.send_replace(true);
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(60)).await;
        assert!(!deadline.is_finished());

        pause.send_replace(false);
        tokio::task::yield_now().await;
        tokio::time::advance(Duration::from_secs(9)).await;
        assert!(!deadline.is_finished());
        deadline.await.unwrap();
    }

    fn location(protocol: NetworkProtocol, host: &str, path: &str) -> NetworkLocation {
        NetworkLocation {
            protocol,
            host: host.to_string(),
            port: None,
            username: None,
            remote_path: path.to_string(),
            map_drive: false,
        }
    }

    #[test]
    fn parses_unc_and_sftp_urls() {
        let smb = location(NetworkProtocol::Smb, r"\\NAS\Shared Media\Photos", "")
            .normalize()
            .unwrap();
        assert_eq!(smb.host, "nas");
        assert_eq!(smb.remote_path, "Shared Media/Photos");

        let sftp = location(
            NetworkProtocol::Sftp,
            "sftp://ann%20lee@[2001:db8::1]:2222/home/ann%20lee",
            "",
        )
        .normalize()
        .unwrap();
        assert_eq!(sftp.host, "2001:db8::1");
        assert_eq!(sftp.port, Some(2222));
        assert_eq!(sftp.username.as_deref(), Some("ann lee"));
        assert_eq!(sftp.remote_path, "/home/ann lee");
    }

    #[test]
    fn rejects_passwords_missing_shares_and_invalid_hosts_or_ports() {
        for (host, path) in [
            ("smb://alice:example@nas/Photos", ""),
            ("smb://alice%3Aexample@nas/Photos", ""),
            ("nas", ""),
            ("nas", "/share/../private"),
            ("smb://nas/share/%2E%2E/private", ""),
            ("smb://nas/share/one%2Ftwo", ""),
            ("smb://nas/share/one%5Ctwo", ""),
            ("sftp://nas/share", ""),
            ("smb://nas/Photos?query", ""),
            ("smb:///Photos", ""),
            ("smb://nas:0/Photos", ""),
            ("smb://nas:65536/Photos", ""),
            ("-option", "share"),
            ("smb://./pipe", ""),
        ] {
            assert!(
                location(NetworkProtocol::Smb, host, path)
                    .normalize()
                    .is_err(),
                "{host}"
            );
        }
    }

    #[test]
    fn normalizing_saved_locations_preserves_path_bytes() {
        for (protocol, address, path) in [
            (NetworkProtocol::Smb, "smb://nas/Photos%20", "Photos "),
            (NetworkProtocol::Sftp, "sftp://nas/%252F/a%20", "/%2F/a "),
            (
                NetworkProtocol::Nfs,
                "nfs://nas/Team%20Files//a%20",
                "/Team Files//a ",
            ),
        ] {
            let connected = location(protocol, address, "").normalize().unwrap();
            assert_eq!(connected.remote_path.as_bytes(), path.as_bytes());
            let saved = serde_json::to_string(&connected).unwrap();
            let reconnected = serde_json::from_str::<NetworkLocation>(&saved)
                .unwrap()
                .normalize()
                .unwrap();
            assert_eq!(reconnected.remote_path.as_bytes(), path.as_bytes());
            #[cfg(target_os = "linux")]
            assert_eq!(reconnected.uri(), address);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn escapes_credentials_and_paths_for_gvfs() {
        for (protocol, input, path, expected) in [
            (
                NetworkProtocol::Smb,
                "smb://WORK;ann@nas/",
                "Shared 100%/a#b",
                "smb://WORK;ann@nas/Shared%20100%25/a%23b",
            ),
            (
                NetworkProtocol::Sftp,
                "sftp://ann%20lee@[2001:db8::1]:2222",
                "folder/sub folder",
                "sftp://ann%20lee@[2001:db8::1]:2222/folder/sub%20folder",
            ),
        ] {
            assert_eq!(
                location(protocol, input, path).normalize().unwrap().uri(),
                expected
            );
        }
    }
}
