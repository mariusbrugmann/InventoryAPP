use crate::address;
use inv_core::sync::*;
use inv_core::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};
use ureq::http::{Response, StatusCode};
use ureq::{Agent, Body};

const SERVICE: &str = "inventory-sync";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REPLY_BYTES: u64 = 64 * 1024 * 1024;

pub struct Client {
    agent: Agent,
    args: ServerArgs,
}

#[derive(Deserialize)]
struct StoreReply {
    store_name: Option<String>,
}

/// `PullResponse` before its events are read, so one unreadable event costs only itself.
#[derive(Deserialize)]
struct RawPage {
    events: Vec<Value>,
    cursor: i64,
    has_more: bool,
}

impl Client {
    pub fn new(args: &ServerArgs) -> ApiResult<Client> {
        let address = address::parse(&args.url)?;
        let token = args.token.trim().to_owned();
        if token.is_empty() {
            return Err(ApiError::invalid("token", "Enter the access token. The server prints it when it starts."));
        }
        if !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(wrong_token());
        }
        let mut config = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(TOTAL_TIMEOUT));
        if address.is_private {
            // An office proxy cannot reach a PC in the back room.
            config = config.proxy(None);
        }
        Ok(Client { agent: config.build().into(), args: ServerArgs { url: address.url, token } })
    }

    /// The address and token in the form to keep.
    pub fn args(&self) -> &ServerArgs {
        &self.args
    }

    pub fn info(&self) -> ApiResult<ServerInfo> {
        let health: HealthResponse = read(self.agent.get(self.url("/v1/health")).call())?;
        if health.service != SERVICE {
            return Err(not_our_server());
        }
        if health.protocol != PROTOCOL_VERSION {
            let message = "The server and this app are different versions. Update both, then try again.";
            return Err(ApiError::new(ErrorKind::Conflict, message));
        }
        let started = Instant::now();
        let store: StoreReply = self.get("/v1/store")?;
        let latency_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        Ok(ServerInfo { url: self.args.url.clone(), store_name: store.store_name, latency_ms })
    }

    pub fn register(&self, request: &RegisterRequest) -> ApiResult<RegisterResponse> {
        self.post("/v1/devices", request)
    }

    pub fn push(&self, events: Vec<SyncEvent>) -> ApiResult<PushResponse> {
        self.post("/v1/events", &PushRequest { events })
    }

    /// Events this version cannot read are left out; the cursor still moves past them.
    pub fn pull(&self, after: i64, limit: usize) -> ApiResult<PullResponse> {
        let page: RawPage = self.get(&format!("/v1/events?after={after}&limit={limit}"))?;
        let events = page.events.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect();
        Ok(PullResponse { events, cursor: page.cursor, has_more: page.has_more })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.args.url)
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.args.token)
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        read(self.agent.get(self.url(path)).header("authorization", self.bearer()).call())
    }

    fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> ApiResult<T> {
        read(self.agent.post(self.url(path)).header("authorization", self.bearer()).send_json(body))
    }
}

fn read<T: DeserializeOwned>(reply: Result<Response<Body>, ureq::Error>) -> ApiResult<T> {
    let mut reply = reply.map_err(explain)?;
    match reply.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(wrong_token()),
        StatusCode::PAYLOAD_TOO_LARGE => {
            return Err(ApiError::internal("A change is too large for the server. Use a smaller logo on the receipt."))
        }
        status if status.is_server_error() => {
            return Err(offline("The server has a problem right now. Your changes are safe here and will be sent later."))
        }
        _ => return Err(not_our_server()),
    }
    let body = reply.body_mut().with_config().limit(MAX_REPLY_BYTES).read_to_vec().map_err(explain)?;
    serde_json::from_slice(&body).map_err(|_| not_our_server())
}

fn explain(e: ureq::Error) -> ApiError {
    use ureq::Error as E;
    match e {
        E::Tls(_) | E::Rustls(_) | E::Pem(_) => {
            ApiError::invalid("url", format!("The server's security certificate could not be trusted. Details: {e}"))
        }
        // rustls reports a bad certificate through the socket.
        E::Io(io) if io.kind() == std::io::ErrorKind::InvalidData => {
            ApiError::invalid("url", format!("A secure connection to the server could not be made. Details: {io}"))
        }
        E::BadUri(_) | E::Http(_) | E::Protocol(_) => not_our_server(),
        E::HostNotFound => offline("The server was not found. Check the address and the internet connection."),
        E::Timeout(_) => offline("The server did not answer in time. Check that it is running and try again."),
        _ => offline("The server cannot be reached. Check that it is running and that this PC is online."),
    }
}

fn offline(message: &str) -> ApiError {
    ApiError::new(ErrorKind::Network, message)
}

fn wrong_token() -> ApiError {
    ApiError::invalid("token", "The server did not accept the token. Copy it from the server again.")
}

fn not_our_server() -> ApiError {
    ApiError::invalid("url", "Something answered at that address, but it is not an inventory server. Check the address.")
}
