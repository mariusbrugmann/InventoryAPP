//! Routes. Everything from the phone is untrusted.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::json;

use crate::session::{Pairing, Shared};
use crate::{pages, BridgeEvent};

const MAX_BODY_BYTES: usize = 4096;
const MAX_CODE_CHARS: usize = 256;
const ID_CHARS: std::ops::RangeInclusive<usize> = 8..=64;
/// `wasm-unsafe-eval` and `blob:` are for the camera and the barcode decoder.
const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' blob:; worker-src 'self' blob:; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self' blob:; \
    object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

type Bridge = State<Arc<Shared>>;
type Peer = Extension<SocketAddr>;

pub fn router(shared: Arc<Shared>, request_timeout: Duration) -> Router {
    Router::new()
        .route("/", get(code_form))
        .route("/pair", post(pair))
        .route("/p/{token}", get(add_slash))
        .route("/p/{token}/", get(index))
        .route("/p/{token}/{*path}", get(asset))
        .route("/p/{token}/hello", post(hello))
        .route("/p/{token}/scan", post(scan))
        .fallback(async || gone())
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(axum::middleware::from_fn_with_state(request_timeout, time_limit))
        .layer(axum::middleware::map_response(harden))
        .with_state(shared)
}

async fn harden(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(CSP));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response
}

/// Covers reading the body, which the handlers' extractors wait for.
async fn time_limit(State(limit): State<Duration>, request: Request, next: Next) -> Response {
    tokio::time::timeout(limit, next.run(request)).await.unwrap_or_else(|_| {
        // The rest of the body may never come, so the connection is of no further use.
        (StatusCode::REQUEST_TIMEOUT, [(header::CONNECTION, "close")]).into_response()
    })
}

fn gone() -> Response {
    (StatusCode::NOT_FOUND, Html(pages::GONE)).into_response()
}

async fn code_form(State(shared): Bridge) -> Response {
    if !shared.lock().is_live() {
        return gone();
    }
    let Ok(nonce) = crate::secret::token() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; connect-src 'self'; \
         base-uri 'none'; form-action 'self'; frame-ancestors 'none'"
    );
    ([(header::CONTENT_SECURITY_POLICY, policy)], Html(pages::code_form(&nonce))).into_response()
}

/// Insisting on JSON also stops other web pages posting here without a preflight.
fn read_json<T: DeserializeOwned>(headers: &HeaderMap, body: &Bytes) -> Result<T, StatusCode> {
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !is_json {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    serde_json::from_slice(body).map_err(|_| StatusCode::BAD_REQUEST)
}

fn ok() -> Response {
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct CodeBody {
    code: String,
}

async fn pair(State(shared): Bridge, headers: HeaderMap, body: Bytes) -> Response {
    let CodeBody { code } = match read_json(&headers, &body) {
        Ok(body) => body,
        Err(status) => return status.into_response(),
    };
    let outcome = {
        let mut session = shared.lock();
        if !session.is_live() {
            return gone();
        }
        session.pair(&code)
    };
    match outcome {
        Pairing::Accepted(token) => Json(json!({ "token": token })).into_response(),
        Pairing::Wrong => StatusCode::UNAUTHORIZED.into_response(),
        Pairing::Locked => {
            shared.end();
            gone()
        }
    }
}

async fn add_slash(State(shared): Bridge, Path(token): Path<String>) -> Response {
    if !shared.lock().admits(&token) {
        return gone();
    }
    // The page's relative asset paths need the trailing slash.
    Redirect::permanent(&format!("/p/{token}/")).into_response()
}

async fn index(State(shared): Bridge, Path(token): Path<String>) -> Response {
    serve_asset(&shared, &token, "index.html")
}

async fn asset(State(shared): Bridge, Path((token, path)): Path<(String, String)>) -> Response {
    serve_asset(&shared, &token, &path)
}

fn serve_asset(shared: &Shared, token: &str, path: &str) -> Response {
    if !shared.lock().admits(token) {
        return gone();
    }
    match shared.assets.iter().find(|a| a.path == path) {
        Some(asset) => ([(header::CONTENT_TYPE, asset.mime.clone())], asset.body.clone()).into_response(),
        None => gone(),
    }
}

#[derive(Deserialize)]
struct ScanBody {
    /// Chosen by the phone, once per scan, and repeated when it resends.
    id: String,
    code: String,
}

#[derive(Deserialize)]
struct HelloBody {
    name: String,
}

async fn hello(
    State(shared): Bridge,
    Path(token): Path<String>,
    Extension(peer): Peer,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !shared.lock().admits(&token) {
        return gone();
    }
    let HelloBody { name } = match read_json(&headers, &body) {
        Ok(body) => body,
        Err(status) => return status.into_response(),
    };
    let snapshot = {
        let mut session = shared.lock();
        session.join(peer.ip(), &name);
        session.snapshot()
    };
    shared.emit(BridgeEvent::Session(Some(snapshot)));
    ok()
}

async fn scan(
    State(shared): Bridge,
    Path(token): Path<String>,
    Extension(peer): Peer,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !shared.lock().admits(&token) {
        return gone();
    }
    let ScanBody { id, code } = match read_json(&headers, &body) {
        Ok(body) => body,
        Err(status) => return status.into_response(),
    };
    let well_formed_id =
        ID_CHARS.contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let code = code.trim();
    if !well_formed_id
        || code.is_empty()
        || code.chars().count() > MAX_CODE_CHARS
        || code.chars().any(char::is_control)
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let (scan, snapshot) = {
        let mut session = shared.lock();
        let scan = session.scan(peer.ip(), &id, code);
        (scan, session.snapshot())
    };
    // The expiry moved, so the computer's countdown has to hear about it.
    shared.emit(BridgeEvent::Session(Some(snapshot)));
    if let Some(scan) = scan {
        shared.emit(BridgeEvent::Scan(scan));
    }
    ok()
}
