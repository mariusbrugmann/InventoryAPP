//! Development only. Serves `ui/dist` and the real backend on 127.0.0.1 so the UI can be
//! driven by a browser and by Playwright. Never shipped.
//!
//!   cargo run -p inv-devhost -- [data-dir] [port]

use axum::{
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post},
    Json, Router,
};
use inv_app_api::{dispatch, Asset, Config, Host, Lookup, Service};
use inv_core::*;
use std::{convert::Infallible, path::PathBuf, sync::Arc};
use tokio::sync::broadcast;
use tokio_stream::{wrappers::BroadcastStream, Stream, StreamExt};

struct DevHost {
    events: broadcast::Sender<AppEvent>,
    data_dir: PathBuf,
}

impl Host for DevHost {
    fn system_theme(&self) -> SystemTheme {
        SystemTheme {
            accent: Some(std::env::var("DEV_ACCENT").unwrap_or_else(|_| "#0078d4".into())),
            dark: std::env::var("DEV_DARK").is_ok(),
        }
    }
    fn theme_preference_changed(&self, _: ThemePreference) {}
    fn pick_save_path(&self, name: &str) -> Option<PathBuf> {
        Some(self.data_dir.join(name))
    }
    fn pick_backup(&self) -> Option<PathBuf> {
        let mut found: Vec<_> = std::fs::read_dir(&self.data_dir).ok()?.flatten().map(|e| e.path()).collect();
        found.retain(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("inventory-backup")));
        found.pop()
    }
    fn emit(&self, event: AppEvent) {
        let _ = self.events.send(event);
    }
}

#[derive(Clone)]
struct App {
    service: Arc<Service>,
    events: broadcast::Sender<AppEvent>,
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let data_dir = PathBuf::from(args.next().unwrap_or_else(|| "target/devdata".into()));
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(4790);
    let ui = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
    let (events, _) = broadcast::channel(256);
    let host = Arc::new(DevHost { events: events.clone(), data_dir: data_dir.clone() });
    let config = Config { data_dir, phone_page: read_assets(&ui.join("dist-phone")), lookup: Lookup::online() };
    let service = Arc::new(Service::open(config, host).expect("open service"));

    let app = Router::new()
        .route("/ipc/{name}", post(ipc))
        .route("/events", get(stream))
        .fallback_service(tower_http::services::ServeDir::new(ui.join("dist")))
        .with_state(App { service, events });
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.expect("bind");
    println!("http://127.0.0.1:{port}");
    axum::serve(listener, app).await.expect("serve");
}

async fn ipc(
    State(app): State<App>,
    UrlPath(name): UrlPath<String>,
    Json(args): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, (StatusCode, Json<ApiError>)> {
    tokio::task::spawn_blocking(move || dispatch(app.service.as_ref(), &name, args))
        .await
        .unwrap_or_else(|e| Err(ApiError::internal(e.to_string())))
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(e)))
}

async fn stream(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let events = BroadcastStream::new(app.events.subscribe())
        .filter_map(Result::ok)
        .filter_map(|e| Event::default().json_data(e).ok())
        .map(Ok);
    Sse::new(events).keep_alive(KeepAlive::default())
}

fn read_assets(dir: &std::path::Path) -> Vec<Asset> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let (Ok(rel), Ok(body)) = (path.strip_prefix(dir), std::fs::read(&path)) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                out.push(Asset { mime: inv_app_api::mime(&rel).into(), path: rel, body: body.into() });
            }
        }
    }
    out
}
