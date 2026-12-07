// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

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

pub(super) fn resolve_sub_path(
    base: &Path,
    requested: Option<&str>,
) -> Result<PathBuf, StatusCode> {
    let resolved = match requested {
        Some(sub) if !sub.is_empty() => {
            let decoded = urlencoding::decode(sub).map_err(|_| StatusCode::BAD_REQUEST)?;
            base.join(decoded.as_ref())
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

fn build_content_disposition(file_name: &str, mime: &str) -> HeaderValue {
    let kind = if is_passive_type(mime) {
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

pub(crate) async fn stream_file_response(path: &Path, request_headers: &HeaderMap) -> Response {
    match tokio::fs::File::open(path).await {
        Ok(file) => stream_open_file(file, path, request_headers).await,
        Err(_) => internal_error("Failed to read file"),
    }
}

/// Streams an already opened file; `path` only gives the MIME type and file name.
pub(crate) async fn stream_open_file(
    mut file: tokio::fs::File,
    path: &Path,
    request_headers: &HeaderMap,
) -> Response {
    let Ok(metadata) = file.metadata().await else {
        return internal_error("Failed to read file");
    };
    let total_size = metadata.len();
    let mime = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();
    let file_name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_DISPOSITION,
            build_content_disposition(&file_name, &mime),
        );
    // No script in a shown file can reach the other shares; PDF viewers do not run sandboxed.
    if mime != "application/pdf" {
        response = response.header(header::CONTENT_SECURITY_POLICY, "sandbox");
    }

    let response = match parse_range_header(request_headers.get(header::RANGE), total_size) {
        RangeRequest::Full => response
            .status(StatusCode::OK)
            .header(header::CONTENT_LENGTH, total_size.to_string())
            .body(Body::from_stream(ReaderStream::new(file))),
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
                .body(Body::from_stream(ReaderStream::new(file.take(length))))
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
        let value = build_content_disposition(name, &mime);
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
    async fn file_responses_forbid_sniffing_and_scripts() {
        let temp = tempfile::tempdir().unwrap();
        let page = temp.path().join("evil.html");
        std::fs::write(&page, "<script>alert(1)</script>").unwrap();
        let response = stream_file_response(&page, &HeaderMap::new()).await;
        let headers = response.headers();
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], "sandbox");
        assert!(headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;"));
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
