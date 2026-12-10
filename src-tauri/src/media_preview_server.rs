// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! WebKitGTK plays media only from http(s), blob and file URLs, so video and audio
//! previews on Linux go through this loopback server instead of the asset protocol.
//! Each previewed file gets its own random token; nothing else is served.

use std::collections::VecDeque;
use std::fs::File;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::sync::OnceCell;

use crate::lan_share::stream_open_file;

const MAX_REGISTERED_FILES: usize = 64;

#[derive(Clone)]
struct Registration {
    token: String,
    path: PathBuf,
    device: u64,
    inode: u64,
    // Held open so the inode cannot be reused by another file while registered.
    _open_file: Arc<File>,
}

struct MediaServer {
    port: u16,
    files: Mutex<VecDeque<Registration>>,
}

static SERVER: OnceCell<&'static MediaServer> = OnceCell::const_new();

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| format!("Failed to create token: {err}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn tokens_match(known: &str, given: &str) -> bool {
    known.len() == given.len()
        && known
            .bytes()
            .zip(given.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
}

/// Opens a regular file without following a symlink and without blocking on a FIFO.
fn open_regular_file(path: &Path) -> Option<(File, std::fs::Metadata)> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    metadata.is_file().then_some((file, metadata))
}

/// Opens the registered file only if the path still holds the same regular file.
fn open_registered(registration: &Registration) -> Option<File> {
    let (file, metadata) = open_regular_file(&registration.path)?;
    (metadata.dev() == registration.device && metadata.ino() == registration.inode).then_some(file)
}

fn register_file(
    files: &Mutex<VecDeque<Registration>>,
    path: PathBuf,
    file: File,
    metadata: &std::fs::Metadata,
) -> Result<String, String> {
    let mut files = files
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let known = files.iter().position(|registration| {
        registration.path == path
            && registration.device == metadata.dev()
            && registration.inode == metadata.ino()
    });
    let registration = match known.and_then(|index| files.remove(index)) {
        Some(registration) => registration,
        None => Registration {
            token: new_token()?,
            path,
            device: metadata.dev(),
            inode: metadata.ino(),
            _open_file: Arc::new(file),
        },
    };
    let token = registration.token.clone();
    files.push_back(registration);
    while files.len() > MAX_REGISTERED_FILES {
        files.pop_front();
    }
    Ok(token)
}

fn lookup_file(files: &Mutex<VecDeque<Registration>>, token: &str) -> Option<Registration> {
    let files = files
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    files
        .iter()
        .find(|registration| tokens_match(&registration.token, token))
        .cloned()
}

async fn serve_file(
    State(server): State<&'static MediaServer>,
    UrlPath((token, _name)): UrlPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let expected_host = format!("127.0.0.1:{}", server.port);
    if headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        != Some(&expected_host)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(registration) = lookup_file(&server.files, &token) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(file) = open_registered(&registration) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    stream_open_file(
        tokio::fs::File::from_std(file),
        &registration.path,
        &headers,
        false,
        false,
    )
    .await
}

async fn start_server() -> Result<&'static MediaServer, String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|err| format!("Failed to start media server: {err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("Failed to start media server: {err}"))?
        .port();
    let server: &'static MediaServer = Box::leak(Box::new(MediaServer {
        port,
        files: Mutex::new(VecDeque::new()),
    }));
    let router = Router::new()
        .route("/{token}/{name}", get(serve_file))
        .with_state(server);
    tauri::async_runtime::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            log::error!("Media preview server stopped: {err}");
        }
    });
    Ok(server)
}

fn file_url(port: u16, token: &str, path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "http://127.0.0.1:{port}/{token}/{}",
        urlencoding::encode(&name)
    )
}

/// Returns a loopback URL that streams the given file for a video or audio preview.
#[tauri::command]
pub async fn get_media_preview_url(path: String) -> Result<String, String> {
    let path = PathBuf::from(&path)
        .canonicalize()
        .map_err(|_| format!("File not found: {path}"))?;
    let (file, metadata) = open_regular_file(&path)
        .ok_or_else(|| "Only regular files can be previewed".to_string())?;
    let server = *SERVER.get_or_try_init(start_server).await?;
    let token = register_file(&server.files, path.clone(), file, &metadata)?;
    Ok(file_url(server.port, &token, &path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Mutex<VecDeque<Registration>> {
        Mutex::new(VecDeque::new())
    }

    fn register(files: &Mutex<VecDeque<Registration>>, path: &Path) -> String {
        let (file, metadata) = open_regular_file(path).unwrap();
        register_file(files, path.to_path_buf(), file, &metadata).unwrap()
    }

    #[test]
    fn each_file_gets_its_own_token() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let files = registry();
        let token_a = register(&files, &a);
        let token_b = register(&files, &b);
        assert_eq!(token_a.len(), 64);
        assert_ne!(token_a, token_b);
        assert_eq!(register(&files, &a), token_a);
        assert_eq!(lookup_file(&files, &token_b).unwrap().path, b);
        assert!(lookup_file(&files, &"0".repeat(64)).is_none());
    }

    #[test]
    fn keeps_only_the_newest_files() {
        let dir = tempfile::tempdir().unwrap();
        let files = registry();
        let tokens: Vec<String> = (0..=MAX_REGISTERED_FILES)
            .map(|index| {
                let path = dir.path().join(format!("{index}.mp3"));
                std::fs::write(&path, b"x").unwrap();
                register(&files, &path)
            })
            .collect();
        assert_eq!(files.lock().unwrap().len(), MAX_REGISTERED_FILES);
        assert!(lookup_file(&files, &tokens[0]).is_none());
        assert!(lookup_file(&files, &tokens[MAX_REGISTERED_FILES]).is_some());
    }

    #[test]
    fn compares_tokens_fully() {
        assert!(tokens_match("abcd", "abcd"));
        assert!(!tokens_match("abcd", "abce"));
        assert!(!tokens_match("abcd", "abc"));
    }

    #[test]
    fn refuses_files_replaced_after_registration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        let other = dir.path().join("other.mp4");
        std::fs::write(&path, b"clip").unwrap();
        std::fs::write(&other, b"other").unwrap();
        let files = registry();
        let token = register(&files, &path);
        let registration = lookup_file(&files, &token).unwrap();
        assert!(open_registered(&registration).is_some());

        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(open_registered(&registration).is_none());

        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, b"new file").unwrap();
        assert!(open_registered(&registration).is_none());

        std::fs::remove_file(&path).unwrap();
        let fifo = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(open_registered(&registration).is_none());
        assert!(open_regular_file(dir.path()).is_none());
    }

    #[test]
    fn url_encodes_the_file_name() {
        assert_eq!(
            file_url(4000, "secret", Path::new("/x/my clip#1.mp4")),
            "http://127.0.0.1:4000/secret/my%20clip%231.mp4"
        );
    }

    #[tokio::test]
    async fn streams_ranges_of_registered_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clip.mp4");
        std::fs::write(&file, b"0123456789").unwrap();

        let url = get_media_preview_url(file.to_string_lossy().into_owned())
            .await
            .unwrap();
        crate::install_tls_crypto_provider();
        let client = reqwest::Client::new();
        let response = client
            .get(&url)
            .header("Range", "bytes=2-5")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.headers()["content-type"], "video/mp4");
        assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
        assert_eq!(response.bytes().await.unwrap().as_ref(), b"2345");

        let past_end = client
            .get(&url)
            .header("Range", "bytes=20-")
            .send()
            .await
            .unwrap();
        assert_eq!(past_end.status(), 416);
        assert_eq!(past_end.headers()["content-range"], "bytes */10");

        let base = &url[..url.rfind("/clip.mp4").unwrap() - 64];
        let wrong_token = format!("{base}{}/clip.mp4", "0".repeat(64));
        assert_eq!(client.get(&wrong_token).send().await.unwrap().status(), 404);

        let wrong_host = client
            .get(&url)
            .header("Host", "evil.example")
            .send()
            .await
            .unwrap();
        assert_eq!(wrong_host.status(), 403);
    }
}
