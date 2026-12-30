use inv_core::hlc::Hlc;
use inv_core::now_ms;
use inv_sync_server::{BackgroundServer, EventLog};
use serde_json::{json, Value};
use std::path::Path;
use tempfile::TempDir;

const TOKEN: &str = "t0ken";

struct Server {
    http: BackgroundServer,
    dir: TempDir,
}

fn start_at(path: &Path) -> BackgroundServer {
    let log = EventLog::open(path, Some(TOKEN.into())).unwrap();
    BackgroundServer::start(log, "127.0.0.1:0".parse().unwrap()).unwrap()
}

fn start() -> Server {
    let dir = tempfile::tempdir().unwrap();
    Server { http: start_at(&dir.path().join("s.db")), dir }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).proxy(None).build().into()
}

impl Server {
    fn get_as(&self, path: &str, auth: &str) -> (u16, Value) {
        let mut r = agent().get(format!("{}{path}", self.http.url())).header("authorization", auth).call().unwrap();
        (r.status().as_u16(), r.body_mut().read_json().unwrap_or(Value::Null))
    }
    fn get(&self, path: &str) -> Value {
        let (status, body) = self.get_as(path, &format!("Bearer {TOKEN}"));
        assert_eq!(status, 200);
        body
    }
    fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        let url = format!("{}{path}", self.http.url());
        let mut r = agent().post(url).header("authorization", format!("Bearer {TOKEN}")).send_json(body).unwrap();
        (r.status().as_u16(), r.body_mut().read_json().unwrap_or(Value::Null))
    }
    fn push(&self, events: Vec<Value>) -> Value {
        let (status, body) = self.post("/v1/events", &json!({ "events": events }));
        assert_eq!(status, 200);
        body
    }
}

fn event(id: &str, ms: i64, op: Value) -> Value {
    json!({ "event_id": id, "device_id": "d", "hlc": format!("{ms:013}-00000-d"), "op": op })
}

fn named(id: &str, ms: i64, name: &str) -> Value {
    event(id, ms, json!({ "type": "store_fields", "fields": { "store_name": name } }))
}

#[test]
fn everything_but_health_needs_the_token() {
    let s = start();
    let (status, health) = s.get_as("/v1/health", "");
    assert_eq!((status, health), (200, json!({ "service": "inventory-sync", "protocol": 1 })));
    for path in ["/v1/store", "/v1/events?after=0"] {
        for auth in ["", "Bearer ", "Bearer t0ke", "Bearer t0ken2", "Basic t0ken", "t0ken"] {
            assert_eq!(s.get_as(path, auth).0, 401, "{path} {auth}");
        }
    }
    assert_eq!(s.get_as("/v1/store", "bearer t0ken").0, 200);
}

#[test]
fn pushing_twice_stores_once_and_pages_in_order() {
    let s = start();
    let batch: Vec<_> = (0..5).map(|n| event(&format!("e{n}"), 1000 + n, json!({ "type": "from_the_future", "n": n }))).collect();
    assert_eq!(s.push(batch.clone()), json!({ "accepted": 5, "duplicates": 0 }));
    assert_eq!(s.push(batch.clone()), json!({ "accepted": 0, "duplicates": 5 }));
    assert_eq!(s.push(vec![named("x", 1, "A"), named("x", 1, "A")]), json!({ "accepted": 1, "duplicates": 1 }));

    let first = s.get("/v1/events?after=0&limit=4");
    assert_eq!(first["events"], json!(batch[..4]));
    assert_eq!(first["has_more"], true);
    let rest = s.get(&format!("/v1/events?after={}", first["cursor"]));
    assert_eq!((rest["events"].as_array().unwrap().len(), &rest["has_more"]), (2, &json!(false)));
    let end = s.get(&format!("/v1/events?after={}", rest["cursor"]));
    assert_eq!((&end["events"], &end["cursor"]), (&json!([]), &rest["cursor"]));
}

#[test]
fn large_events_split_into_pages() {
    let s = start();
    let logo = "x".repeat(2_000_000);
    for n in 0..5 {
        s.push(vec![event(&format!("e{n}"), 1, json!({ "type": "store_fields", "fields": { "template": logo } }))]);
    }
    let (mut after, mut seen, mut pages) = (json!(0), 0, 0);
    loop {
        let page = s.get(&format!("/v1/events?after={after}"));
        seen += page["events"].as_array().unwrap().len();
        pages += 1;
        after = page["cursor"].clone();
        if page["has_more"] == false {
            break;
        }
    }
    assert_eq!((seen, pages), (5, 3));
}

#[test]
fn the_store_is_named_by_the_latest_clock() {
    let s = start();
    let info = s.get("/v1/store");
    assert_eq!(info["store_name"], Value::Null);
    s.push(vec![named("b", 2000, "New"), named("a", 1000, "Old"), named("c", 3000, " ")]);
    assert_eq!(s.get("/v1/store"), json!({ "store_id": info["store_id"], "store_name": "New" }));
}

#[test]
fn register_codes_are_unique_and_permanent() {
    let s = start();
    let register = |id: &str, code: &str| {
        let (status, r) = s.post("/v1/devices", &json!({ "device_id": id, "name": id, "register_code": code }));
        assert_eq!(status, 200);
        r["register_code"].as_str().unwrap().to_owned()
    };
    assert_eq!(register("a", "K7"), "K7");
    let given = register("b", "K7");
    assert_ne!(given, "K7");
    assert_eq!(register("b", "K7"), given);
    assert_eq!(register("a", "ZZ"), "K7");
    assert_eq!(register("c", "bad code!").len(), 2);
    assert_eq!(s.post("/v1/devices", &json!({ "device_id": " ", "name": "", "register_code": "AA" })).0, 422);
}

#[test]
fn clocks_from_the_future_become_the_newest() {
    let s = start();
    let ahead = now_ms() + 5 * 60 * 1000;
    let mut unreadable = named("u", 0, "Unreadable");
    unreadable["hlc"] = json!("soon");
    s.push(vec![named("a", ahead, "Slightly ahead"), named("b", 9_999_999_999_999, "Bad 1"), named("c", 9_999_999_999_999, "Bad 2"), unreadable]);
    let page = s.get("/v1/events?after=0");
    let clocks: Vec<_> = page["events"].as_array().unwrap().iter().map(|e| e["hlc"].as_str().unwrap().to_owned()).collect();
    assert!(clocks.windows(2).all(|w| w[0] < w[1]), "{clocks:?}");
    assert_eq!(Hlc::parse(&clocks[3]).unwrap().ms, ahead);
}

#[test]
fn restarting_keeps_the_log_and_a_generated_token() {
    let Server { http, dir } = start();
    let path = dir.path().join("s.db");
    let s = Server { http, dir };
    s.push(vec![named("a", 1, "A")]);
    let info = s.get("/v1/store");
    let Server { http, dir } = s;
    drop(http);
    let s = Server { http: start_at(&path), dir };
    assert_eq!(s.get("/v1/store"), info);

    let other = s.dir.path().join("t.db");
    let token = EventLog::open(&other, None).unwrap().token().to_owned();
    assert_eq!(token.len(), 27);
    assert_eq!(EventLog::open(&other, None).unwrap().token(), token);
    assert_eq!(EventLog::open(&other, Some("mine".into())).unwrap().token(), "mine");
    assert!(EventLog::open(&other, Some(" ".into())).is_err());

    let foreign = s.dir.path().join("foreign.db");
    rusqlite::Connection::open(&foreign).unwrap().execute_batch("CREATE TABLE x(y)").unwrap();
    assert!(EventLog::open(&foreign, None).is_err());
}

#[test]
fn readers_never_skip_an_event_while_others_write() {
    let s = start();
    std::thread::scope(|scope| {
        for t in 0..4 {
            let s = &s;
            scope.spawn(move || {
                for n in 0..25 {
                    s.push((0..4).map(|k| named(&format!("{t}-{n}-{k}"), 1, "A")).collect());
                }
            });
        }
        let (mut after, mut seen) = (json!(0), 0);
        let started = std::time::Instant::now();
        while seen < 400 && started.elapsed().as_secs() < 20 {
            let page = s.get(&format!("/v1/events?after={after}&limit=7"));
            seen += page["events"].as_array().unwrap().len();
            after = page["cursor"].clone();
        }
        assert_eq!(seen, 400);
    });
}
