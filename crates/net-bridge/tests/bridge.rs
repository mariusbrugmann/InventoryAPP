//! A real server on loopback, spoken to by an HTTPS client that trusts its certificate.

use std::borrow::Cow;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use inv_core::{PhoneSession, ScanSource};
use inv_net_bridge::{Asset, BridgeEvent, BridgeOptions, PhoneBridge};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde_json::{json, Value};
use tempfile::TempDir;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

type Events = Arc<Mutex<Vec<BridgeEvent>>>;

struct Fixture {
    bridge: PhoneBridge,
    events: Events,
    agent: ureq::Agent,
    origin: String,
    token: String,
    dir: TempDir,
}

fn assets() -> Vec<Asset> {
    let asset = |path: &str, mime: &str, body: &'static str| Asset {
        path: path.into(),
        mime: mime.into(),
        body: Cow::Borrowed(body.as_bytes()),
    };
    vec![
        asset("index.html", "text/html; charset=utf-8", "<p>scanner page</p>"),
        asset("scan.js", "text/javascript", "scan()"),
    ]
}

fn start_in(dir: &TempDir, options: BridgeOptions) -> (PhoneBridge, Events) {
    let events = Events::default();
    let sink = events.clone();
    let on_event = Arc::new(move |e| sink.lock().unwrap().push(e));
    (PhoneBridge::start_with(dir.path(), assets(), on_event, options).unwrap(), events)
}

fn options() -> BridgeOptions {
    BridgeOptions { preferred_port: 0, ..BridgeOptions::default() }
}

fn port_of(session: &PhoneSession) -> u16 {
    session.url.split('/').nth(2).unwrap().rsplit(':').next().unwrap().parse().unwrap()
}

fn client(cert_pem: &str) -> ureq::Agent {
    let cert = Certificate::from_pem(cert_pem.as_bytes()).unwrap();
    let tls = TlsConfig::builder().root_certs(RootCerts::new_with_certs(&[cert])).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into()
}

fn fixture_with(options: BridgeOptions) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let (bridge, events) = start_in(&dir, options);
    let session = bridge.session();
    let token = session.url.trim_end_matches('/').rsplit('/').next().unwrap().to_owned();
    let origin = format!("https://127.0.0.1:{}", port_of(&session));
    let agent = client(bridge.cert_pem());
    Fixture { bridge, events, agent, origin, token, dir }
}

fn fixture() -> Fixture {
    fixture_with(options())
}

impl Fixture {
    fn get(&self, path: &str) -> ureq::http::Response<ureq::Body> {
        self.agent.get(format!("{}{path}", self.origin)).call().unwrap()
    }
    fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.post_raw(path, "application/json", &body.to_string())
    }
    fn post_raw(&self, path: &str, content_type: &str, body: &str) -> (u16, Value) {
        let url = format!("{}{path}", self.origin);
        let mut response = self.agent.post(url).header("content-type", content_type).send(body).unwrap();
        let text = response.body_mut().read_to_string().unwrap();
        (response.status().as_u16(), serde_json::from_str(&text).unwrap_or(Value::Null))
    }
    fn route(&self, tail: &str) -> String {
        format!("/p/{}/{tail}", self.token)
    }
    /// A new scan, with an id no other scan has.
    fn scan(&self, code: &str) -> (u16, Value) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        self.scan_as(&format!("scan-{:08}", NEXT.fetch_add(1, Ordering::Relaxed)), code)
    }
    fn scan_as(&self, id: &str, code: &str) -> (u16, Value) {
        self.post(&self.route("scan"), &json!({ "id": id, "code": code, "format": "ean_13" }))
    }
    fn scanned(&self) -> Vec<String> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter_map(|e| match e {
                BridgeEvent::Scan(s) => Some(s.code.clone()),
                _ => None,
            })
            .collect()
    }
    fn ended(&self) -> usize {
        self.events.lock().unwrap().iter().filter(|e| matches!(e, BridgeEvent::Session(None))).count()
    }
}

fn header(response: &ureq::http::Response<ureq::Body>, name: &str) -> String {
    response.headers().get(name).map_or(String::new(), |v| v.to_str().unwrap().to_owned())
}

fn text(mut response: ureq::http::Response<ureq::Body>) -> String {
    response.body_mut().read_to_string().unwrap()
}

#[test]
fn session_offers_a_url_a_qr_code_and_a_typed_code() {
    let f = fixture();
    let session = f.bridge.session();
    assert!(session.url.starts_with("https://") && session.url.ends_with(&format!("/p/{}/", f.token)));
    assert!(f.token.len() >= 32);
    assert!(session.code.len() == 6 && session.code.bytes().all(|b| b.is_ascii_digit()));
    assert!(session.qr_svg.starts_with("<svg ") && session.qr_svg.contains("viewBox=\"0 0 "));
    assert!(session.qr_svg.contains("fill=\"currentColor\""));
    assert!(session.expires_at > inv_core::now_ms() + 9 * 60_000);
    assert!(session.phones.is_empty());
}

#[test]
fn serves_the_page_and_assets_with_strict_headers() {
    let f = fixture();
    let page = f.get(&f.route(""));
    assert_eq!(page.status(), 200);
    let csp = header(&page, "content-security-policy");
    assert!(
        csp.contains("default-src 'self'") && csp.contains("'wasm-unsafe-eval'") && csp.contains("blob:")
    );
    assert_eq!(header(&page, "cache-control"), "no-store");
    assert_eq!(header(&page, "x-content-type-options"), "nosniff");
    assert_eq!(header(&page, "referrer-policy"), "no-referrer");
    assert_eq!(text(page), "<p>scanner page</p>");
    let script = f.get(&f.route("scan.js"));
    assert_eq!(header(&script, "content-type"), "text/javascript");
    let bare = f.get(&format!("/p/{}", f.token));
    assert_eq!(header(&bare, "location"), f.route(""));
    assert_eq!(f.get(&f.route("missing.js")).status(), 404);
}

#[test]
fn a_wrong_token_gets_a_plain_not_found_page() {
    let f = fixture();
    let response = f.get("/p/00000000000000000000000000000000/");
    assert_eq!(response.status(), 404);
    assert!(text(response).contains("Scan the code on the computer again"));
    let (status, _) = f.post("/p/nope/scan", &json!({ "code": "1" }));
    assert_eq!(status, 404);
    assert!(f.scanned().is_empty());
}

#[test]
fn a_phone_joins_and_its_scans_arrive_under_its_name() {
    let f = fixture();
    let before = f.bridge.session().expires_at;
    assert_eq!(
        f.post(&f.route("hello"), &json!({ "name": "  Kari's\u{202e}\n phone " })),
        (200, json!({ "ok": true }))
    );
    assert_eq!(f.bridge.session().phones, ["Kari's phone"]);
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(f.scan(" 4006381333931 "), (200, json!({ "ok": true })));
    assert!(f.bridge.session().expires_at > before);
    let events = f.events.lock().unwrap();
    let scan = events
        .iter()
        .find_map(|e| match e {
            BridgeEvent::Scan(s) => Some(s),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        (scan.code.as_str(), scan.device.as_str(), scan.source),
        ("4006381333931", "Kari's phone", ScanSource::Phone)
    );
    assert!(events
        .iter()
        .any(|e| matches!(e, BridgeEvent::Session(Some(s)) if s.phones == ["Kari's phone"])));
}

#[test]
fn identical_products_sent_back_to_back_both_count() {
    let f = fixture();
    for id in ["3f1c9a70-0001", "3f1c9a70-0002"] {
        assert_eq!(f.scan_as(id, "111"), (200, json!({ "ok": true })));
    }
    assert_eq!(f.scanned(), ["111", "111"]);
}

#[test]
fn a_resend_after_a_lost_reply_counts_once_however_late() {
    let f = fixture();
    assert_eq!(f.scan_as("3f1c9a70-0001", "111").0, 200);
    std::thread::sleep(Duration::from_millis(1600));
    assert_eq!(f.scan_as("3f1c9a70-0001", "111"), (200, json!({ "ok": true })));
    assert_eq!(f.scanned(), ["111"]);
}

#[test]
fn a_scan_needs_a_well_formed_id() {
    let f = fixture();
    let scan = f.route("scan");
    assert_eq!(f.post(&scan, &json!({ "code": "111" })).0, 400);
    for id in [
        String::new(),
        "a".repeat(7),
        "a".repeat(65),
        "abcd_efgh".into(),
        "abcd efgh".into(),
        "ab\u{e9}defgh".into(),
    ] {
        assert_eq!(f.scan_as(&id, "111").0, 400, "{id:?}");
    }
    assert!(f.scanned().is_empty());
    for id in ["a".repeat(8), "Z-9".repeat(21) + "x"] {
        assert_eq!(f.scan_as(&id, "111").0, 200, "{id:?}");
    }
    assert_eq!(f.scanned().len(), 2);
}

#[test]
fn a_rejected_scan_does_not_use_up_its_id() {
    let f = fixture();
    assert_eq!(f.scan_as("3f1c9a70-0001", "a\u{0}b").0, 400);
    assert_eq!(f.scan_as("3f1c9a70-0001", "111").0, 200);
    assert_eq!(f.scanned(), ["111"]);
}

/// Long enough for a loopback exchange, short enough to watch run out.
const SHORT: Duration = Duration::from_millis(500);
/// How long a test waits for the bridge to hang up before calling it stuck.
const PATIENCE: Duration = Duration::from_secs(4);

fn impatient_fixture() -> Fixture {
    fixture_with(BridgeOptions { request_timeout: SHORT, ..options() })
}

impl Fixture {
    fn tcp(&self) -> TcpStream {
        let stream = TcpStream::connect(self.origin.trim_start_matches("https://")).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream
    }

    /// A TLS connection to write whatever we like into.
    fn raw(&self) -> StreamOwned<ClientConnection, TcpStream> {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from_pem_slice(self.bridge.cert_pem().as_bytes()).unwrap()).unwrap();
        let config = ClientConfig::builder_with_provider(Arc::new(ring_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = ServerName::try_from("127.0.0.1").unwrap();
        StreamOwned::new(ClientConnection::new(Arc::new(config), name).unwrap(), self.tcp())
    }
}

#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Everything sent until the other end hangs up; panics if it never does.
fn until_hung_up(mut stream: impl Read) -> String {
    let started = Instant::now();
    let mut received = Vec::new();
    if let Err(error) = stream.read_to_end(&mut received) {
        assert!(
            !matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
            "still connected: {error}"
        );
    }
    assert!(started.elapsed() < PATIENCE);
    String::from_utf8_lossy(&received).into_owned()
}

#[test]
fn a_stalled_body_is_cut_off() {
    let f = impatient_fixture();
    let mut stream = f.raw();
    write!(
        stream,
        "POST {} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{{",
        f.route("scan")
    )
    .unwrap();
    assert!(until_hung_up(stream).starts_with("HTTP/1.1 408"));
}

#[test]
fn an_idle_keep_alive_connection_is_closed() {
    let f = impatient_fixture();
    let mut stream = f.raw();
    write!(stream, "GET {} HTTP/1.1\r\nHost: x\r\n\r\n", f.route("")).unwrap();
    assert!(until_hung_up(stream).starts_with("HTTP/1.1 200"));
}

#[test]
fn one_device_cannot_take_every_slot_and_slots_come_back() {
    let f = impatient_fixture();
    let held: Vec<TcpStream> = (0..8).map(|_| f.tcp()).collect();
    let started = Instant::now();
    until_hung_up(f.tcp());
    assert!(started.elapsed() < SHORT, "the ninth connection should be refused at once");
    for stream in held {
        until_hung_up(stream);
    }
    assert_eq!(f.get(&f.route("")).status(), 200);
}

#[test]
fn rejects_bodies_that_are_oversized_not_json_or_not_a_code() {
    let f = fixture();
    let scan = f.route("scan");
    assert_eq!(f.post(&scan, &json!({ "code": "1".repeat(10_000) })).0, 413);
    assert_eq!(f.post_raw(&scan, "text/plain", r#"{"code":"1"}"#).0, 415);
    assert_eq!(f.post_raw(&scan, "application/json", "{").0, 400);
    for code in [String::new(), "a\u{0}b".into(), "1".repeat(257)] {
        assert_eq!(f.post(&scan, &json!({ "code": code })).0, 400);
    }
    assert!(f.scanned().is_empty());
}

#[test]
fn the_typed_code_leads_to_the_token() {
    let f = fixture();
    let form = f.get("/");
    let csp = header(&form, "content-security-policy");
    let nonce = csp.split("'nonce-").nth(1).unwrap().split('\'').next().unwrap().to_owned();
    let html = text(form);
    assert!(html.contains(&format!("<script nonce=\"{nonce}\">")));
    let code = f.bridge.session().code;
    assert_eq!(f.post("/pair", &json!({ "code": code })), (200, json!({ "token": f.token })));
}

#[test]
fn five_wrong_codes_end_the_session() {
    let f = fixture();
    let code = f.bridge.session().code;
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for _ in 0..4 {
        assert_eq!(f.post("/pair", &json!({ "code": wrong })).0, 401);
    }
    assert_eq!(f.ended(), 0);
    assert_eq!(f.post("/pair", &json!({ "code": wrong })).0, 404);
    assert_eq!(f.post("/pair", &json!({ "code": code })).0, 404);
    assert_eq!(f.get(&f.route("")).status(), 404);
    assert_eq!(f.ended(), 1);
    assert!(f.bridge.session().expires_at <= inv_core::now_ms(), "a dead session must not look current");
}

#[test]
fn an_unused_session_expires() {
    let f = fixture_with(BridgeOptions { lifetime: Duration::from_millis(300), ..options() });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(f.ended(), 1);
    assert_eq!(f.get(&f.route("")).status(), 404);
    assert_eq!(f.scan("111").0, 404);
}

#[test]
fn scanning_keeps_a_session_alive() {
    let f = fixture_with(BridgeOptions { lifetime: Duration::from_millis(600), ..options() });
    for code in ["1", "2", "3"] {
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(f.scan(code).0, 200);
    }
    assert_eq!(f.ended(), 0);
}

#[test]
fn stop_frees_the_port_and_may_be_repeated() {
    let f = fixture();
    let port = port_of(&f.bridge.session());
    assert_eq!(f.get(&f.route("")).status(), 200);
    f.bridge.stop();
    f.bridge.stop();
    TcpListener::bind(("0.0.0.0", port)).expect("port still held");
    assert_eq!(f.ended(), 1);
}

#[test]
fn the_certificate_is_reused_on_the_next_start() {
    let f = fixture();
    let first = f.bridge.cert_pem().to_owned();
    drop(f.bridge);
    let (again, _) = start_in(&f.dir, options());
    assert_eq!(again.cert_pem(), first);
}

#[test]
fn a_taken_preferred_port_falls_back_to_a_free_one() {
    let taken = TcpListener::bind("0.0.0.0:0").unwrap();
    let preferred_port = taken.local_addr().unwrap().port();
    let f = fixture_with(BridgeOptions { preferred_port, ..options() });
    assert_ne!(port_of(&f.bridge.session()), preferred_port);
    assert_eq!(f.get(&f.route("")).status(), 200);
}
