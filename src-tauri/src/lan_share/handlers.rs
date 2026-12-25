// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Multipart, Query, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use futures_util::{Stream, StreamExt};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::utils::{path_entry_exists, unique_path_with_index};

use super::streaming::{
    file_or_preview_response, resolve_sub_path, safe_upload_name, share_root_label,
    stream_file_response,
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

    stream_file_response(path, &headers, state.render_html).await
}

pub(super) fn build_stream_dir_router(state: ShareState) -> Router {
    Router::new()
        .route("/", get(stream_dir_page_handler))
        .route("/api/list", get(ftp_list_handler))
        .route("/files/{*path}", get(ftp_file_handler))
        .with_state(state)
}

async fn stream_dir_page_handler() -> Html<&'static str> {
    Html(STREAM_HTML.as_str())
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
    Html(FTP_HTML.as_str())
}

/// Web mode for a folder: its `index.html`, or the file list (without upload) when it has none.
pub(super) fn build_web_router(state: ShareState) -> Router {
    Router::new()
        .route("/", get(web_root_handler))
        // A page's `../` link back to the top of the share.
        .route("/files/", get(|| async { Redirect::to("../") }))
        .route("/api/list", get(ftp_list_handler))
        .route("/files/{*path}", get(ftp_file_handler))
        .with_state(state)
}

const INDEX_PAGE: &str = "index.html";

async fn web_root_handler(State(state): State<ShareState>) -> Response {
    if state.share_path.join(INDEX_PAGE).is_file() {
        return Redirect::to(&format!("files/{INDEX_PAGE}")).into_response();
    }
    Html(FTP_HTML.as_str()).into_response()
}

/// The stop signal of uploads when upload is allowed, read under one lock, so a turn-off in
/// between cannot hand out the fresh signal of the next turn-on.
fn upload_stop(state: &ShareState) -> Option<CancellationToken> {
    let options = state.options.read().unwrap_or_else(PoisonError::into_inner);
    (state.file_hub.is_none() && !state.render_html && options.allow_upload)
        .then(|| options.upload_stop.clone())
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
        "canUpload": upload_stop(&state).is_some(),
        "entries": entries,
    });

    (StatusCode::OK, axum::Json(response_body)).into_response()
}

async fn hub_file_handler(
    hub: &[PathBuf],
    file_path: &str,
    request_headers: &HeaderMap,
    preview: bool,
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

    file_or_preview_response(target, request_headers, false, preview).await
}

async fn ftp_file_handler(
    State(state): State<ShareState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    axum::extract::Path(file_path): axum::extract::Path<String>,
) -> Response {
    let preview = query.as_deref() == Some("preview=1");
    if let Some(hub) = &state.file_hub {
        return hub_file_handler(hub, &file_path, &headers, preview).await;
    }

    let target = match resolve_sub_path(&state.share_path, Some(&file_path)) {
        Ok(path) => path,
        Err(status) => return (status, "Invalid path").into_response(),
    };

    // Web mode: a link to a folder opens its index.html, like on a web server.
    if state.render_html && target.join(INDEX_PAGE).is_file() {
        let folder = file_path.trim_end_matches('/');
        return match file_path.ends_with('/') {
            true => Redirect::to(INDEX_PAGE),
            false => Redirect::to(&format!(
                "{}/{INDEX_PAGE}",
                urlencoding::encode(folder.rsplit('/').next().unwrap_or(folder))
            )),
        }
        .into_response();
    }

    let is_upload_temp = target
        .file_name()
        .is_some_and(|name| is_upload_temp_name(&name.to_string_lossy()));
    if !target.is_file() || is_upload_temp {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    }

    file_or_preview_response(&target, &headers, state.render_html, preview).await
}

async fn ftp_upload_handler(
    State(state): State<ShareState>,
    Query(query): Query<UploadQuery>,
    mut multipart: Multipart,
) -> Response {
    #[cfg(windows)]
    let _write = crate::app_updater::ActiveWrite::start();
    let Some(upload_stop) = upload_stop(&state) else {
        return (StatusCode::FORBIDDEN, "Upload not allowed").into_response();
    };
    let turned_off = || (StatusCode::FORBIDDEN, "Upload turned off").into_response();

    let target_dir = match resolve_sub_path(&state.share_path, query.path.as_deref()) {
        Ok(path) => path,
        Err(status) => return (status, "Invalid upload path").into_response(),
    };

    if !target_dir.is_dir() {
        return (StatusCode::BAD_REQUEST, "Target is not a directory").into_response();
    }

    let mut uploaded_count: u32 = 0;
    let mut failed: Vec<String> = Vec::new();

    loop {
        let field = tokio::select! {
            field = multipart.next_field() => field,
            () = upload_stop.cancelled() => return turned_off(),
        };
        let Ok(Some(field)) = field else {
            break;
        };
        let raw_name = match field.file_name() {
            Some(name) => name.to_string(),
            None => continue,
        };

        let target = safe_upload_name(&raw_name)
            .map(|safe_name| target_dir.join(safe_name))
            .filter(|target| target.parent() == Some(target_dir.as_path()));
        let Some(target) = target else {
            failed.push(raw_name);
            continue;
        };

        match save_upload_stream(&target, field, &upload_stop).await {
            Ok(_) => uploaded_count += 1,
            Err(_) if upload_stop.is_cancelled() => return turned_off(),
            Err(error) => {
                log::warn!("Failed to save an uploaded file: {error}");
                failed.push(raw_name);
            }
        }
    }

    let response_body = serde_json::json!({
        "uploaded": uploaded_count,
        "failed": failed,
    });

    (StatusCode::OK, axum::Json(response_body)).into_response()
}

fn get_unique_path(path: &Path) -> PathBuf {
    unique_path_with_index(path, 1, "file", None, None)
}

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
/// The temporary file is removed when the upload fails, is dropped (share stopped) or `stop`
/// is cancelled (upload turned off), so no cut-off file is left under the real name.
async fn save_upload_stream<ChunkStream, ChunkError>(
    target: &Path,
    chunks: ChunkStream,
    stop: &CancellationToken,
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

    let turned_off = || std::io::Error::other("Upload turned off");
    let mut chunks = std::pin::pin!(chunks);
    loop {
        let chunk = tokio::select! {
            chunk = chunks.next() => chunk,
            () = stop.cancelled() => return Err(turned_off()),
        };
        let Some(chunk) = chunk else {
            break;
        };
        let bytes = chunk.map_err(|error| std::io::Error::other(error.to_string()))?;
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    drop(file);

    if stop.is_cancelled() {
        return Err(turned_off());
    }
    persist_unique(temp_path, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header;
    use futures_util::stream;

    fn chunk(text: &str) -> Result<Bytes, String> {
        Ok(Bytes::from(text.to_string()))
    }

    fn no_stop() -> CancellationToken {
        CancellationToken::new()
    }

    #[tokio::test]
    async fn turning_upload_off_ends_a_waiting_upload_without_a_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");
        let stop = no_stop();
        // The client sent one chunk and waits; nothing more arrives.
        let chunks = stream::iter(vec![chunk("ab")]).chain(stream::pending());
        let turn_off = async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            stop.cancel();
        };

        let (saved, ()) = tokio::join!(save_upload_stream(&target, chunks, &stop), turn_off);

        assert!(saved.is_err());
        assert!(folder_names(temp.path()).is_empty());
    }

    #[tokio::test]
    async fn upload_is_written_chunk_by_chunk() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");

        let saved = save_upload_stream(
            &target,
            stream::iter(vec![chunk("ab"), chunk("cd")]),
            &no_stop(),
        )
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

        let saved = save_upload_stream(&target, stream::iter(vec![chunk("new")]), &no_stop())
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

        let stop = no_stop();
        let upload = save_upload_stream(&target, chunks, &stop);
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
            options: Default::default(),
            render_html: false,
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

    fn write_photo(path: &Path) {
        image::RgbImage::from_fn(1200, 900, |x, y| {
            image::Rgb([(x * 7) as u8, (y * 5) as u8, (x + y) as u8])
        })
        .save(path)
        .unwrap();
    }

    fn stream_state(path: &Path, file_hub: Option<Vec<PathBuf>>) -> ShareState {
        ShareState {
            file_hub,
            render_html: false,
            ..web_state(path)
        }
    }

    async fn is_preview(response: Response) -> bool {
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        image::load_from_memory(&bytes).unwrap().width() == 320
    }

    #[tokio::test]
    async fn previews_are_small_and_as_safe_as_the_file() {
        let temp = tempfile::tempdir().unwrap();
        write_photo(&temp.path().join("photo.jpg"));
        std::fs::write(temp.path().join("broken.jpg"), "no picture").unwrap();
        let router = build_stream_dir_router(stream_state(temp.path(), None));
        let original = send(&router, get_request("/files/photo.jpg")).await;
        let preview = send(&router, get_request("/files/photo.jpg?preview=1")).await;
        for name in [
            header::CONTENT_TYPE,
            header::X_CONTENT_TYPE_OPTIONS,
            header::CONTENT_SECURITY_POLICY,
            header::CONTENT_DISPOSITION,
            header::CACHE_CONTROL,
        ] {
            assert_eq!(
                original.headers()[&name],
                preview.headers()[&name],
                "{name}"
            );
        }
        let original_tag = original.headers()[header::ETAG].clone();
        let preview_tag = preview.headers()[header::ETAG].clone();
        assert_ne!(original_tag, preview_tag);
        assert!(is_preview(preview).await);
        assert!(!is_preview(original).await);

        let ask = |uri: &str, tag: &axum::http::HeaderValue| {
            let mut request = get_request(uri);
            request
                .headers_mut()
                .insert(header::IF_NONE_MATCH, tag.clone());
            send(&router, request)
        };
        let known = ask("/files/photo.jpg?preview=1", &preview_tag).await;
        assert_eq!(known.status(), StatusCode::NOT_MODIFIED);
        assert!(body(known).await.1.is_empty());
        let other = ask("/files/photo.jpg", &preview_tag).await;
        assert_eq!(other.status(), StatusCode::OK);

        let broken = send(&router, get_request("/files/broken.jpg?preview=1")).await;
        let tag = broken.headers()[header::ETAG].clone();
        assert_eq!(body(broken).await, (StatusCode::OK, "no picture".into()));
        let known = ask("/files/broken.jpg?preview=1", &tag).await;
        assert_eq!(known.status(), StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn previews_stay_inside_the_share() {
        let temp = tempfile::tempdir().unwrap();
        let share = temp.path().join("share");
        std::fs::create_dir(&share).unwrap();
        let secret = temp.path().join("secret.jpg");
        write_photo(&secret);
        write_photo(&share.join("photo.jpg"));
        std::fs::copy(&secret, share.join(".upload-x.jpg.part")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, share.join("link.jpg")).unwrap();

        let folder = build_stream_dir_router(stream_state(&share, None));
        let absolute = urlencoding::encode(secret.to_str().unwrap()).into_owned();
        for file in [
            "..%2Fsecret.jpg",
            "%252e%252e%252fsecret.jpg",
            absolute.as_str(),
            "link.jpg",
            ".upload-x.jpg.part",
            "",
        ] {
            let uri = format!("/files/{file}?preview=1");
            let status = send(&folder, get_request(&uri)).await.status();
            assert!(status.is_client_error(), "{file}: {status}");
        }

        let photo = share.join("photo.jpg");
        let hub = build_stream_dir_router(stream_state(&share, Some(vec![photo.clone(), photo])));
        assert!(is_preview(send(&hub, get_request("/files/1?preview=1")).await).await);
        for file in ["2", "-1", "photo.jpg", "..%2Fsecret.jpg"] {
            let uri = format!("/files/{file}?preview=1");
            let status = send(&hub, get_request(&uri)).await.status();
            assert_eq!(status, StatusCode::NOT_FOUND, "{file}");
        }
    }

    async fn send(router: &Router, request: axum::http::Request<axum::body::Body>) -> Response {
        use tower::ServiceExt;
        router.clone().oneshot(request).await.unwrap()
    }

    fn get_request(uri: &str) -> axum::http::Request<axum::body::Body> {
        axum::http::Request::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .unwrap()
    }

    fn location(response: &Response) -> &str {
        response.headers()[header::LOCATION].to_str().unwrap()
    }

    fn web_state(path: &Path) -> ShareState {
        ShareState {
            share_path: path.to_path_buf(),
            file_hub: None,
            options: Default::default(),
            render_html: true,
        }
    }

    #[tokio::test]
    async fn web_mode_opens_index_pages_and_never_uploads() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("index.html"), "<p>home</p>").unwrap();
        std::fs::create_dir(temp.path().join("about us")).unwrap();
        std::fs::write(temp.path().join("about us").join("index.html"), "<p>a</p>").unwrap();
        let state = web_state(temp.path());
        state.options.write().unwrap().allow_upload = true;
        let router = build_web_router(state);

        let root = send(&router, get_request("/")).await;
        assert!(root.status().is_redirection());
        assert_eq!(location(&root), "files/index.html");
        let page = send(&router, get_request("/files/index.html")).await;
        assert_eq!(page.status(), StatusCode::OK);
        assert!(page.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("inline;"));

        let folder = send(&router, get_request("/files/about%20us")).await;
        assert_eq!(location(&folder), "about%20us/index.html");
        let folder = send(&router, get_request("/files/about%20us/")).await;
        assert_eq!(location(&folder), "index.html");
        let top = send(&router, get_request("/files/")).await;
        assert_eq!(location(&top), "../");

        let (_, listing) = body(send(&router, get_request("/api/list")).await).await;
        assert!(listing.contains("\"canUpload\":false"), "{listing}");
        let upload = axum::http::Request::builder()
            .method("POST")
            .uri("/api/upload")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(send(&router, upload).await.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn web_mode_without_index_shows_the_file_list() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("a.html"), "<p>a</p>").unwrap();
        let router = build_web_router(web_state(temp.path()));

        let (status, page) = body(send(&router, get_request("/")).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(page, *FTP_HTML);
    }

    #[test]
    fn both_pages_contain_the_shared_parts() {
        for page in [FTP_HTML.as_str(), STREAM_HTML.as_str()] {
            assert!(page.contains(".breadcrumb-segment {"));
            assert!(page.contains("function escapeHtml ("));
            assert!(!page.contains("SHARED_"));
        }
    }

    #[tokio::test]
    async fn ftp_upload_is_off_until_turned_on() {
        let temp = tempfile::tempdir().unwrap();
        let state = ShareState {
            share_path: temp.path().to_path_buf(),
            file_hub: None,
            options: Default::default(),
            render_html: false,
        };
        let router = build_ftp_router(state.clone());
        let upload = || {
            axum::http::Request::builder()
                .method("POST")
                .uri("/api/upload")
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=x")
                .body(axum::body::Body::from(
                    "--x\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a.txt\"\r\n\r\nhi\r\n--x--\r\n",
                ))
                .unwrap()
        };

        assert_eq!(
            send(&router, upload()).await.status(),
            StatusCode::FORBIDDEN
        );
        assert!(folder_names(temp.path()).is_empty());

        state.options.write().unwrap().allow_upload = true;
        assert_eq!(send(&router, upload()).await.status(), StatusCode::OK);
        assert_eq!(folder_names(temp.path()), ["a.txt"]);
    }

    #[tokio::test]
    async fn upload_names_the_files_it_could_not_save() {
        let temp = tempfile::tempdir().unwrap();
        let state = ShareState {
            render_html: false,
            ..web_state(temp.path())
        };
        state.options.write().unwrap().allow_upload = true;
        let router = build_ftp_router(state);
        let file = |name: &str| {
            format!("--x\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{name}\"\r\n\r\nhi\r\n")
        };
        // Too long for every file system, so writing it fails.
        let too_long = "n".repeat(300);
        let request = axum::http::Request::builder()
            .method("POST")
            .uri("/api/upload")
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=x")
            .body(axum::body::Body::from(format!(
                "{}{}{}{}--x--\r\n",
                file("a.txt"),
                file("b:c.txt"),
                file(&too_long),
                file("d.txt")
            )))
            .unwrap();

        let (status, answer) = body(send(&router, request).await).await;

        assert_eq!(status, StatusCode::OK);
        let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(
            answer,
            serde_json::json!({ "uploaded": 2, "failed": ["b:c.txt", too_long] })
        );
        assert_eq!(folder_names(temp.path()), ["a.txt", "d.txt"]);
    }

    async fn body(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn failed_upload_removes_the_partial_file() {
        let temp = tempfile::tempdir().unwrap();
        let target = temp.path().join("photo.jpg");
        let chunks = stream::iter(vec![chunk("ab"), Err("connection lost".to_string())]);

        assert!(save_upload_stream(&target, chunks, &no_stop())
            .await
            .is_err());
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

        save_upload_stream(
            &share.join("photo.jpg"),
            stream::iter(vec![chunk("new")]),
            &no_stop(),
        )
        .await
        .unwrap();

        assert!(!outside.exists());
    }
}
