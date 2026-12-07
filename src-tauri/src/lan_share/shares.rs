// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::PoisonError;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Router;
use futures_util::StreamExt;
use tower::ServiceExt;

use super::types::{Share, ShareList};

const MAX_NAME_CHARS: usize = 60;

/// Readable link name: lowercase letters, digits, dots and hyphens; German umlauts become
/// ae, oe, ue, ss; spaces and other characters become one hyphen.
fn slug(text: &str) -> String {
    let mut slug = String::new();
    for char in text.chars().flat_map(char::to_lowercase) {
        match char {
            'a'..='z' | '0'..='9' | '.' => slug.push(char),
            '\u{e4}' => slug.push_str("ae"),
            '\u{f6}' => slug.push_str("oe"),
            '\u{fc}' => slug.push_str("ue"),
            '\u{df}' => slug.push_str("ss"),
            _ if !slug.ends_with('-') => slug.push('-'),
            _ => {}
        }
    }
    let slug: String = slug
        .trim_matches(['-', '.'])
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    let slug = slug.trim_end_matches(['-', '.']);
    if slug.is_empty() {
        "share".to_string()
    } else {
        slug.to_string()
    }
}

/// The name of the shared item; several files use the first one plus "-and-N-more".
pub(super) fn base_share_name(path: &Path, file_count: usize) -> String {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = slug(&file_name);
    if file_count > 1 {
        format!("{name}-and-{}-more", file_count - 1)
    } else {
        name
    }
}

/// `base`, or `base-2`, `base-3`, ... when a running share already uses it.
pub(super) fn unique_share_name(shares: &[Share], base: &str) -> String {
    let is_used = |name: &str| shares.iter().any(|share| share.name == name);
    if !is_used(base) {
        return base.to_string();
    }
    (2..)
        .map(|index| format!("{base}-{index}"))
        .find(|name| !is_used(name))
        .unwrap_or_else(|| base.to_string())
}

pub(super) fn share_url_path(name: &str) -> String {
    format!("/{name}/")
}

fn find_share(shares: &ShareList, name: &str) -> Option<Share> {
    let shares = shares.read().unwrap_or_else(PoisonError::into_inner);
    shares.iter().find(|share| share.name == name).cloned()
}

/// A new share id; ids count up for the whole run of the app and are never reused.
pub(super) fn new_share_id() -> String {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    NEXT_ID.fetch_add(1, Ordering::Relaxed).to_string()
}

pub(super) fn remove_share(shares: &ShareList, id: &str) -> Option<Share> {
    let mut shares = shares.write().unwrap_or_else(PoisonError::into_inner);
    let index = shares.iter().position(|share| share.id == id)?;
    Some(shares.remove(index))
}

/// The one router of the HTTP and HTTPS servers. Anything outside `/<name>/` is 404.
pub(super) fn build_share_dispatch_router(shares: ShareList) -> Router {
    Router::new().fallback(dispatch).with_state(shares)
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

async fn dispatch(State(shares): State<ShareList>, mut request: Request) -> Response {
    let Some(rest) = request.uri().path().strip_prefix('/') else {
        return not_found();
    };
    let (name, sub_path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let Some(share) = find_share(&shares, name) else {
        return not_found();
    };
    if sub_path.is_empty() {
        return Redirect::permanent(&share_url_path(&share.name)).into_response();
    }

    let share_uri = match request.uri().query() {
        Some(query) => format!("{sub_path}?{query}"),
        None => sub_path.to_string(),
    };
    let Ok(share_uri) = share_uri.parse::<Uri>() else {
        return (StatusCode::BAD_REQUEST, "Invalid path").into_response();
    };
    *request.uri_mut() = share_uri;

    let response = tokio::select! {
        response = share.router.oneshot(request) => match response {
            Ok(response) => response,
            Err(never) => match never {},
        },
        () = share.cancel.cancelled() => return not_found(),
    };

    let (parts, body) = response.into_parts();
    let body = body
        .into_data_stream()
        .take_until(share.cancel.cancelled_owned());
    Response::from_parts(parts, Body::from_stream(body))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, RwLock};

    use axum::http::header;
    use tokio_util::sync::CancellationToken;

    use super::super::handlers::{build_ftp_router, build_stream_router};
    use super::super::types::ShareState;
    use super::*;

    fn share(name: &str, router: Router) -> Share {
        Share {
            id: name.to_string(),
            name: name.to_string(),
            router,
            cancel: CancellationToken::new(),
        }
    }

    fn state(path: PathBuf) -> ShareState {
        ShareState {
            share_path: path,
            file_hub: None,
        }
    }

    async fn get(router: &Router, uri: &str) -> (StatusCode, String) {
        let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    struct Fixture {
        _temp: tempfile::TempDir,
        shares: ShareList,
        router: Router,
    }

    /// Share A: a folder (FTP) with a.txt, share B: the single file b.txt, a secret next to both.
    fn fixture() -> Fixture {
        let temp = tempfile::tempdir().unwrap();
        let folder_a = temp.path().join("a");
        std::fs::create_dir(&folder_a).unwrap();
        std::fs::write(folder_a.join("a.txt"), "file a").unwrap();
        std::fs::write(temp.path().join("b.txt"), "file b").unwrap();
        std::fs::write(temp.path().join("secret.txt"), "secret").unwrap();

        let shares: ShareList = Arc::new(RwLock::new(vec![
            share("fotos", build_ftp_router(state(folder_a))),
            share(
                "b.txt",
                build_stream_router(state(temp.path().join("b.txt"))),
            ),
        ]));
        let router = build_share_dispatch_router(shares.clone());
        Fixture {
            _temp: temp,
            shares,
            router,
        }
    }

    #[test]
    fn names_are_readable_slugs() {
        let name = |text: &str| base_share_name(Path::new(text), 1);
        assert_eq!(name("/home/Ferienfotos"), "ferienfotos");
        assert_eq!(name("/x/Bericht Q3.pdf"), "bericht-q3.pdf");
        assert_eq!(name("/x/Gr\u{fc}\u{df}e  & K\u{e4}se_2"), "gruesse-kaese-2");
        assert_eq!(name("/x/..hidden.."), "hidden");
        assert_eq!(name("/x/\u{65e5}\u{672c}"), "share");
        assert_eq!(name("/"), "share");
        assert_eq!(
            name(&format!("/x/{}", "a".repeat(80))).len(),
            MAX_NAME_CHARS
        );
        assert_eq!(
            base_share_name(Path::new("/x/a.jpg"), 3),
            "a.jpg-and-2-more"
        );
    }

    #[test]
    fn a_used_name_gets_a_number() {
        let router = Router::new();
        let shares = vec![share("fotos", router.clone()), share("fotos-2", router)];
        assert_eq!(unique_share_name(&shares, "fotos"), "fotos-3");
        assert_eq!(unique_share_name(&shares, "film"), "film");
    }

    #[tokio::test]
    async fn unknown_names_are_not_found() {
        let fixture = fixture();
        for uri in [
            "/",
            "/api/list",
            "/files/a.txt",
            "//",
            "/foto/",
            "/fotos-2/",
            "/Fotos/files/a.txt",
            "/s/fotos/files/a.txt",
            "/fotos/fotos/files/a.txt",
        ] {
            let (status, body) = get(&fixture.router, uri).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
            assert!(!body.contains("file"), "{uri}: {body}");
        }
    }

    #[tokio::test]
    async fn two_shares_serve_their_own_files() {
        let fixture = fixture();
        assert_eq!(
            get(&fixture.router, "/fotos/files/a.txt").await,
            (StatusCode::OK, "file a".to_string())
        );
        assert_eq!(
            get(&fixture.router, "/b.txt/").await,
            (StatusCode::OK, "file b".to_string())
        );
        let (status, listing) = get(&fixture.router, "/fotos/api/list").await;
        assert_eq!(status, StatusCode::OK);
        assert!(listing.contains("a.txt") && !listing.contains("b.txt"));
        // Share B is a single file stream: it has no listing.
        let (status, _) = get(&fixture.router, "/b.txt/api/list").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn share_without_trailing_slash_redirects_into_the_share() {
        let fixture = fixture();
        let request = Request::builder()
            .uri("/fotos")
            .body(Body::empty())
            .unwrap();
        let response = fixture.router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(response.headers()[header::LOCATION], "/fotos/");
    }

    #[tokio::test]
    async fn stopping_one_share_keeps_the_other() {
        let fixture = fixture();
        let removed = remove_share(&fixture.shares, "fotos").unwrap();
        assert_eq!(removed.name, "fotos");

        let (status, _) = get(&fixture.router, "/fotos/files/a.txt").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            get(&fixture.router, "/b.txt/").await,
            (StatusCode::OK, "file b".to_string())
        );
        assert!(remove_share(&fixture.shares, "fotos").is_none());
    }

    #[tokio::test]
    async fn a_share_cannot_leave_its_folder() {
        let fixture = fixture();
        for uri in [
            "/fotos/files/..%2Fsecret.txt",
            "/fotos/files/%2E%2E%2Fsecret.txt",
            "/fotos/files/..%2Fb.txt",
            "/fotos/files/%252e%252e%252fsecret.txt",
            "/fotos/api/list?path=..",
            "/fotos/../b.txt/",
            "/b.txt/files/..%2Fsecret.txt",
        ] {
            let (status, body) = get(&fixture.router, uri).await;
            assert!(status.is_client_error(), "{uri}: {status}");
            assert!(
                !body.contains("secret") && !body.contains("file b"),
                "{uri}: {body}"
            );
        }
    }

    #[tokio::test]
    async fn cancelled_share_ends_its_transfers() {
        let fixture = fixture();
        let share = find_share(&fixture.shares, "b.txt").unwrap();
        share.cancel.cancel();
        let (status, _) = get(&fixture.router, "/b.txt/").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
