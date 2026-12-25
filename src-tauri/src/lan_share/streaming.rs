// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::TryStreamExt;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};
use tokio::sync::Semaphore;
use tokio_util::io::ReaderStream;

use crate::image_thumbnails::{shared_picture_preview, SHARED_PREVIEW_MAX_TIME};

/// Bytes of shared files sent since the app started; the app adds the growth to its stats.
static LAN_BYTES_SENT: AtomicU64 = AtomicU64::new(0);

pub(super) fn lan_bytes_sent() -> u64 {
    LAN_BYTES_SENT.load(Ordering::Relaxed)
}

/// How much of a file is read at a time.
const FILE_CHUNK_BYTES: usize = 64 * 1024;

/// Counts each chunk as it is handed to the connection, so a cut-off download counts what went out.
fn file_body(reader: impl AsyncRead + Send + 'static, count_sent: bool) -> Body {
    // The default of 4 KB asks the disk 50,000 times for a file of 200 MB.
    let stream = ReaderStream::with_capacity(reader, FILE_CHUNK_BYTES);
    if !count_sent {
        return Body::from_stream(stream);
    }
    Body::from_stream(stream.inspect_ok(|chunk| {
        LAN_BYTES_SENT.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }))
}

pub(super) fn share_root_label(share_path: &Path) -> String {
    share_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|label| !label.is_empty())
        .or_else(|| {
            share_path.canonicalize().ok().and_then(|canonical| {
                canonical
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .filter(|label| !label.is_empty())
            })
        })
        .unwrap_or_else(|| "Shared".to_string())
}

pub(super) fn canonicalize_hub_paths(paths: &[String]) -> Result<Vec<PathBuf>, String> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out: Vec<PathBuf> = Vec::new();
    for path_str in paths {
        let path = PathBuf::from(path_str);
        if !path.exists() {
            return Err(format!("Path does not exist: {path_str}"));
        }
        let canonical = path
            .canonicalize()
            .map_err(|_| format!("Failed to resolve path: {path_str}"))?;
        if !canonical.is_file() {
            return Err("Multi-file share requires files only".into());
        }
        if seen.insert(canonical.clone()) {
            out.push(canonical);
        }
    }
    if out.len() < 2 {
        return Err("Select at least two files for multi-file share".into());
    }
    Ok(out)
}

/// `requested` comes already decoded from the path or query extractor; it is not decoded again,
/// so a `%` in a file name stays a `%`.
pub(super) fn resolve_sub_path(
    base: &Path,
    requested: Option<&str>,
) -> Result<PathBuf, StatusCode> {
    let resolved = match requested {
        Some(sub) if !sub.is_empty() => {
            // Checked before any file access: on Windows a `\\server\x` path would already
            // open a network connection.
            let is_relative = Path::new(sub)
                .components()
                .all(|component| !matches!(component, Component::Prefix(_) | Component::RootDir));
            // `file.txt:stream` names a hidden data stream of the file on Windows.
            let names_a_stream = cfg!(windows) && sub.contains(':');
            if !is_relative || names_a_stream {
                return Err(StatusCode::BAD_REQUEST);
            }
            base.join(sub)
        }
        _ => base.to_path_buf(),
    };

    let canonical_base = base.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let canonical_resolved = resolved.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;

    if !canonical_resolved.starts_with(&canonical_base) {
        return Err(StatusCode::FORBIDDEN);
    }

    Ok(canonical_resolved)
}

/// Types a browser only shows and never runs. Everything else (HTML, SVG, XML, scripts and
/// unknown types) is sent as a download, because every share shares one origin.
fn is_passive_type(mime: &str) -> bool {
    (mime.starts_with("image/") && mime != "image/svg+xml")
        || mime.starts_with("video/")
        || mime.starts_with("audio/")
        || mime == "application/pdf"
        || mime == "text/plain"
}

/// Web mode pages: shown, but no scripts, forms or content from other servers. Same origin
/// without scripts lets fonts and password-protected images of the share load.
const WEB_PAGE_CSP: &str = "sandbox allow-same-origin allow-popups allow-popups-to-escape-sandbox     allow-downloads; default-src 'self' data:; script-src 'none'; style-src 'self' 'unsafe-inline'     data:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";

fn is_web_page(mime: &str, render_html: bool) -> bool {
    render_html && mime == "text/html"
}

fn build_content_disposition(file_name: &str, mime: &str, render_html: bool) -> HeaderValue {
    let kind = if is_passive_type(mime) || is_web_page(mime, render_html) {
        "inline"
    } else {
        "attachment"
    };
    let encoded = urlencoding::encode(file_name);
    HeaderValue::from_str(&format!("{kind}; filename*=UTF-8''{encoded}"))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

/// One plain file name, or None: no path separators, drive prefixes, `.` or `..`, control
/// characters, Windows device names (CON, NUL, COM1, ... with any extension) or a trailing dot or
/// space. Checked the same on every system, so a name never means a path on Windows.
pub(super) fn safe_upload_name(name: &str) -> Option<&str> {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|char| matches!(char, '/' | '\\' | ':') || char.is_control())
    {
        return None;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let is_device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    if is_device {
        None
    } else {
        Some(name)
    }
}

#[derive(Debug, PartialEq)]
enum RangeRequest {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

fn parse_range_header(range_value: Option<&HeaderValue>, total_size: u64) -> RangeRequest {
    let Some(byte_range) = range_value
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("bytes="))
    else {
        return RangeRequest::Full;
    };
    if byte_range.contains(',') {
        return RangeRequest::Full;
    }
    let Some((start_str, end_str)) = byte_range.split_once('-') else {
        return RangeRequest::Full;
    };
    let (start_str, end_str) = (start_str.trim(), end_str.trim());

    if start_str.is_empty() {
        let Ok(suffix_length) = end_str.parse::<u64>() else {
            return RangeRequest::Full;
        };
        if suffix_length == 0 || total_size == 0 {
            return RangeRequest::Unsatisfiable;
        }
        return RangeRequest::Partial(total_size.saturating_sub(suffix_length), total_size - 1);
    }

    let Ok(start) = start_str.parse::<u64>() else {
        return RangeRequest::Full;
    };
    let end = if end_str.is_empty() {
        u64::MAX
    } else {
        match end_str.parse::<u64>() {
            Ok(end) if end >= start => end,
            _ => return RangeRequest::Full,
        }
    };
    if start >= total_size {
        return RangeRequest::Unsatisfiable;
    }
    RangeRequest::Partial(start, end.min(total_size - 1))
}

fn internal_error(message: &'static str) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, message).into_response()
}

/// `render_html`: web mode, HTML is shown instead of downloaded.
pub(super) async fn stream_file_response(
    path: &Path,
    request_headers: &HeaderMap,
    render_html: bool,
) -> Response {
    let Ok(file) = tokio::fs::File::open(path).await else {
        return internal_error("Failed to read file");
    };
    let tag = match file.metadata().await {
        Ok(metadata) => image_tag(&metadata, path, ""),
        Err(_) => None,
    };
    let response = stream_open_file(file, path, request_headers, render_html, true).await;
    match tag {
        Some(tag) if !response.status().is_server_error() => {
            revalidated(response, &tag, request_headers)
        }
        _ => response,
    }
}

/// Only for images: a player joins ranges of a video, which a weak ETag does not allow.
/// `kind` tells a preview from the original.
fn image_tag(metadata: &std::fs::Metadata, path: &Path, kind: &str) -> Option<HeaderValue> {
    if mime_guess::from_path(path).first()?.type_() != "image" {
        return None;
    }
    let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    HeaderValue::from_str(&format!(
        "W/\"{:x}-{:x}{kind}\"",
        metadata.len(),
        modified.as_nanos()
    ))
    .ok()
}

fn has_tag(request_headers: &HeaderMap, tag: &HeaderValue) -> bool {
    request_headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|value| value.trim() == tag)
}

/// The browser may keep the picture, but asks every time whether it is still the same and
/// still shared. When it has this version, the answer is a 304 without the picture.
fn revalidated(mut response: Response, tag: &HeaderValue, request_headers: &HeaderMap) -> Response {
    if has_tag(request_headers, tag) {
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        // `Body::empty()` would get a Content-Length of 0, but the picture is not empty.
        *response.body_mut() =
            Body::from_stream(futures_util::stream::empty::<std::io::Result<Vec<u8>>>());
        response.headers_mut().remove(header::CONTENT_LENGTH);
        response.headers_mut().remove(header::CONTENT_RANGE);
    }
    let headers = response.headers_mut();
    headers.insert(header::ETAG, tag.clone());
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    response
}

/// Longest edge of the pictures in the overview.
const PREVIEW_DIMENSION: u32 = 320;
/// For all shares together: a page asks for many pictures at once.
const MAX_RUNNING_PREVIEWS: usize = 3;
static PREVIEW_SLOTS: Semaphore = Semaphore::const_new(MAX_RUNNING_PREVIEWS);

/// The file, or with `preview` a small copy of it when there is one.
pub(super) async fn file_or_preview_response(
    path: &Path,
    request_headers: &HeaderMap,
    render_html: bool,
    preview: bool,
) -> Response {
    // A shared web page can have links of its own that look like this.
    if preview && !render_html {
        if let Some(response) = preview_response(path, request_headers).await {
            return response;
        }
    }
    stream_file_response(path, request_headers, render_html).await
}

async fn preview_response(path: &Path, request_headers: &HeaderMap) -> Option<Response> {
    let metadata = tokio::fs::metadata(path).await.ok()?;
    // The browser got the original last time, because there is no preview of this version.
    if has_tag(request_headers, &image_tag(&metadata, path, "")?) {
        return None;
    }
    let tag = image_tag(&metadata, path, &format!("-{PREVIEW_DIMENSION}"))?;
    let content = if has_tag(request_headers, &tag) {
        Vec::new()
    } else {
        let source = path.to_path_buf();
        let preview = in_preview_slot(move || shared_picture_preview(&source, PREVIEW_DIMENSION));
        // Also ends the wait behind a drive that does not answer or a visitor who asks for a lot.
        tokio::time::timeout(SHARED_PREVIEW_MAX_TIME, preview)
            .await
            .ok()??
            .unwrap_or_else(|error| {
                log::debug!("LAN share sends the original: {error}");
                None
            })?
    };
    let response = file_headers(path, false)
        .header(header::CONTENT_LENGTH, content.len())
        .body(file_body(std::io::Cursor::new(content), true))
        .ok()?;
    Some(revalidated(response, &tag, request_headers))
}

/// A visitor who leaves while waiting frees the place in the queue. A job that already runs
/// keeps its slot to the end, so there are never more than `MAX_RUNNING_PREVIEWS`.
async fn in_preview_slot<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let slot = PREVIEW_SLOTS.acquire().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        job()
    })
    .await
    .ok()
}

/// Type, name and the headers that keep a shown file from running anything.
fn file_headers(path: &Path, render_html: bool) -> axum::http::response::Builder {
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let headers = Response::builder()
        .header(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap())
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_DISPOSITION,
            build_content_disposition(&file_name, &mime, render_html),
        );
    // No script in a shown file can reach the other shares; PDF viewers do not run sandboxed.
    if is_web_page(&mime, render_html) {
        headers.header(header::CONTENT_SECURITY_POLICY, WEB_PAGE_CSP)
    } else if mime != "application/pdf" {
        headers.header(header::CONTENT_SECURITY_POLICY, "sandbox")
    } else {
        headers
    }
}

/// Streams an already opened file; `path` only gives the MIME type and file name.
/// `count_sent`: the bytes count as shared over the LAN.
pub(crate) async fn stream_open_file(
    mut file: tokio::fs::File,
    path: &Path,
    request_headers: &HeaderMap,
    render_html: bool,
    count_sent: bool,
) -> Response {
    let Ok(metadata) = file.metadata().await else {
        return internal_error("Failed to read file");
    };
    let total_size = metadata.len();
    let response = file_headers(path, render_html).header(header::ACCEPT_RANGES, "bytes");

    let response = match parse_range_header(request_headers.get(header::RANGE), total_size) {
        RangeRequest::Full => response
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, total_size.to_string())
            .body(file_body(file, count_sent)),
        RangeRequest::Partial(range_start, range_end) => {
            if file
                .seek(std::io::SeekFrom::Start(range_start))
                .await
                .is_err()
            {
                return internal_error("Failed to seek file");
            }
            let length = range_end - range_start + 1;
            response
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_LENGTH, length.to_string())
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {range_start}-{range_end}/{total_size}"),
                )
                .body(file_body(file.take(length), count_sent))
        }
        RangeRequest::Unsatisfiable => response
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{total_size}"))
            .body(Body::empty()),
    };
    response.unwrap_or_else(|_| internal_error("Failed to build response"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_are_upload_names() {
        for name in [
            "photo.jpg",
            "Bericht Q3.pdf",
            ".hidden",
            "com10.txt",
            "console.log",
            "a..b",
        ] {
            assert_eq!(safe_upload_name(name), Some(name), "{name}");
        }
        for name in [
            "",
            ".",
            "..",
            "a/b",
            "a\\C:evil",
            "C:evil",
            "C:",
            "..\\x",
            "x\0",
            "x\n",
            "file.",
            "file ",
            "CON",
            "con.txt",
            "Nul",
            "aux.tar.gz",
            "COM1",
            "lpt9.log",
            "COM1 .txt",
        ] {
            assert_eq!(safe_upload_name(name), None, "{name:?}");
        }
    }

    fn disposition(name: &str) -> String {
        let mime = mime_guess::from_path(name)
            .first_or_octet_stream()
            .to_string();
        let value = build_content_disposition(name, &mime, false);
        value
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string()
    }

    #[test]
    fn active_files_are_downloads() {
        for name in [
            "a.html", "a.htm", "a.xhtml", "a.svg", "a.xml", "a.js", "a.mjs", "a.bin", "noext",
        ] {
            assert_eq!(disposition(name), "attachment", "{name}");
        }
        for name in ["a.jpg", "a.png", "a.mp4", "a.mp3", "a.pdf", "a.txt"] {
            assert_eq!(disposition(name), "inline", "{name}");
        }
    }

    #[tokio::test]
    async fn sent_file_bytes_are_counted() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("data.bin");
        std::fs::write(&file, vec![7u8; 5000]).unwrap();
        let mut range = HeaderMap::new();
        range.insert(header::RANGE, HeaderValue::from_static("bytes=100-199"));
        let before = lan_bytes_sent();

        for headers in [HeaderMap::new(), range] {
            let response = stream_file_response(&file, &headers, false).await;
            axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
        }

        // Other tests may serve files at the same time.
        assert!(lan_bytes_sent() - before >= 5100);
    }

    async fn conditional(path: &Path, tag: Option<&HeaderValue>, range: bool) -> Response {
        let mut headers = HeaderMap::new();
        if let Some(tag) = tag {
            headers.insert(header::IF_NONE_MATCH, tag.clone());
        }
        if range {
            headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        }
        stream_file_response(path, &headers, false).await
    }

    #[tokio::test]
    async fn an_image_is_sent_again_only_after_a_change() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("photo.jpg");
        std::fs::write(&path, "12345").unwrap();
        let first = conditional(&path, None, false).await;
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(first.headers()[header::CACHE_CONTROL], "private, no-cache");
        let tag = first.headers()[header::ETAG].clone();
        assert!(tag.to_str().unwrap().starts_with("W/\""));

        let same = conditional(&path, Some(&tag), false).await;
        assert_eq!(same.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(same.headers()[header::ETAG], tag);
        assert_eq!(same.headers()[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(same.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(same.headers()[header::CONTENT_SECURITY_POLICY], "sandbox");
        assert!(!same.headers().contains_key(header::CONTENT_LENGTH));
        let body = axum::body::to_bytes(same.into_body(), usize::MAX).await;
        assert!(body.unwrap().is_empty());
        let several = HeaderValue::from_str(&format!("\"x\", {}", tag.to_str().unwrap())).unwrap();
        assert_eq!(
            conditional(&path, Some(&several), false).await.status(),
            StatusCode::NOT_MODIFIED
        );

        let range = conditional(&path, None, true).await;
        assert_eq!(range.status(), StatusCode::PARTIAL_CONTENT);

        // Same size, other time; then same time, other size.
        let modified = path.metadata().unwrap().modified().unwrap();
        let set_modified = |time| {
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(time).unwrap();
        };
        set_modified(modified + std::time::Duration::from_millis(20));
        let changed = conditional(&path, Some(&tag), false).await;
        assert_eq!(changed.status(), StatusCode::OK);
        std::fs::write(&path, "123456").unwrap();
        set_modified(modified);
        let changed = conditional(&path, Some(&tag), false).await;
        assert_eq!(changed.status(), StatusCode::OK);
    }

    /// For tests that keep all places: two at once would wait for each other.
    static ALL_SLOTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test(start_paused = true)]
    async fn a_visitor_does_not_wait_for_a_blocked_preview() {
        let _all_slots = ALL_SLOTS.lock().await;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("photo.jpg");
        image::RgbImage::from_fn(900, 600, |x, y| image::Rgb([x as u8, y as u8, 9]))
            .save(&path)
            .unwrap();
        let _blocked = PREVIEW_SLOTS
            .acquire_many(MAX_RUNNING_PREVIEWS as u32)
            .await
            .unwrap();
        let response = file_or_preview_response(&path, &HeaderMap::new(), false, true).await;
        let size = path.metadata().unwrap().len();
        assert_eq!(
            response.headers()[header::CONTENT_LENGTH],
            HeaderValue::from(size)
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn only_three_previews_are_made_at_once() {
        static RUNNING: AtomicU64 = AtomicU64::new(0);
        let jobs = (0..12).map(|_| {
            in_preview_slot(|| {
                let running = RUNNING.fetch_add(1, Ordering::SeqCst) + 1;
                std::thread::sleep(std::time::Duration::from_millis(15));
                RUNNING.fetch_sub(1, Ordering::SeqCst);
                running
            })
        });
        let most = futures_util::future::join_all(jobs)
            .await
            .into_iter()
            .map(Option::unwrap)
            .max()
            .unwrap();
        assert!(most <= 3, "{most} at once");
    }

    #[tokio::test]
    async fn a_visitor_who_leaves_frees_only_a_waiting_place() {
        let _all_slots = ALL_SLOTS.lock().await;
        let (finish, wait) = std::sync::mpsc::channel::<()>();
        let wait = std::sync::Arc::new(std::sync::Mutex::new(wait));
        let (started, mut starts) = tokio::sync::mpsc::unbounded_channel();
        let mut running: Vec<_> = (0..MAX_RUNNING_PREVIEWS)
            .map(|_| {
                let (wait, started) = (wait.clone(), started.clone());
                Box::pin(in_preview_slot(move || {
                    started.send(()).unwrap();
                    let _ = wait.lock().unwrap().recv();
                }))
            })
            .collect();
        for job in &mut running {
            while futures_util::poll!(job.as_mut()).is_pending() && starts.try_recv().is_err() {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }
        // Their visitors leave, but the decoders still run: nobody else gets in.
        drop(running);
        let (ran, mut has_run) = tokio::sync::oneshot::channel();
        let mut leaving = Box::pin(in_preview_slot(move || ran.send(()).unwrap()));
        let mut staying = Box::pin(in_preview_slot(|| ()));
        assert!(futures_util::poll!(leaving.as_mut()).is_pending());
        assert!(futures_util::poll!(staying.as_mut()).is_pending());
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert!(futures_util::poll!(staying.as_mut()).is_pending());

        drop(leaving);
        drop(finish);
        let done = tokio::time::timeout(std::time::Duration::from_secs(10), staying).await;
        assert_eq!(done.unwrap(), Some(()));
        assert!(has_run.try_recv().is_err(), "nobody waits for this preview");
    }

    #[tokio::test]
    async fn only_images_may_be_kept() {
        let temp = tempfile::tempdir().unwrap();
        for name in ["clip.mp4", "song.mp3", "a.pdf", "a.txt", "noext"] {
            let path = temp.path().join(name);
            std::fs::write(&path, "12345").unwrap();
            let response = conditional(&path, None, false).await;
            assert!(!response.headers().contains_key(header::ETAG), "{name}");
            assert!(
                !response.headers().contains_key(header::CACHE_CONTROL),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn large_files_and_ranges_are_sent_in_large_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("video.mp4");
        let bytes: Vec<u8> = (0..3 * FILE_CHUNK_BYTES + 100)
            .map(|index| (index % 251) as u8)
            .collect();
        std::fs::write(&path, &bytes).unwrap();
        let mut range = HeaderMap::new();
        range.insert(header::RANGE, HeaderValue::from_static("bytes=1000-150999"));

        for (headers, expected) in [
            (HeaderMap::new(), &bytes[..]),
            (range, &bytes[1000..151_000]),
        ] {
            let response = stream_file_response(&path, &headers, false).await;
            let chunks: Vec<_> = response
                .into_body()
                .into_data_stream()
                .try_collect()
                .await
                .unwrap();
            assert_eq!(chunks.concat(), expected);
            // A read may return less than a full piece, so the number of pieces is not fixed.
            assert!(chunks.iter().any(|chunk| chunk.len() == FILE_CHUNK_BYTES));
        }
    }

    #[tokio::test]
    async fn file_responses_forbid_sniffing_and_scripts() {
        let temp = tempfile::tempdir().unwrap();
        let page = temp.path().join("evil.html");
        std::fs::write(&page, "<script>alert(1)</script>").unwrap();
        let response = stream_file_response(&page, &HeaderMap::new(), false).await;
        let headers = response.headers();
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], "sandbox");
        assert!(headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;"));
    }

    #[tokio::test]
    async fn web_mode_shows_html_without_scripts() {
        let temp = tempfile::tempdir().unwrap();
        let page = temp.path().join("index.html");
        let svg = temp.path().join("logo.svg");
        std::fs::write(&page, "<p>hi</p>").unwrap();
        std::fs::write(&svg, "<svg/>").unwrap();

        let response = stream_file_response(&page, &HeaderMap::new(), true).await;
        let headers = response.headers();
        assert!(headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("inline;"));
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], WEB_PAGE_CSP);
        let csp = WEB_PAGE_CSP.split(';').next().unwrap();
        assert!(!csp.contains("allow-scripts") && !csp.contains("allow-forms"));
        assert!(WEB_PAGE_CSP.contains("script-src 'none'"));

        // Other active types stay downloads in web mode.
        let response = stream_file_response(&svg, &HeaderMap::new(), true).await;
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], "sandbox");
        assert!(headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;"));
    }

    #[test]
    fn sub_paths_are_not_decoded_twice() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("100%25.txt"), "a").unwrap();
        std::fs::create_dir(temp.path().join("sub")).unwrap();
        std::fs::write(temp.path().join("sub").join("a.txt"), "a").unwrap();
        let resolve = |path: &str| resolve_sub_path(temp.path(), Some(path));
        assert!(resolve("100%25.txt").unwrap().ends_with("100%25.txt"));
        assert!(resolve("sub/a.txt").unwrap().ends_with("a.txt"));
        assert!(resolve("sub%2Fa.txt").is_err());
        assert!(resolve("../x").is_err());
        assert_eq!(resolve("/etc/passwd"), Err(StatusCode::BAD_REQUEST));
        #[cfg(windows)]
        for path in [
            r"\\server\share\x",
            r"C:\x",
            "C:x",
            "100%25.txt:Zone.Identifier",
        ] {
            assert_eq!(resolve(path), Err(StatusCode::BAD_REQUEST), "{path}");
        }
    }

    fn parse(value: &str, total_size: u64) -> RangeRequest {
        parse_range_header(Some(&HeaderValue::from_str(value).unwrap()), total_size)
    }

    #[test]
    fn parses_ranges() {
        assert_eq!(parse_range_header(None, 10), RangeRequest::Full);
        assert_eq!(parse("bytes=2-5", 10), RangeRequest::Partial(2, 5));
        assert_eq!(parse("bytes=2-", 10), RangeRequest::Partial(2, 9));
        assert_eq!(parse("bytes=4-99", 10), RangeRequest::Partial(4, 9));
        assert_eq!(parse("bytes=-3", 10), RangeRequest::Partial(7, 9));
        assert_eq!(parse("bytes=-30", 10), RangeRequest::Partial(0, 9));
    }

    #[test]
    fn ranges_past_the_end_are_unsatisfiable() {
        assert_eq!(parse("bytes=10-", 10), RangeRequest::Unsatisfiable);
        assert_eq!(parse("bytes=50-60", 10), RangeRequest::Unsatisfiable);
        assert_eq!(parse("bytes=-0", 10), RangeRequest::Unsatisfiable);
        assert_eq!(parse("bytes=0-", 0), RangeRequest::Unsatisfiable);
    }

    #[test]
    fn invalid_ranges_are_ignored() {
        assert_eq!(parse("bytes=5-2", 10), RangeRequest::Full);
        assert_eq!(parse("bytes=a-2", 10), RangeRequest::Full);
        assert_eq!(parse("bytes=0-1,4-5", 10), RangeRequest::Full);
        assert_eq!(parse("items=0-1", 10), RangeRequest::Full);
    }
}
