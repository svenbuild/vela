// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Router;
use base64::Engine;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use super::types::{Share, ShareList, WRONG_PASSWORD_DELAY};

const NAME_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const NAME_LENGTH: usize = 8;

/// A random link name of 8 lowercase letters and digits that no running share uses. Called
/// under the write lock of the share list, so two new shares cannot get the same name.
pub(super) fn new_share_name(shares: &[Share]) -> Result<String, String> {
    loop {
        let mut name = String::with_capacity(NAME_LENGTH);
        while name.len() < NAME_LENGTH {
            let mut bytes = [0u8; 16];
            getrandom::fill(&mut bytes).map_err(|err| format!("No random link name: {err}"))?;
            // Only bytes below 252 (7 * 36): every character is equally likely.
            for byte in bytes.into_iter().filter(|byte| *byte < 252) {
                if name.len() < NAME_LENGTH {
                    name.push(char::from(NAME_CHARS[usize::from(byte) % NAME_CHARS.len()]));
                }
            }
        }
        if !shares.iter().any(|share| share.name == name) {
            return Ok(name);
        }
    }
}

pub(super) fn password_hash(password: &str) -> [u8; 32] {
    Sha256::digest(password.as_bytes()).into()
}

/// Basic auth: the user name is ignored, the password must match. Compared as hashes in
/// constant time.
fn has_password(headers: &HeaderMap, expected: &[u8; 32]) -> bool {
    let Some(password) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Basic "))
        .and_then(|encoded| {
            base64::engine::general_purpose::STANDARD
                .decode(encoded.trim())
                .ok()
        })
        .and_then(|decoded| String::from_utf8(decoded).ok())
        .and_then(|text| {
            text.split_once(':')
                .map(|(_, password)| password.to_string())
        })
    else {
        return false;
    };
    let given = password_hash(&password);
    given
        .iter()
        .zip(expected)
        .fold(0u8, |difference, (left, right)| difference | (left ^ right))
        == 0
}

/// The realm is the share name: browsers keep one password per realm, so two shares with
/// different passwords do not overwrite each other.
fn unauthorized(name: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(
            header::WWW_AUTHENTICATE,
            format!("Basic realm=\"Vela {name}\", charset=\"UTF-8\""),
        )],
        "Password required",
    )
        .into_response()
}

/// A browser sends `Origin` with every upload; one from another site is refused, so a page
/// elsewhere cannot upload with the password the browser remembers. The own address is the
/// HTTP/2 authority or the `Host` header.
fn is_same_origin(request: &Request, is_https: bool) -> bool {
    let Some(origin) = request.headers().get(header::ORIGIN) else {
        return true;
    };
    let scheme = if is_https { "https" } else { "http" };
    let origin_host = origin
        .to_str()
        .ok()
        .and_then(|origin| origin.split_once("://"))
        .filter(|(origin_scheme, _)| *origin_scheme == scheme)
        .map(|(_, host)| host);
    let own_host = request
        .uri()
        .authority()
        .map(|authority| authority.as_str())
        .or_else(|| {
            request
                .headers()
                .get(header::HOST)
                .and_then(|host| host.to_str().ok())
        });
    origin_host.is_some() && origin_host == own_host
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

#[derive(Clone)]
struct DispatchState {
    shares: ShareList,
    is_https: bool,
}

/// The router of the HTTP or the HTTPS server. Anything outside `/<name>/` is 404, and so is a
/// share that allows only HTTPS on the HTTP server.
pub(super) fn build_share_dispatch_router(shares: ShareList, is_https: bool) -> Router {
    Router::new()
        .fallback(dispatch)
        .with_state(DispatchState { shares, is_https })
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

async fn dispatch(State(state): State<DispatchState>, request: Request) -> Response {
    let (mut response, is_protected) = dispatch_to_share(&state, request).await;
    // Every answer, also redirects and password prompts: pages never tell other sites the
    // secret link, and nothing of a protected share stays in a cache.
    let headers = response.headers_mut();
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if is_protected {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// The answer of the share and whether the share has a password.
async fn dispatch_to_share(state: &DispatchState, mut request: Request) -> (Response, bool) {
    let Some(rest) = request.uri().path().strip_prefix('/') else {
        return (not_found(), false);
    };
    let (name, sub_path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let Some(share) = find_share(&state.shares, name) else {
        return (not_found(), false);
    };
    let sub_path = sub_path.to_string();
    let (https_only, password, wrong_password_gate) = {
        let options = share.options.read().unwrap_or_else(PoisonError::into_inner);
        (
            options.https_only,
            options.password_hash,
            Arc::clone(&options.wrong_password_gate),
        )
    };
    let is_protected = password.is_some();
    // Before the redirect, so the HTTP server does not tell that the share exists.
    // Answered like an unknown name, without the no-store header, so HTTP tells nothing.
    if https_only && !state.is_https {
        return (not_found(), false);
    }
    let is_read = matches!(*request.method(), Method::GET | Method::HEAD);
    if !is_read && !is_same_origin(&request, state.is_https) {
        let refused = (StatusCode::FORBIDDEN, "Not allowed from another site").into_response();
        return (refused, is_protected);
    }
    // Before the password: the browser keeps the password for the folder of the asking URL,
    // which then is `/<name>/` and not the whole server.
    if sub_path.is_empty() {
        let redirect = Redirect::permanent(&share_url_path(&share.name)).into_response();
        return (redirect, is_protected);
    }
    if is_protected {
        if !request.headers().contains_key(header::AUTHORIZATION) {
            return (unauthorized(&share.name), is_protected);
        }
        // Every try passes the gate one after another; a wrong one holds it for a second. So
        // parallel guesses run at one per second, and a right guess behind them waits too.
        let gate = wrong_password_gate.lock().await;
        // Read again: the options may have changed while this try waited.
        let (https_only, expected) = {
            let options = share.options.read().unwrap_or_else(PoisonError::into_inner);
            (options.https_only, options.password_hash)
        };
        if https_only && !state.is_https {
            return (not_found(), false);
        }
        if let Some(expected) = expected {
            if !has_password(request.headers(), &expected) {
                tokio::time::sleep(WRONG_PASSWORD_DELAY).await;
                return (unauthorized(&share.name), is_protected);
            }
        }
        drop(gate);
    }

    let share_uri = match request.uri().query() {
        Some(query) => format!("{sub_path}?{query}"),
        None => sub_path,
    };
    let Ok(share_uri) = share_uri.parse::<Uri>() else {
        let invalid = (StatusCode::BAD_REQUEST, "Invalid path").into_response();
        return (invalid, is_protected);
    };
    *request.uri_mut() = share_uri;

    let response = tokio::select! {
        response = share.router.oneshot(request) => match response {
            Ok(response) => response,
            Err(never) => match never {},
        },
        () = share.cancel.cancelled() => return (not_found(), is_protected),
    };

    let (parts, body) = response.into_parts();
    let body = body
        .into_data_stream()
        .take_until(share.cancel.cancelled_owned());
    (
        Response::from_parts(parts, Body::from_stream(body)),
        is_protected,
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, RwLock};

    use axum::http::header;
    use tokio_util::sync::CancellationToken;

    use super::super::handlers::{build_ftp_router, build_stream_router};
    use super::super::types::{ShareOptions, ShareState};
    use super::*;

    fn share(name: &str, router: Router) -> Share {
        Share {
            id: name.to_string(),
            name: name.to_string(),
            router,
            cancel: CancellationToken::new(),
            options: Default::default(),
        }
    }

    fn state(path: PathBuf) -> ShareState {
        ShareState {
            share_path: path,
            file_hub: None,
            options: Default::default(),
            render_html: false,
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
        image::RgbImage::from_fn(700, 500, |x, y| image::Rgb([x as u8, y as u8, 9]))
            .save(folder_a.join("photo.jpg"))
            .unwrap();
        std::fs::write(temp.path().join("b.txt"), "file b").unwrap();
        std::fs::write(temp.path().join("secret.txt"), "secret").unwrap();

        let shares: ShareList = Arc::new(RwLock::new(vec![
            share("fotos", build_ftp_router(state(folder_a))),
            share(
                "b.txt",
                build_stream_router(state(temp.path().join("b.txt"))),
            ),
        ]));
        let router = build_share_dispatch_router(shares.clone(), false);
        Fixture {
            _temp: temp,
            shares,
            router,
        }
    }

    #[test]
    fn names_are_random_and_unique() {
        let router = Router::new();
        let mut shares: Vec<Share> = Vec::new();
        for _ in 0..200 {
            let name = new_share_name(&shares).unwrap();
            assert_eq!(name.len(), NAME_LENGTH);
            assert!(
                name.bytes().all(|byte| NAME_CHARS.contains(&byte)),
                "{name}"
            );
            assert!(shares.iter().all(|share| share.name != name));
            shares.push(share(&name, router.clone()));
        }
    }

    fn with_options(fixture: &Fixture, name: &str, change: impl FnOnce(&mut ShareOptions)) {
        let share = find_share(&fixture.shares, name).unwrap();
        change(&mut share.options.write().unwrap());
    }

    async fn get_with(router: &Router, uri: &str, password: Option<&str>) -> Response {
        get_tagged(router, uri, password, None).await
    }

    async fn get_tagged(
        router: &Router,
        uri: &str,
        password: Option<&str>,
        tag: Option<&HeaderValue>,
    ) -> Response {
        let mut request = Request::builder().uri(uri);
        if let Some(tag) = tag {
            request = request.header(header::IF_NONE_MATCH, tag);
        }
        if let Some(password) = password {
            let encoded =
                base64::engine::general_purpose::STANDARD.encode(format!("any:{password}"));
            request = request.header(header::AUTHORIZATION, format!("Basic {encoded}"));
        }
        router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_password_protects_the_share_only() {
        let fixture = fixture();
        with_options(&fixture, "fotos", |options| {
            options.password_hash = Some(password_hash("geheim:1"));
        });

        let response = get_with(&fixture.router, "/fotos/files/a.txt", None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()[header::WWW_AUTHENTICATE],
            "Basic realm=\"Vela fotos\", charset=\"UTF-8\""
        );
        let started = tokio::time::Instant::now();
        let wrong = get_with(&fixture.router, "/fotos/files/a.txt", Some("geheim")).await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
        assert!(
            started.elapsed() >= WRONG_PASSWORD_DELAY,
            "a wrong password waits"
        );

        let right = get_with(&fixture.router, "/fotos/files/a.txt", Some("geheim:1")).await;
        assert_eq!(right.status(), StatusCode::OK);
        assert_eq!(right.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(right.headers()[header::REFERRER_POLICY], "no-referrer");

        // The redirect into the share comes before the password, so the browser keeps the
        // password for `/fotos/` only.
        let redirect = get_with(&fixture.router, "/fotos", None).await;
        assert_eq!(redirect.status(), StatusCode::PERMANENT_REDIRECT);
        assert_eq!(redirect.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(redirect.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            get(&fixture.router, "/b.txt/").await,
            (StatusCode::OK, "file b".to_string())
        );
    }

    #[tokio::test]
    async fn uploads_from_another_site_are_refused() {
        let fixture = fixture();
        let post = |origin: Option<&str>| {
            let mut request = Request::builder()
                .method("POST")
                .uri("/fotos/api/upload")
                .header(header::HOST, "192.168.1.5:55000");
            if let Some(origin) = origin {
                request = request.header(header::ORIGIN, origin);
            }
            fixture
                .router
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
        };
        let refused = "Not allowed from another site";
        // HTTP/2 has no Host header; its authority is part of the URI. The scheme counts too.
        let http2 = |origin: &str| {
            let request = Request::builder()
                .method("POST")
                .uri("http://192.168.1.5:55000/fotos/api/upload")
                .header(header::ORIGIN, origin)
                .body(Body::empty())
                .unwrap();
            fixture.router.clone().oneshot(request)
        };
        let (_, text) = read(http2("http://192.168.1.5:55000").await.unwrap()).await;
        assert_ne!(text, refused);
        let (_, text) = read(http2("https://192.168.1.5:55000").await.unwrap()).await;
        assert_eq!(text, refused);
        let (_, text) = read(post(Some("http://evil.example")).await.unwrap()).await;
        assert_eq!(text, refused);
        let (_, text) = read(post(Some("null")).await.unwrap()).await;
        assert_eq!(text, refused);
        // The own page or a client without Origin reaches the upload handler.
        for origin in [Some("http://192.168.1.5:55000"), None] {
            let (_, text) = read(post(origin).await.unwrap()).await;
            assert_ne!(text, refused, "{origin:?}");
        }
    }

    async fn read(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test(start_paused = true)]
    async fn parallel_guesses_wait_one_after_another() {
        let fixture = fixture();
        with_options(&fixture, "fotos", |options| {
            options.password_hash = Some(password_hash("geheim"));
        });
        let started = tokio::time::Instant::now();
        let wrong = get_with(&fixture.router, "/fotos/files/a.txt", Some("falsch"));
        let right = async {
            tokio::task::yield_now().await;
            let response = get_with(&fixture.router, "/fotos/files/a.txt", Some("geheim")).await;
            (response.status(), started.elapsed())
        };

        let (wrong, (status, waited)) = tokio::join!(wrong, right);

        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(status, StatusCode::OK);
        assert!(
            waited >= WRONG_PASSWORD_DELAY,
            "the right guess waited {waited:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_try_that_waited_checks_the_current_password() {
        let fixture = fixture();
        with_options(&fixture, "fotos", |options| {
            options.password_hash = Some(password_hash("alt"));
        });
        let wrong = get_with(&fixture.router, "/fotos/files/a.txt", Some("falsch"));
        let old_password = async {
            tokio::task::yield_now().await;
            let response = get_with(&fixture.router, "/fotos/files/a.txt", Some("alt"));
            tokio::pin!(response);
            // The try waits at the gate; meanwhile the password changes.
            assert!(futures_util::poll!(&mut response).is_pending());
            with_options(&fixture, "fotos", |options| {
                options.password_hash = Some(password_hash("neu"));
            });
            response.await.status()
        };

        let (_, status) = tokio::join!(wrong, old_password);

        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test(start_paused = true)]
    async fn a_try_that_waited_on_http_respects_a_new_https_only() {
        let fixture = fixture();
        with_options(&fixture, "fotos", |options| {
            options.password_hash = Some(password_hash("geheim"));
        });
        let wrong = get_with(&fixture.router, "/fotos/files/a.txt", Some("falsch"));
        let right = async {
            tokio::task::yield_now().await;
            let response = get_with(&fixture.router, "/fotos/files/a.txt", Some("geheim"));
            tokio::pin!(response);
            assert!(futures_util::poll!(&mut response).is_pending());
            with_options(&fixture, "fotos", |options| options.https_only = true);
            response.await.status()
        };

        let (_, status) = tokio::join!(wrong, right);

        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn https_only_shares_are_hidden_on_http() {
        let fixture = fixture();
        with_options(&fixture, "fotos", |options| options.https_only = true);
        with_options(&fixture, "fotos", |options| {
            options.password_hash = Some(password_hash("geheim"));
        });
        for uri in ["/fotos", "/fotos/", "/fotos/files/a.txt"] {
            let hidden = get_with(&fixture.router, uri, None).await;
            let unknown = get_with(&fixture.router, "/nichts/", None).await;
            assert_eq!(hidden.status(), StatusCode::NOT_FOUND, "{uri}");
            assert_eq!(hidden.headers(), unknown.headers(), "{uri}");
        }
        let https = build_share_dispatch_router(fixture.shares.clone(), true);
        let response = get_with(&https, "/fotos/files/a.txt", Some("geheim")).await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    /// What the browser kept is no way into a share that has ended or is protected now.
    #[tokio::test(start_paused = true)]
    async fn a_known_image_is_still_checked() {
        for uri in ["/fotos/files/photo.jpg", "/fotos/files/photo.jpg?preview=1"] {
            check_known_image(uri).await;
        }
    }

    async fn check_known_image(uri: &str) {
        let fixture = fixture();
        let first = get_with(&fixture.router, uri, None).await;
        assert_eq!(first.headers()[header::CACHE_CONTROL], "private, no-cache");
        let tag = first.headers()[header::ETAG].clone();
        let again =
            |password: Option<&'static str>| get_tagged(&fixture.router, uri, password, Some(&tag));
        let same = again(None).await;
        assert_eq!(same.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(same.headers()[header::REFERRER_POLICY], "no-referrer");
        assert!(!same.headers().contains_key(header::CONTENT_LENGTH));

        with_options(&fixture, "fotos", |options| {
            options.password_hash = Some(password_hash("geheim"));
        });
        for (password, status) in [
            (None, StatusCode::UNAUTHORIZED),
            (Some("falsch"), StatusCode::UNAUTHORIZED),
            (Some("geheim"), StatusCode::NOT_MODIFIED),
        ] {
            let response = again(password).await;
            assert_eq!(response.status(), status);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }
        let full = get_with(&fixture.router, uri, Some("geheim")).await;
        assert_eq!(full.status(), StatusCode::OK);
        assert_eq!(full.headers()[header::CACHE_CONTROL], "no-store");

        with_options(&fixture, "fotos", |options| options.https_only = true);
        assert_eq!(again(Some("geheim")).await.status(), StatusCode::NOT_FOUND);
        with_options(&fixture, "fotos", |options| options.https_only = false);

        // A switch to another file keeps the link, not the old folder.
        let folder = std::mem::replace(
            &mut fixture.shares.write().unwrap()[0].router,
            build_stream_router(state(fixture._temp.path().join("b.txt"))),
        );
        assert_eq!(again(Some("geheim")).await.status(), StatusCode::NOT_FOUND);
        fixture.shares.write().unwrap()[0].router = folder;
        assert_eq!(
            again(Some("geheim")).await.status(),
            StatusCode::NOT_MODIFIED
        );

        remove_share(&fixture.shares, "fotos").unwrap();
        assert_eq!(again(Some("geheim")).await.status(), StatusCode::NOT_FOUND);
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
