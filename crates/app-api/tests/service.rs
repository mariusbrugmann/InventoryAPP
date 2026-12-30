//! Drives the service exactly as a UI does: command names and JSON.

#[path = "../../sync/tests/gate/mod.rs"]
mod gate;

use gate::{gate, Fate};
use inv_app_api::{dispatch, Asset, Config, Host, Lookup, Service};
use inv_core::*;
use inv_sync_server::{BackgroundServer, EventLog};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

fn behind(server: &Value, decide: impl Fn(&str) -> Fate + Send + Sync + 'static) -> Value {
    json!({"url": gate(server["url"].as_str().unwrap().into(), decide), "token": server["token"]})
}

/// Passes everything until `on` is set; then requests starting with `what` meet `fate`.
fn switched(server: &Value, on: &Arc<AtomicBool>, what: &'static str, fate: Fate) -> Value {
    let on = on.clone();
    behind(server, move |line| if on.load(Ordering::SeqCst) && line.starts_with(what) { fate } else { Fate::Pass })
}

impl Till {
    fn settings(&self) -> Value {
        self.call("boot", json!({}))["settings"].clone()
    }
    /// A whole sync that began after this call.
    fn sync(&self) -> Value {
        let status = Mutex::new(Value::Null);
        eventually("a sync of our own", || {
            let now = self.call("sync_now", json!({}));
            let is_done = now["state"] != "syncing";
            *status.lock().unwrap() = now;
            is_done
        });
        status.into_inner().unwrap()
    }
    fn count_events(&self, wanted: &AppEvent) -> usize {
        self.host.events.lock().unwrap().iter().filter(|e| *e == wanted).count()
    }
}

/// A till that has opened a shop on the server.
fn shop(name: &str, args: &Value) -> Till {
    let t = till();
    t.setup(name, args.clone());
    eventually("the server knows the shop", || t.call("server_test", args.clone())["store_name"] == name);
    t
}

fn quickly<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let out = f();
    assert!(started.elapsed() < Duration::from_secs(3), "{what} took {:?}", started.elapsed());
    out
}

#[test]
fn a_failed_connect_leaves_the_store_as_it_was() {
    let (_dir, _server, args) = server();
    let _original = shop("Original", &args);
    let broken = behind(&args, |line| if line.starts_with("GET /v1/events") { Fate::Drop } else { Fate::Pass });

    let t = till();
    t.setup("Mine", Value::Null);
    let mut template = t.settings()["template"].clone();
    template["footer"] = json!("Thanks");
    t.call("settings_update", json!({"template": template}));
    let before = (t.settings(), t.call("sync_status", json!({})));
    assert_eq!(t.try_call("server_connect", broken).unwrap_err().kind, ErrorKind::Network);
    assert_eq!((t.settings(), t.call("sync_status", json!({}))), before);

    let joined = t.call("server_connect", args);
    assert_eq!((&joined["store_name"], &joined["storage_mode"]), (&json!("Original"), &json!("server")));
}

#[test]
fn this_pc_only_after_a_failed_connect_stays_local() {
    let (_dir, _server, args) = server();
    let original = shop("Original", &args);
    let broken = behind(&args, |line| if line.starts_with("GET /v1/events") { Fate::Drop } else { Fate::Pass });
    let t = till();
    let refused = t.try_call("setup_complete", json!({
        "store_name": "X", "currency": {"code": "DKK", "symbol": "kr", "decimals": 2, "position": "after"},
        "default_low_stock_threshold": 5, "default_tax_rate_bp": 2500, "server": broken, "receipt_printer": null
    }));
    assert!(refused.is_err());
    assert_eq!(t.setup("Solo", Value::Null)["storage_mode"], "local");
    t.sync();

    // Even when connecting worked and the wizard was closed before it finished.
    let u = till();
    u.call("server_connect", args.clone());
    assert_eq!(u.setup("Solo too", Value::Null)["storage_mode"], "local");
    u.sync();
    original.sync();
    assert_eq!(original.settings()["store_name"], "Original");
    assert_eq!(u.call("server_connect", args)["store_name"], "Original", "coming back is joining");
}

#[test]
fn a_backup_from_before_joining_does_not_rename_the_shop() {
    let (_dir, _server, args) = server();
    let original = shop("Original", &args);
    let t = till();
    t.setup("Old name", Value::Null);
    let id = t.add("Tea", Value::Null, 4);
    t.call("export", json!({"kind": "database"}));
    // Later than the shop's own choice, so it would win.
    t.call("settings_update", json!({"device_name": "Till 2"}));
    t.call("server_connect", args);
    t.sync();
    t.call("backup_restore", json!({}));
    assert_eq!(t.settings()["store_name"], "Original");
    assert_eq!(t.sync()["state"], "idle");
    original.sync();
    assert_eq!((original.settings()["store_name"].clone(), t.settings()["store_name"].clone()), (json!("Original"), json!("Original")));
    assert_eq!(original.call("stock_history", json!({"id": id}))[0]["device_name"], "Till 2");
}

#[test]
fn nothing_waits_for_a_server_that_hangs() {
    let (_dir, _server, args) = server();
    let hang = Arc::new(AtomicBool::new(false));
    let slow = switched(&args, &hang, "", Fate::Hang);
    let t = shop("Original", &slow);
    t.sync();
    hang.store(true, Ordering::SeqCst);
    let id = t.add("Tea", Value::Null, 4);
    eventually("a sync hangs", || t.call("sync_status", json!({}))["state"] == "syncing");

    let status = quickly("sync_now", || t.call("sync_now", json!({})));
    assert_eq!(status["state"], "syncing");
    let local = quickly("server_disconnect", || t.call("server_disconnect", json!({})));
    assert_eq!(local["storage_mode"], "local");
    assert_eq!(t.call("sync_status", json!({}))["state"], "local");
    quickly("sync_now", || t.call("sync_now", json!({})));

    quickly("server_connect", || t.call("server_connect", args.clone()));
    let status = quickly("sync_now", || t.sync());
    assert_eq!((&status["state"], &status["pending"]), (&json!("idle"), &json!(0)));
    let other = shop_member(&args);
    assert_eq!(other.quantity(&id), 4);

    t.call("export", json!({"kind": "database"}));
    hang.store(false, Ordering::SeqCst);
    t.call("server_connect", slow);
    t.sync();
    hang.store(true, Ordering::SeqCst);
    t.add("Coffee", Value::Null, 1);
    eventually("a sync hangs", || t.call("sync_status", json!({}))["state"] == "syncing");
    quickly("backup_restore", || t.call("backup_restore", json!({})));
}

fn shop_member(args: &Value) -> Till {
    let t = till();
    t.setup("ignored", args.clone());
    t
}

#[test]
fn a_reply_that_arrives_after_disconnecting_is_ignored() {
    let (_dir, _server, args) = server();
    let t = shop("Original", &args);
    t.sync();
    let (hold, held) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (h, seen) = (hold.clone(), held.clone());
    let slow = behind(&args, move |line| {
        while h.load(Ordering::SeqCst) && line.starts_with("GET /v1/events") {
            seen.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(10));
        }
        Fate::Pass
    });
    t.call("server_connect", slow);
    t.sync();
    let other = shop_member(&args);
    // Before there is anything to fetch: the timer may sync at any moment.
    hold.store(true, Ordering::SeqCst);
    let id = other.add("Tea", Value::Null, 4);
    other.sync();

    t.add("Own", Value::Null, 0);
    eventually("a pull is waiting", || held.load(Ordering::SeqCst));
    t.call("server_disconnect", json!({}));
    hold.store(false, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(t.try_call("item_get", json!({"id": id})).unwrap_err().kind, ErrorKind::NotFound);
    assert_eq!(t.call("sync_status", json!({}))["state"], "local");
}

#[test]
fn a_page_that_arrived_before_the_line_dropped_is_shown() {
    let (_dir, _server, args) = server();
    let original = shop("Original", &args);
    let pages = Arc::new(AtomicUsize::new(usize::MAX));
    let left = pages.clone();
    let flaky = behind(&args, move |line| {
        let is_pull = line.starts_with("GET /v1/events");
        if is_pull && left.load(Ordering::SeqCst) == 0 {
            return Fate::Drop;
        }
        if is_pull {
            left.fetch_sub(1, Ordering::SeqCst);
        }
        Fate::Pass
    });
    let t = till();
    t.setup("ignored", flaky);
    t.sync();
    // Before there is anything to fetch: the timer may sync at any moment.
    pages.store(0, Ordering::SeqCst);
    let id = original.add("Tea", Value::Null, 0);
    for _ in 0..600 {
        original.call("stock_adjust", json!({"item_id": id, "delta": 1, "reason": "manual", "note": null}));
    }
    original.sync();
    let before = t.count_events(&AppEvent::DataChanged);
    pages.store(1, Ordering::SeqCst);
    assert_eq!(t.sync()["state"], "offline");
    assert!(t.quantity(&id) > 0);
    assert!(t.count_events(&AppEvent::DataChanged) > before);
}

#[test]
fn a_sale_names_the_item_another_till_removed() {
    let t = till();
    t.setup("Shop", Value::Null);
    let id = t.add("Rye bread", Value::Null, 1);
    t.call("item_archive", json!({"id": id}));
    let e = t.try_call("sale_create", json!({
        "lines": [{"item_id": id, "quantity": 1, "unit_price_minor": 100}], "payment": "cash", "note": null
    })).unwrap_err();
    assert_eq!(e.kind, ErrorKind::NotFound);
    assert!(e.message.contains("Rye bread"), "{}", e.message);
}

#[test]
fn joining_a_shop_with_other_decimals_keeps_the_value_of_prices() {
    let (_dir, _server, args) = server();
    let original = shop("Original", &args);
    original.call("settings_update", json!({"currency": {"code": "ISK", "symbol": "kr", "decimals": 0, "position": "after"}}));
    let theirs = original.add("Theirs", Value::Null, 0);
    original.sync();
    let t = till();
    t.setup("Mine", Value::Null);
    let mine = t.add("Mine", Value::Null, 0);
    assert_eq!(t.call("server_connect", args)["currency"]["code"], "ISK");
    t.sync();
    original.sync();
    for till in [&t, &original] {
        let price = |id: &str| till.call("item_get", json!({"id": id}))["price_minor"].clone();
        assert_eq!((price(&mine), price(&theirs)), (json!(19), json!(1895)));
    }
}

#[test]
fn restoring_keeps_what_belongs_to_this_pc() {
    let (a, b) = (till(), till());
    a.setup("Shop", Value::Null);
    a.call("settings_update", json!({"device_name": "A", "theme": "light", "auto_print": true}));
    a.call("export", json!({"kind": "database"}));
    *b.host.backup.lock().unwrap() = a.host.backup.lock().unwrap().clone();
    let printer = json!({"connection": {"type": "network", "host": "10.0.0.9", "port": 9100}, "cut": true, "open_drawer": false});
    b.call("settings_update", json!({
        "device_name": "B", "theme": "dark", "lookup_enabled": false, "receipt_printer": printer
    }));
    let before = b.settings();
    b.call("backup_restore", json!({}));
    let after = b.settings();
    assert_eq!(after["store_name"], "Shop");
    for key in ["device_name", "theme", "auto_print", "lookup_enabled", "receipt_printer", "label_printer", "register_code"] {
        assert_eq!(after[key], before[key], "{key}");
    }
}
