use crate::log::{Error, EventLog, RawPull, RawPush, StoreInfo};
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use inv_core::sync::{HealthResponse, PushResponse, RegisterRequest, RegisterResponse, PROTOCOL_VERSION};
use serde::Deserialize;
use std::future::Future;
use std::sync::Arc;
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

/// How a client recognises this server among everything else that answers HTTP.
pub const SERVICE: &str = "inventory-sync";

/// Room for a full batch whose template carries a logo.
const MAX_BODY: usize = 16 * 1024 * 1024;
const DEFAULT_PAGE: i64 = 500;

type Log = State<Arc<EventLog>>;
type Reply<T> = Result<Json<T>, Failure>;

/// Runs until `shutdown` resolves, then finishes the requests in progress.
pub async fn serve(
    listener: TcpListener,
    log: Arc<EventLog>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router(log)).with_graceful_shutdown(shutdown).await
}

fn router(log: Arc<EventLog>) -> Router {
    Router::new()
        .route("/v1/store", get(store))
        .route("/v1/devices", post(register))
        .route("/v1/events", get(pull).post(push))
        .route_layer(middleware::from_fn_with_state(log.clone(), require_token))
        .route("/v1/health", get(health))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(log)
}

async fn require_token(State(log): Log, request: Request, next: Next) -> Response {
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .map(|v| v.as_bytes())
        .and_then(|v| v.split_at_checked(7))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case(b"bearer "))
        .map_or(&b""[..], |(_, token)| token);
    if bool::from(given.ct_eq(log.token().as_bytes())) {
        next.run(request).await
    } else {
        (StatusCode::UNAUTHORIZED, "wrong token").into_response()
    }
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { service: SERVICE.into(), protocol: PROTOCOL_VERSION })
}

async fn store(State(log): Log) -> Reply<StoreInfo> {
    blocking(log, |log| log.store_info()).await
}

async fn register(State(log): Log, Json(request): Json<RegisterRequest>) -> Reply<RegisterResponse> {
    if request.device_id.trim().is_empty() {
        return Err(Failure(StatusCode::UNPROCESSABLE_ENTITY));
    }
    blocking(log, move |log| log.register(&request)).await
}

async fn push(State(log): Log, Json(request): Json<RawPush>) -> Reply<PushResponse> {
    blocking(log, move |log| log.push(&request.events)).await
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    after: i64,
    limit: Option<i64>,
}

async fn pull(State(log): Log, Query(page): Query<Page>) -> Reply<RawPull> {
    blocking(log, move |log| log.pull(page.after, page.limit.unwrap_or(DEFAULT_PAGE))).await
}

struct Failure(StatusCode);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

/// SQLite blocks, so it stays off the async threads.
async fn blocking<T: Send + 'static>(
    log: Arc<EventLog>,
    work: impl FnOnce(&EventLog) -> Result<T, Error> + Send + 'static,
) -> Reply<T> {
    match tokio::task::spawn_blocking(move || work(&log)).await {
        Ok(Ok(value)) => Ok(Json(value)),
        Ok(Err(e)) => {
            eprintln!("request failed: {e}");
            Err(Failure(StatusCode::INTERNAL_SERVER_ERROR))
        }
        Err(e) => {
            eprintln!("request failed: {e}");
            Err(Failure(StatusCode::INTERNAL_SERVER_ERROR))
        }
    }
}
