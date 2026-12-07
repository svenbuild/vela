// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

//! WebKitGTK plays media only from http(s), blob and file URLs, so video and audio
//! previews on Linux go through this loopback server instead of the asset protocol.
//! It serves only files the app registered for preview, behind a random session token.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use axum::extract::{Path as UrlPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::sync::OnceCell;

use crate::lan_share::stream_file_response;

struct MediaServer {
    port: u16,
    token: String,
    files: Mutex<Vec<PathBuf>>,
}

static SERVER: OnceCell<&'static MediaServer> = OnceCell::const_new();

fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| format!("Failed to create token: {err}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn register_file(files: &Mutex<Vec<PathBuf>>, path: PathBuf) -> usize {
    let mut files = files.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(index) = files.iter().position(|known| *known == path) {
        return index;
    }
    files.push(path);
    files.len() - 1
}

fn lookup_file(server: &MediaServer, token: &str, id: usize) -> Option<PathBuf> {
    if token != server.token {
        return None;
    }
    let files = server.files.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    files.get(id).cloned()
}

async fn serve_file(
    State(server): State<&'static MediaServer>,
    UrlPath((token, id, _name)): UrlPath<(String, usize, String)>,
    headers: HeaderMap,
) -> Response {
    match lookup_file(server, &token, id) {
        Some(path) => stream_file_response(&path, &headers).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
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
        token: new_token()?,
        files: Mutex::new(Vec::new()),
    }));
    let router = Router::new()
        .route("/{token}/{id}/{name}", get(serve_file))
        .with_state(server);
    tauri::async_runtime::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            log::error!("Media preview server stopped: {err}");
        }
    });
    Ok(server)
}

fn file_url(server: &MediaServer, id: usize, path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "http://127.0.0.1:{}/{}/{id}/{}",
        server.port,
        server.token,
        urlencoding::encode(&name)
    )
}

/// Returns a loopback URL that streams the given file for a video or audio preview.
#[tauri::command]
pub async fn get_media_preview_url(path: String) -> Result<String, String> {
    let path = PathBuf::from(&path)
        .canonicalize()
        .map_err(|_| format!("File not found: {path}"))?;
    if !path.is_file() {
        return Err("Only files can be previewed".into());
    }
    let server = *SERVER.get_or_try_init(start_server).await?;
    let id = register_file(&server.files, path.clone());
    Ok(file_url(server, id, &path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server() -> MediaServer {
        MediaServer {
            port: 4000,
            token: "secret".into(),
            files: Mutex::new(Vec::new()),
        }
    }

    #[test]
    fn registers_each_file_once() {
        let server = test_server();
        assert_eq!(register_file(&server.files, PathBuf::from("/a.mp4")), 0);
        assert_eq!(register_file(&server.files, PathBuf::from("/b.mp4")), 1);
        assert_eq!(register_file(&server.files, PathBuf::from("/a.mp4")), 0);
    }

    #[test]
    fn serves_only_registered_files_with_the_right_token() {
        let server = test_server();
        register_file(&server.files, PathBuf::from("/a.mp4"));
        assert_eq!(lookup_file(&server, "secret", 0), Some(PathBuf::from("/a.mp4")));
        assert_eq!(lookup_file(&server, "wrong", 0), None);
        assert_eq!(lookup_file(&server, "secret", 1), None);
    }

    #[test]
    fn tokens_are_long_and_random() {
        let first = new_token().unwrap();
        assert_eq!(first.len(), 64);
        assert_ne!(first, new_token().unwrap());
    }

    #[test]
    fn url_encodes_the_file_name() {
        let server = test_server();
        assert_eq!(
            file_url(&server, 2, Path::new("/x/my clip#1.mp4")),
            "http://127.0.0.1:4000/secret/2/my%20clip%231.mp4"
        );
    }

    #[tokio::test]
    async fn streams_ranges_of_registered_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clip.mp4");
        std::fs::write(&file, b"0123456789").unwrap();

        let url = get_media_preview_url(file.to_string_lossy().into_owned()).await.unwrap();
        let client = reqwest::Client::new();
        let response = client.get(&url).header("Range", "bytes=2-5").send().await.unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.headers()["content-type"], "video/mp4");
        assert_eq!(response.headers()["content-range"], "bytes 2-5/10");
        assert_eq!(response.bytes().await.unwrap().as_ref(), b"2345");

        let base = url.rsplit_once('/').unwrap().0.rsplit_once('/').unwrap().0;
        let unknown = client.get(format!("{base}/99/clip.mp4")).send().await.unwrap();
        assert_eq!(unknown.status(), 404);
        let wrong_token = url.replace(&base[base.len() - 64..], &"0".repeat(64));
        assert_eq!(client.get(&wrong_token).send().await.unwrap().status(), 404);
    }
}
