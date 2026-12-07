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

fn build_content_disposition(file_name: &str) -> HeaderValue {
    let encoded = urlencoding::encode(file_name);
    let value = format!("inline; filename*=UTF-8''{encoded}");
    HeaderValue::from_str(&value).unwrap_or_else(|_| HeaderValue::from_static("inline"))
}

pub(super) fn sanitize_upload_filename(raw_name: &str) -> Option<String> {
    let name = Path::new(raw_name)
        .file_name()?
        .to_string_lossy()
        .to_string();
    if name.is_empty() {
        return None;
    }
    Some(name)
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
    let response = Response::builder()
        .header(header::CONTENT_TYPE, HeaderValue::from_str(&mime).unwrap())
        .header(header::ACCEPT_RANGES, "bytes")
        .header(
            header::CONTENT_DISPOSITION,
            build_content_disposition(&file_name),
        );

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
