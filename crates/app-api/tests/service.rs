//! Drives the service exactly as a UI does: command names and JSON.

use inv_app_api::{dispatch, Asset, Config, Host, Lookup, Service};
use inv_core::*;
use inv_sync_server::{BackgroundServer, EventLog};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

struct TestHost {
    dir: PathBuf,
    backup: Mutex<Option<PathBuf>>,
    events: Mutex<Vec<AppEvent>>,
}

impl Host for TestHost {
    fn system_theme(&self) -> SystemTheme {
        SystemTheme { accent: Some("#ffb900".into()), dark: true }
    }
    fn theme_preference_changed(&self, _: ThemePreference) {}
    fn pick_save_path(&self, name: &str) -> Option<PathBuf> {
        let path = self.dir.join(name);
        *self.backup.lock().unwrap() = Some(path.clone());
        Some(path)
    }
    fn pick_backup(&self) -> Option<PathBuf> {
        self.backup.lock().unwrap().clone()
    }
    fn emit(&self, event: AppEvent) {
        self.events.lock().unwrap().push(event);
    }
}

struct Till {
    service: Service,
    host: Arc<TestHost>,
    _dir: TempDir,
}

fn till() -> Till {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(TestHost {
        dir: dir.path().into(),
        backup: Mutex::new(None),
        events: Mutex::new(vec![]),
    });
    let config = Config {
        data_dir: dir.path().join("data"),
        phone_page: vec![Asset { path: "index.html".into(), mime: "text/html".into(), body: b"<p>scan</p>".as_slice().into() }],
        lookup: Lookup::new(vec![]),
    };
    Till { service: Service::open(config, host.clone()).unwrap(), host, _dir: dir }
}

impl Till {
    fn try_call(&self, name: &str, args: Value) -> ApiResult<Value> {
        dispatch(&self.service, name, args)
    }
    fn call(&self, name: &str, args: Value) -> Value {
        self.try_call(name, args).unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    fn setup(&self, name: &str, server: Value) -> Value {
        self.call("setup_complete", json!({
            "store_name": name,
            "currency": {"code": "DKK", "symbol": "kr", "decimals": 2, "position": "after"},
            "default_low_stock_threshold": 5, "default_tax_rate_bp": 2500,
            "server": server, "receipt_printer": null
        }))
    }
    fn add(&self, name: &str, barcode: Value, quantity: i64) -> String {
        let item = self.call("item_create", json!({
            "draft": {"name": name, "sku": "", "barcode": barcode, "brand": "", "category": "", "unit": "",
                      "price_minor": 1895, "tax_rate_bp": null, "low_stock_threshold": null},
            "initial_quantity": quantity
        }));
        item["id"].as_str().unwrap().into()
    }
    fn quantity(&self, id: &str) -> i64 {
        self.call("item_get", json!({"id": id}))["quantity"].as_i64().unwrap()
    }
    fn sell(&self, id: &str, quantity: i64) -> Value {
        self.call("sale_create", json!({
            "lines": [{"item_id": id, "quantity": quantity, "unit_price_minor": 1895}], "payment": "card", "note": null
        }))
    }
}

fn server() -> (TempDir, BackgroundServer, Value) {
    let dir = tempfile::tempdir().unwrap();
    let log = EventLog::open(&dir.path().join("server.db"), Some("secret".into())).unwrap();
    let server = BackgroundServer::start(log, "127.0.0.1:0".parse().unwrap()).unwrap();
    let args = json!({"url": server.url(), "token": "secret"});
    (dir, server, args)
}

fn eventually(what: &str, check: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_shop_day_offline() {
    let t = till();
    assert_eq!(t.call("boot", json!({}))["settings"]["setup_complete"], false);
    t.setup("Hjørnebutikken", Value::Null);
    // Scanned as UPC-A, found again as EAN-13.
    let id = t.add("Havregryn", json!("036000291452"), 3);
    assert_eq!(t.call("item_by_barcode", json!({"code": "0036000291452"}))["id"], json!(id));

    let receipt = t.sell(&id, 2);
    assert_eq!(receipt["total_minor"], 3790);
    assert_eq!(receipt["taxes"][0]["tax_minor"], 758);
    assert_eq!(t.quantity(&id), 1);
    let page = t.call("inventory_list", json!({
        "filter": "low_stock", "search": "HAVRE", "category": null, "sort": "name", "limit": 50, "offset": 0
    }));
    assert_eq!(page["total"], 1);

    let layout = t.call("receipt_layout", json!({"id": receipt["id"]}));
    assert!(layout.to_string().contains("Hjørnebutikken"));
    t.call("receipt_void", json!({"id": receipt["id"]}));
    assert_eq!(t.quantity(&id), 3);

    let printing = t.try_call("receipt_print", json!({"id": receipt["id"], "new_sale": true})).unwrap_err();
    assert_eq!(printing.kind, ErrorKind::Printer);
}

#[test]
fn backup_then_restore_brings_the_data_back() {
    let t = till();
    t.setup("Shop", Value::Null);
    let id = t.add("Kaffe", Value::Null, 7);
    t.call("export", json!({"kind": "database"}));
    t.call("stock_adjust", json!({"item_id": id, "delta": -5, "reason": "manual", "note": null}));
    assert_eq!(t.call("backup_restore", json!({})), json!(true));
    assert_eq!(t.quantity(&id), 7);
    assert!(t.host.events.lock().unwrap().contains(&AppEvent::DataChanged));
}

#[test]
fn two_tills_share_one_store_without_being_asked_to_sync() {
    let (_dir, _server, args) = server();
    let (a, b) = (till(), till());
    a.setup("Hjørnebutikken", args.clone());
    let id = a.add("Mælk", json!("5701234567899"), 10);
    eventually("server learns the store name", || {
        a.call("server_test", args.clone())["store_name"] == json!("Hjørnebutikken")
    });

    let joined = b.setup("ignored", args);
    assert_eq!(joined["store_name"], "Hjørnebutikken");
    assert_ne!(joined["register_code"], a.call("boot", json!({}))["settings"]["register_code"]);
    eventually("item reaches the second till", || {
        b.call("sync_now", json!({}));
        b.try_call("item_get", json!({"id": id})).is_ok()
    });

    a.sell(&id, 1);
    b.sell(&id, 2);
    eventually("both see seven", || {
        a.call("sync_now", json!({}));
        b.call("sync_now", json!({}));
        a.quantity(&id) == 7 && b.quantity(&id) == 7
    });
    assert_eq!(a.call("receipts_list", json!({"search": "", "limit": 10, "offset": 0}))["total"], 2);
}

#[test]
fn a_wrong_token_leaves_setup_open() {
    let (_dir, _server, mut args) = server();
    args["token"] = json!("wrong");
    let t = till();
    let refused = t.try_call("setup_complete", json!({
        "store_name": "X", "currency": {"code": "DKK", "symbol": "kr", "decimals": 2, "position": "after"},
        "default_low_stock_threshold": 5, "default_tax_rate_bp": 2500, "server": args, "receipt_printer": null
    }));
    assert_eq!(refused.unwrap_err().field.as_deref(), Some("token"));
    assert_eq!(t.call("boot", json!({}))["settings"]["setup_complete"], false);
}

#[test]
fn phone_session_starts_once_and_stops() {
    let t = till();
    let first = t.call("phone_start", json!({}));
    assert!(first["url"].as_str().unwrap().starts_with("https://"));
    assert_eq!(t.call("phone_start", json!({}))["url"], first["url"], "reopening the panel keeps the pairing");
    t.call("phone_stop", json!({}));
    assert_ne!(t.call("phone_start", json!({}))["url"], first["url"]);
}

#[test]
fn unknown_commands_and_bad_arguments_are_errors() {
    let t = till();
    assert!(t.try_call("drop_tables", json!({})).is_err());
    assert!(t.try_call("item_get", json!({"id": 5})).is_err());
}

#[test]
fn a_count_is_taken_against_the_stored_quantity() {
    let t = till();
    t.setup("Shop", Value::Null);
    let id = t.add("Milk", Value::Null, 10);
    t.sell(&id, 3);
    t.call("stock_count", json!({"item_id": id, "quantity": 7}));
    assert_eq!(t.quantity(&id), 7);
    assert_eq!(t.call("stock_history", json!({"id": id})).as_array().unwrap().len(), 2, "nothing to correct");
    t.call("stock_count", json!({"item_id": id, "quantity": 5}));
    assert_eq!(t.quantity(&id), 5);
}

#[test]
fn an_unusable_barcode_is_refused_not_dropped() {
    let t = till();
    let bad = t.try_call("item_create", json!({
        "draft": {"name": "X", "sku": "", "barcode": "x".repeat(300), "brand": "", "category": "", "unit": "",
                  "price_minor": 0, "tax_rate_bp": null, "low_stock_threshold": null},
        "initial_quantity": 0
    }));
    assert_eq!(bad.unwrap_err().field.as_deref(), Some("barcode"));
}
