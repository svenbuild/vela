// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::path::{Path, PathBuf};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use futures_util::{Stream, StreamExt};
use tokio::io::AsyncWriteExt;

use crate::utils::{path_entry_exists, unique_path_with_index};

use super::streaming::{
    resolve_sub_path, safe_upload_name, share_root_label, stream_file_response,
};
use super::types::{
    DirEntryInfo, ListQuery, ShareState, UploadQuery, FTP_HTML, FTP_MAX_UPLOAD_BYTES, STREAM_HTML,
};

pub(super) fn build_stream_router(state: ShareState) -> Router {
    Router::new()
        .route("/", get(stream_handler))
        .with_state(state)
}

async fn stream_handler(State(state): State<ShareState>, headers: HeaderMap) -> Response {
    let path = &state.share_path;

    if !path.exists() || !path.is_file() {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    }

    stream_file_response(path, &headers).await
}

pub(super) fn build_stream_dir_router(state: ShareState) -> Router {
    Router::new()
        .route("/", get(stream_dir_page_handler))
        .route("/api/list", get(ftp_list_handler))
        .route("/files/{*path}", get(ftp_file_handler))
        .with_state(state)
}

async fn stream_dir_page_handler() -> Html<&'static str> {
    Html(STREAM_HTML)
}

pub(super) fn build_ftp_router(state: ShareState) -> Router {
    Router::new()
        .route("/", get(ftp_page_handler))
        .route("/api/list", get(ftp_list_handler))
        .route("/api/upload", post(ftp_upload_handler))
        .route("/files/{*path}", get(ftp_file_handler))
        .layer(DefaultBodyLimit::max(FTP_MAX_UPLOAD_BYTES))
        .with_state(state)
}

async fn ftp_page_handler() -> Html<&'static str> {
    Html(FTP_HTML)
}

fn hub_list_handler(state: &ShareState, query: &ListQuery) -> Response {
    if query
        .path
        .as_deref()
        .map(|segment| !segment.is_empty())
        .unwrap_or(false)
    {
        return (StatusCode::BAD_REQUEST, "Invalid path").into_response();
    }

    let hub = state.file_hub.as_ref().unwrap();
    let mut entries: Vec<DirEntryInfo> = Vec::new();
    for (idx, path) in hub.iter().enumerate() {
        let metadata = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        entries.push(DirEntryInfo {
            name,
            is_dir: false,
            size: metadata.len(),
            file_id: Some(idx.to_string()),
        });
    }

    entries.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));

    let share_name = share_root_label(&state.share_path);

    let response_body = serde_json::json!({
        "currentPath": "",
        "canGoUp": false,
        "shareName": share_name,
        "hubMode": true,
        "entries": entries,
    });

    (StatusCode::OK, axum::Json(response_body)).into_response()
}

async fn ftp_list_handler(
    State(state): State<ShareState>,
    Query(query): Query<ListQuery>,
) -> Response {
    if state.file_hub.is_some() {
        return hub_list_handler(&state, &query);
    }

    let target = match resolve_sub_path(&state.share_path, query.path.as_deref()) {
        Ok(path) => path,
        Err(status) => return (status, "Invalid path").into_response(),
    };

    if !target.is_dir() {
        return (StatusCode::BAD_REQUEST, "Not a directory").into_response();
    }

    let read_dir = match std::fs::read_dir(&target) {
        Ok(rd) => rd,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to read directory",
            )
                .into_response()
        }
    };

    let canonical_base = state.share_path.canonicalize().unwrap_or_default();
    let canonical_target = target.canonicalize().unwrap_or_default();
    let relative_path = canonical_target
        .strip_prefix(&canonical_base)
        .unwrap_or(Path::new(""))
        .to_string_lossy();
    let relative_path = crate::utils::normalize_path(&relative_path);

    let mut entries: Vec<DirEntryInfo> = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if is_upload_temp_name(&name) {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        entries.push(DirEntryInfo {
            name,
            is_dir: metadata.is_dir(),
            size: metadata.len(),
            file_id: None,
        });
    }

    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });

    let share_name = share_root_label(&state.share_path);

    let response_body = serde_json::json!({
        "currentPath": relative_path,
        "canGoUp": !relative_path.is_empty(),
        "shareName": share_name,
        "entries": entries,
    });

    (StatusCode::OK, axum::Json(response_body)).into_response()
}

async fn hub_file_handler(
    hub: &[PathBuf],
    file_path: &str,
    request_headers: &HeaderMap,
) -> Response {
    let target = match file_path.parse::<usize>() {
        Ok(idx) => hub.get(idx),
        Err(_) => None,
    };

    let Some(target) = target else {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    };

    if !target.is_file() {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    }

    stream_file_response(target, request_headers).await
}

async fn ftp_file_handler(
    State(state): State<ShareState>,
    headers: HeaderMap,
    axum::extract::Path(file_path): axum::extract::Path<String>,
) -> Response {
    if let Some(hub) = &state.file_hub {
        return hub_file_handler(hub, &file_path, &headers).await;
    }

    let target = match resolve_sub_path(&state.share_path, Some(&file_path)) {
        Ok(path) => path,
        Err(status) => return (status, "Invalid path").into_response(),
    };

    let is_upload_temp = target
        .file_name()
        .is_some_and(|name| is_upload_temp_name(&name.to_string_lossy()));
    if !target.is_file() || is_upload_temp {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    }

    stream_file_response(&target, &headers).await
}

async fn ftp_upload_handler(
    State(state): State<ShareState>,
    Query(query): Query<UploadQuery>,
    mut multipart: Multipart,
) -> Response {
    if state.file_hub.is_some() {
        return (StatusCode::FORBIDDEN, "Upload not allowed").into_response();
    }

    let target_dir = match resolve_sub_path(&state.share_path, query.path.as_deref()) {
        Ok(path) => path,
        Err(status) => return (status, "Invalid upload path").into_response(),
    };

    if !target_dir.is_dir() {
        return (StatusCode::BAD_REQUEST, "Target is not a directory").into_response();
    }

    let mut uploaded_count: u32 = 0;

    while let Ok(Some(field)) = multipart.next_field().await {
        let raw_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let Some(safe_name) = safe_upload_name(&raw_name) else {
            continue;
        };
        let target = target_dir.join(safe_name);
        if target.parent() != Some(target_dir.as_path()) {
            continue;
        }

        if save_upload_stream(&target, field).await.is_ok() {
            uploaded_count += 1;
        }
    }

    let response_body = serde_json::json!({
        "uploaded": uploaded_count,
    });

    (StatusCode::OK, axum::Json(response_body)).into_response()
}

fn get_unique_path(path: &Path) -> PathBuf {
    unique_path_with_index(path, 1, "file", None, None)
}

/// Gives the finished upload the first free name; never replaces an existing file.
/// Hidden temporary name of a running upload: never listed or served.
fn is_upload_temp_name(name: &str) -> bool {
    name.starts_with(UPLOAD_TEMP_PREFIX) && name.ends_with(UPLOAD_TEMP_SUFFIX)
}

const UPLOAD_TEMP_PREFIX: &str = ".upload-";
const UPLOAD_TEMP_SUFFIX: &str = ".part";

type PersistNoClobber = fn(tempfile::TempPath, &Path) -> Result<(), tempfile::PathPersistError>;

/// Gives the finished upload the first free name; never replaces an existing file.
fn persist_unique(temp_path: tempfile::TempPath, target: &Path) -> std::io::Result<PathBuf> {
    persist_unique_with(temp_path, target, |temp_path, path| {
        temp_path.persist_noclobber(path)
    })
}

fn persist_unique_with(
    mut temp_path: tempfile::TempPath,
    target: &Path,
    persist_noclobber: PersistNoClobber,
) -> std::io::Result<PathBuf> {
    for _ in 0..16 {
        let candidate = get_unique_path(target);
        match persist_noclobber(temp_path, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                temp_path = error.path;
            }
            // File systems without no-replace rename and hard links (FAT, some FUSE mounts):
            // a plain rename after checking that the name is free. A file made in the short
            // time between the check and the rename would be replaced.
            Err(error) => {
                temp_path = error.path;
                if !path_entry_exists(&candidate) {
                    return temp_path
                        .persist(&candidate)
                        .map(|()| candidate)
                        .map_err(|error| error.error);
                }
            }
        }
    }
    Err(std::io::Error::other("No free upload file name"))
}

/// Writes under a hidden temporary name in the same folder and renames it when complete.
/// The temporary file is removed when the upload fails or is dropped (share stopped), so no
/// cut-off file is left under the real name.
async fn save_upload_stream<ChunkStream, ChunkError>(
    target: &Path,
    chunks: ChunkStream,
) -> std::io::Result<PathBuf>
where
    ChunkStream: Stream<Item = Result<Bytes, ChunkError>>,
    ChunkError: std::fmt::Display,
{
    let folder = target
        .parent()
        .ok_or_else(|| std::io::Error::other("No upload folder"))?;
    let mut builder = tempfile::Builder::new();
    builder
        .prefix(UPLOAD_TEMP_PREFIX)
        .suffix(UPLOAD_TEMP_SUFFIX);
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let (file, temp_path) = builder.tempfile_in(folder)?.into_parts();
    let mut file = tokio::fs::File::from_std(file);

    let mut chunks = std::pin::pin!(chunks);
    while let Some(chunk) = chunks.next().await {
        let bytes = chunk.map_err(|error| std::io::Error::other(error.to_string()))?;
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    drop(file);

    persist_unique(temp_path, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    fn chunk(text: &str) -> Result<Bytes, String> {
        Ok(Bytes::from(text.to_string()))
    }

    #[tokio::test]
    async fn upload_is_written_chunk_by_chunk() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");

        let saved = save_upload_stream(&target, stream::iter(vec![chunk("ab"), chunk("cd")]))
            .await
            .unwrap();

        assert_eq!(saved, target);
        assert_eq!(std::fs::read(&target).unwrap(), b"abcd");
        assert_eq!(folder_names(temp.path()), ["photo.jpg"]);
    }

    #[tokio::test]
    async fn upload_never_overwrites_an_existing_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");
        std::fs::write(&target, b"existing").unwrap();

        let saved = save_upload_stream(&target, stream::iter(vec![chunk("new")]))
            .await
            .unwrap();

        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        assert_eq!(saved, temp.path().join("photo (1).jpg"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"new");
    }

    fn folder_names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn a_dropped_upload_leaves_no_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");
        let chunks = stream::iter(vec![chunk("ab")]).chain(stream::pending());

        let upload = save_upload_stream(&target, chunks);
        // The share stopped: the upload future is dropped in the middle.
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), upload)
                .await
                .is_err()
        );
        assert!(
            folder_names(temp.path()).is_empty(),
            "{:?}",
            folder_names(temp.path())
        );
    }

    fn unsupported(
        temp_path: tempfile::TempPath,
        _: &Path,
    ) -> Result<(), tempfile::PathPersistError> {
        Err(tempfile::PathPersistError {
            error: std::io::Error::from(std::io::ErrorKind::Unsupported),
            path: temp_path,
        })
    }

    #[test]
    fn without_no_replace_rename_the_upload_still_lands_and_replaces_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");
        std::fs::write(&target, b"existing").unwrap();
        let part = |text: &str| {
            let path = tempfile::Builder::new()
                .prefix(UPLOAD_TEMP_PREFIX)
                .suffix(UPLOAD_TEMP_SUFFIX)
                .tempfile_in(temp.path())
                .unwrap()
                .into_temp_path();
            std::fs::write(&path, text).unwrap();
            path
        };

        let saved = persist_unique_with(part("new"), &target, unsupported).unwrap();

        assert_eq!(saved, temp.path().join("photo (1).jpg"));
        assert_eq!(std::fs::read(&target).unwrap(), b"existing");
        assert_eq!(std::fs::read(&saved).unwrap(), b"new");
        assert_eq!(folder_names(temp.path()), ["photo (1).jpg", "photo.jpg"]);
    }

    #[tokio::test]
    async fn running_uploads_are_not_listed_or_served() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("a.txt"), "a").unwrap();
        std::fs::write(temp.path().join(".upload-x1.part"), "half").unwrap();
        let router = build_ftp_router(ShareState {
            share_path: temp.path().to_path_buf(),
            file_hub: None,
        });
        let get = |uri: &str| {
            let router = router.clone();
            let request = axum::http::Request::builder()
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap();
            async move {
                use tower::ServiceExt;
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, String::from_utf8_lossy(&body).into_owned())
            }
        };

        let (status, listing) = get("/api/list").await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            listing.contains("a.txt") && !listing.contains(".upload-"),
            "{listing}"
        );
        assert_eq!(get("/files/.upload-x1.part").await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn failed_upload_removes_the_partial_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");
        let chunks = stream::iter(vec![chunk("ab"), Err("connection lost".to_string())]);

        assert!(save_upload_stream(&target, chunks).await.is_err());
        assert!(folder_names(temp.path()).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn upload_does_not_write_through_a_dangling_symlink() {
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("outside.txt");
        let share = temp.path().join("share");
        std::fs::create_dir_all(&share).unwrap();
        std::os::unix::fs::symlink(&outside, share.join("photo.jpg")).unwrap();

        save_upload_stream(&share.join("photo.jpg"), stream::iter(vec![chunk("new")]))
            .await
            .unwrap();

        assert!(!outside.exists());
    }
}
