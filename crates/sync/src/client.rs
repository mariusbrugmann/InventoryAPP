use crate::address;
use inv_core::sync::*;
use inv_core::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::time::{Duration, Instant};
use ureq::http::{Response, StatusCode};
use ureq::{Agent, Body};

const SERVICE: &str = "inventory-sync";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// For requests with small answers.
const SHORT: Limits = Limits { idle: Duration::from_secs(10), total: Duration::from_secs(20) };
/// For events: a slow line may take its time, a silent one may not.
const TRANSFER: Limits = Limits { idle: Duration::from_secs(45), total: Duration::from_secs(15 * 60) };
/// The operations of protocol version 1. Another one is from a newer app.
const KNOWN_OPS: [&str; 5] = ["item_fields", "stock_delta", "receipt_issued", "receipt_voided", "store_fields"];
const MAX_REPLY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Limits {
    /// Without a single byte moving, which includes the wait for the first one.
    idle: Duration,
    total: Duration,
}

/// Part of the server's log.
pub struct Page {
    pub events: Vec<SyncEvent>,
    pub cursor: i64,
    pub has_more: bool,
    /// Set when an event needs a newer app. `events` then ends before it and `cursor` has
    /// not moved, so nothing is lost once the app is updated.
    pub problem: Option<ApiError>,
}

pub struct Client {
    short: Agent,
    transfer: Agent,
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
        Ok(Client { short: agent(SHORT, address.is_private), transfer: agent(TRANSFER, address.is_private), args: ServerArgs { url: address.url, token } })
    }

    /// The address and token in the form to keep.
    pub fn args(&self) -> &ServerArgs {
        &self.args
    }

    pub fn info(&self) -> ApiResult<ServerInfo> {
        self.check_version()?;
        let started = Instant::now();
        let store: StoreReply = self.get(&self.short, "/v1/store")?;
        let latency_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        Ok(ServerInfo { url: self.args.url.clone(), store_name: store.store_name, latency_ms })
    }

    pub fn check_version(&self) -> ApiResult<()> {
        let health: HealthResponse = read(self.short.get(self.url("/v1/health")).call())?;
        if health.service != SERVICE {
            return Err(not_our_server());
        }
        match health.protocol.cmp(&PROTOCOL_VERSION) {
            Ordering::Equal => Ok(()),
            Ordering::Greater => Err(app_too_old()),
            Ordering::Less => {
                Err(ApiError::new(ErrorKind::Conflict, "The server is older than this app. Update the server, then sync again."))
            }
        }
    }

    pub fn register(&self, request: &RegisterRequest) -> ApiResult<RegisterResponse> {
        self.post(&self.short, "/v1/devices", request)
    }

    pub fn push(&self, events: Vec<SyncEvent>) -> ApiResult<PushResponse> {
        self.post(&self.transfer, "/v1/events", &PushRequest { events })
    }

    /// Damaged events are left out, and the cursor still moves past them.
    pub fn pull(&self, after: i64, limit: usize) -> ApiResult<Page> {
        let raw: RawPage = self.get(&self.transfer, &format!("/v1/events?after={after}&limit={limit}"))?;
        if raw.has_more && raw.cursor <= after {
            return Err(ApiError::internal("The server keeps sending the same data. Restart it, then sync again."));
        }
        let mut page = Page { events: Vec::new(), cursor: raw.cursor, has_more: raw.has_more, problem: None };
        for event in raw.events {
            if is_from_newer_app(&event) {
                return Ok(Page { cursor: after, problem: Some(app_too_old()), ..page });
            }
            page.events.extend(serde_json::from_value::<SyncEvent>(event));
        }
        Ok(page)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.args.url)
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.args.token)
    }

    fn get<T: DeserializeOwned>(&self, agent: &Agent, path: &str) -> ApiResult<T> {
        read(agent.get(self.url(path)).header("authorization", self.bearer()).call())
    }

    fn post<T: DeserializeOwned>(&self, agent: &Agent, path: &str, body: &impl Serialize) -> ApiResult<T> {
        read(agent.post(self.url(path)).header("authorization", self.bearer()).send_json(body))
    }
}

fn agent(limits: Limits, is_private: bool) -> Agent {
    let mut config = Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_resolve(Some(CONNECT_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_per_read(Some(limits.idle))
        .timeout_per_write(Some(limits.idle))
        .timeout_global(Some(limits.total));
    if is_private {
        // An office proxy cannot reach a PC in the back room.
        config = config.proxy(None);
    }
    config.build().into()
}

fn is_from_newer_app(event: &Value) -> bool {
    event.pointer("/op/type").and_then(Value::as_str).is_some_and(|kind| !KNOWN_OPS.contains(&kind))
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

fn app_too_old() -> ApiError {
    ApiError::new(ErrorKind::Conflict, "Another register or the server uses a newer version. Update the app, then sync again.")
}

fn wrong_token() -> ApiError {
    ApiError::invalid("token", "The server did not accept the token. Copy it from the server again.")
}

fn not_our_server() -> ApiError {
    ApiError::invalid("url", "Something answered at that address, but it is not an inventory server. Check the address.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};

    /// Sends `body` one byte per `pause`, or stops half-way when `stalls`.
    fn slow_server(pause: Duration, stalls: bool) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let _ = client.read(&mut [0; 4096]);
            let body = r#"{"service":"x","protocol":1}"#;
            let _ = write!(client, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len());
            for (n, byte) in body.bytes().enumerate() {
                if stalls && n == body.len() / 2 {
                    std::thread::sleep(Duration::from_secs(60));
                }
                std::thread::sleep(pause);
                let _ = client.write_all(&[byte]);
            }
        });
        url
    }

    fn fetch(url: String, idle: u64, total: u64) -> ApiResult<HealthResponse> {
        let limits = Limits { idle: Duration::from_millis(idle), total: Duration::from_millis(total) };
        read(agent(limits, true).get(url).call())
    }

    #[test]
    fn a_slow_transfer_is_allowed_and_a_silent_one_is_not() {
        let pause = Duration::from_millis(30);
        assert!(fetch(slow_server(pause, false), 500, 20_000).is_ok(), "about 0.85 s in all, never 0.5 s of silence");
        assert_eq!(fetch(slow_server(pause, true), 500, 20_000).unwrap_err().kind, ErrorKind::Network);
        assert_eq!(fetch(slow_server(pause, false), 500, 300).unwrap_err().kind, ErrorKind::Network, "the overall cap");
    }

    #[test]
    fn every_operation_of_this_version_is_known() {
        let known = |op: SyncOp| !is_from_newer_app(&json!({ "op": op }));
        let receipt = Receipt {
            id: String::new(),
            number: String::new(),
            register_code: String::new(),
            seq: 1,
            issued_at: 0,
            lines: vec![],
            taxes: vec![],
            total_minor: 0,
            currency: Currency::preset("DKK").unwrap(),
            payment: PaymentMethod::Cash,
            note: None,
            voided_at: None,
        };
        assert!(known(SyncOp::ItemFields { item_id: String::new(), fields: Default::default() }));
        assert!(known(SyncOp::StoreFields { fields: Default::default() }));
        assert!(known(SyncOp::ReceiptVoided { receipt_id: String::new(), at: 0 }));
        assert!(known(SyncOp::ReceiptIssued { receipt }));
        let (movement_id, item_id) = (String::new(), String::new());
        let reason = StockReason::Manual;
        assert!(known(SyncOp::StockDelta { movement_id, item_id, delta: 1, reason, note: None, receipt_id: None, at: 0 }));
        assert!(is_from_newer_app(&json!({ "op": { "type": "loyalty_points" } })));
        assert!(!is_from_newer_app(&json!({ "op": {} })), "damaged, not new");
    }
}
