use inv_core::sync::{RegisterResponse, SyncEvent, SyncOp};
use inv_core::*;
use inv_storage::Store;
use inv_sync::{connect, run_once, Outcome};
use inv_sync_server::{BackgroundServer, EventLog};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tempfile::TempDir;

const TOKEN: &str = "t0ken";

struct Server {
    http: BackgroundServer,
    _dir: TempDir,
}

impl Server {
    fn start() -> Server {
        let dir = tempfile::tempdir().unwrap();
        Server { http: Self::listen(&dir.path().join("s.db")), _dir: dir }
    }
    fn listen(path: &Path) -> BackgroundServer {
        let log = EventLog::open(path, Some(TOKEN.into())).unwrap();
        BackgroundServer::start(log, "127.0.0.1:0".parse().unwrap()).unwrap()
    }
    fn args(&self) -> ServerArgs {
        ServerArgs { url: self.http.url(), token: TOKEN.into() }
    }
    fn join(&self, store: &Store) -> Settings {
        connect(store, &self.args()).unwrap()
    }
}

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn named_store(name: &str) -> Store {
    let s = store();
    let args = SetupArgs {
        store_name: name.into(),
        currency: Currency::preset("EUR").unwrap(),
        default_low_stock_threshold: 5,
        default_tax_rate_bp: 2500,
        server: None,
        receipt_printer: None,
    };
    s.complete_setup(&args).unwrap();
    s
}

fn draft(name: &str) -> ItemDraft {
    ItemDraft {
        name: name.into(),
        sku: format!("sku-{name}"),
        barcode: None,
        brand: String::new(),
        category: String::new(),
        unit: String::new(),
        price_minor: 1000,
        tax_rate_bp: None,
        low_stock_threshold: None,
    }
}

fn adjust(s: &Store, id: &str, delta: i64) {
    let args = StockAdjustArgs { item_id: id.into(), delta, reason: StockReason::Manual, note: None };
    s.adjust_stock(&args).unwrap();
}

fn sell(s: &Store, id: &str, quantity: i64) -> Receipt {
    let lines = vec![SaleLine { item_id: id.into(), quantity, unit_price_minor: 1000 }];
    s.issue_receipt(&SaleDraft { lines, payment: PaymentMethod::Cash, note: None }).unwrap()
}

fn inventory(s: &Store) -> Vec<Item> {
    let query = InventoryQuery {
        filter: InventoryFilter::All,
        search: String::new(),
        category: None,
        sort: InventorySort::Name,
        limit: 10_000,
        offset: 0,
    };
    s.list_items(&query).unwrap().items
}

fn receipts(s: &Store) -> Vec<Receipt> {
    s.receipts(&ReceiptQuery { search: String::new(), limit: 10_000, offset: 0 }).unwrap().receipts
}

fn shared(s: &Store) -> (String, Currency, ReceiptTemplate) {
    let s = s.settings().unwrap();
    (s.store_name, s.currency, s.template)
}

fn sync_all(stores: &[&Store]) {
    for _ in 0..2 {
        for s in stores {
            run_once(s).unwrap();
        }
    }
    for s in &stores[1..] {
        assert_eq!(inventory(s), inventory(stores[0]));
        assert_eq!(receipts(s), receipts(stores[0]));
        assert_eq!(shared(s), shared(stores[0]));
    }
}

#[test]
fn a_store_without_a_server_has_nothing_to_do() {
    assert_eq!(run_once(&store()).unwrap(), Outcome::default());
}

#[test]
fn concurrent_offline_edits_converge() {
    let server = Server::start();
    let (a, b) = (named_store("Shop"), store());
    let tea = a.create_item(&draft("Tea"), 20).unwrap();
    server.join(&a);
    server.join(&b);
    assert_eq!(inventory(&b), inventory(&a));

    a.update_item(&tea.id, &ItemDraft { price_minor: 7, brand: "First".into(), ..draft("Tea") }).unwrap();
    adjust(&a, &tea.id, -1);
    std::thread::sleep(std::time::Duration::from_millis(3));
    b.update_item(&tea.id, &ItemDraft { category: "Hot".into(), brand: "Second".into(), ..draft("Tea") }).unwrap();
    adjust(&b, &tea.id, 10);
    let sold = sell(&a, &tea.id, 2);
    sell(&b, &tea.id, 3);
    let eur = SettingsPatch { store_name: Some("Renamed".into()), ..Default::default() };
    b.update_settings(&eur).unwrap();
    sync_all(&[&a, &b]);

    let item = a.item(&tea.id).unwrap();
    assert_eq!((item.price_minor, item.category.as_str(), item.brand.as_str(), item.quantity), (7, "Hot", "Second", 24));
    assert_eq!(a.settings().unwrap().store_name, "Renamed");

    a.void_receipt(&sold.id).unwrap();
    b.void_receipt(&sold.id).unwrap();
    sync_all(&[&a, &b]);
    assert_eq!(a.item(&tea.id).unwrap().quantity, 26);
    assert_eq!(a.stock_history(&tea.id).unwrap().len(), b.stock_history(&tea.id).unwrap().len());
}

#[test]
fn a_register_whose_clock_runs_ahead_does_not_win_forever() {
    let server = Server::start();
    let (a, b) = (named_store("Shop"), store());
    let tea = a.create_item(&draft("Tea"), 20).unwrap();
    server.join(&a);
    server.join(&b);

    // Seeing this event puts A's clock a year ahead, as a wrong date on the PC would.
    let ahead = now_ms() + 365 * 24 * 3600 * 1000;
    let op = SyncOp::ItemFields { item_id: "x".into(), fields: Default::default() };
    let event = SyncEvent { event_id: "x".into(), device_id: "x".into(), hlc: format!("{ahead:013}-00000-x"), op };
    a.apply_remote(&[event], a.cursor().unwrap()).unwrap();
    a.update_item(&tea.id, &ItemDraft { brand: "Ahead".into(), ..draft("Tea") }).unwrap();
    sync_all(&[&a, &b]);
    assert_eq!(b.item(&tea.id).unwrap().brand, "Ahead");

    b.update_item(&tea.id, &ItemDraft { brand: "Later".into(), ..draft("Tea") }).unwrap();
    sync_all(&[&b, &a]);
    assert_eq!(a.item(&tea.id).unwrap().brand, "Later");
}

/// Passes requests on; while `drop_replies` is set, the caller never hears back.
fn flaky_proxy(target: String, drop_replies: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let mut client = client.unwrap();
            let mut upstream = TcpStream::connect(target.trim_start_matches("http://")).unwrap();
            let mut requests = (client.try_clone().unwrap(), upstream.try_clone().unwrap());
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut requests.0, &mut requests.1);
                let _ = requests.1.shutdown(Shutdown::Write);
            });
            let drop_replies = drop_replies.clone();
            std::thread::spawn(move || {
                let mut buffer = [0; 65536];
                while let Ok(n @ 1..) = upstream.read(&mut buffer) {
                    if drop_replies.load(Ordering::SeqCst) || client.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                }
                let _ = client.shutdown(Shutdown::Both);
            });
        }
    });
    url
}

#[test]
fn a_push_whose_reply_was_lost_does_not_count_twice() {
    let server = Server::start();
    let lossy = Arc::new(AtomicBool::new(false));
    let a = named_store("Shop");
    let url = flaky_proxy(server.http.url(), lossy.clone());
    connect(&a, &ServerArgs { url, token: TOKEN.into() }).unwrap();
    let tea = a.create_item(&draft("Tea"), 20).unwrap();
    adjust(&a, &tea.id, -3);

    lossy.store(true, Ordering::SeqCst);
    assert_eq!(run_once(&a).unwrap_err().kind, ErrorKind::Network);
    assert_eq!(a.pending_count().unwrap(), 3);
    let b = store();
    server.join(&b);
    assert_eq!(b.item(&tea.id).unwrap().quantity, 17, "the server did store the push");

    lossy.store(false, Ordering::SeqCst);
    sync_all(&[&a, &b]);
    assert_eq!((a.pending_count().unwrap(), b.item(&tea.id).unwrap().quantity), (0, 17));
}

#[test]
fn a_taken_register_code_is_replaced() {
    let server = Server::start();
    let (a, b) = (named_store("Shop"), store());
    let code = server.join(&a).register_code;
    // Claims A's code on the server the way a register that drew the same one would.
    let clash = RegisterResponse { store_id: "elsewhere".into(), register_code: code.clone() };
    b.set_server(&server.args(), &clash, false).unwrap();
    let given = server.join(&b).register_code;
    assert_ne!(given, code);
    let tea = a.create_item(&draft("Tea"), 0).unwrap();
    run_once(&a).unwrap();
    run_once(&b).unwrap();
    assert_eq!(sell(&a, &tea.id, 1).number, format!("{code}-00001"));
    assert_eq!(sell(&b, &tea.id, 1).number, format!("{given}-00001"));
    sync_all(&[&a, &b]);
}

#[test]
fn a_long_local_history_uploads_on_first_connect() {
    let server = Server::start();
    let dir = tempfile::tempdir().unwrap();
    let a = Store::open(&dir.path().join("a.db")).unwrap();
    let tea = a.create_item(&draft("Tea"), 0).unwrap();
    for _ in 0..1200 {
        adjust(&a, &tea.id, 1);
    }
    let settings = server.join(&a);
    assert_eq!((settings.storage_mode, a.pending_count().unwrap()), (StorageMode::Server, 0));
    assert!(a.last_synced_at().unwrap().is_some());
    let b = store();
    server.join(&b);
    assert_eq!(b.item(&tea.id).unwrap().quantity, 1200);
    assert_eq!(b.stock_history(&tea.id).unwrap().len(), 1200);
}

#[test]
fn joining_keeps_the_servers_store_and_this_registers_items() {
    let server = Server::start();
    let (a, b) = (named_store("Original"), named_store("Newcomer"));
    let mut patch = SettingsPatch { currency: Currency::preset("SEK"), ..Default::default() };
    b.update_settings(&patch).unwrap();
    patch = SettingsPatch { template: Some(ReceiptTemplate { footer: "Tak".into(), ..Default::default() }), ..Default::default() };
    a.update_settings(&patch).unwrap();
    let mine = b.create_item(&draft("Mine"), 4).unwrap();
    server.join(&a);
    assert_eq!(inv_sync::test(&server.args()).unwrap().store_name.as_deref(), Some("Original"));

    let joined = server.join(&b);
    assert_eq!((joined.store_name.as_str(), joined.currency.code.as_str()), ("Original", "EUR"));
    assert_eq!(joined.template.footer, "Tak");
    sync_all(&[&a, &b]);
    assert_eq!(a.item(&mine.id).unwrap().quantity, 4);

    let label = SettingsPatch { device_name: Some("Front desk".into()), ..Default::default() };
    b.update_settings(&label).unwrap();
    sync_all(&[&a, &b]);
    assert_eq!(a.stock_history(&mine.id).unwrap()[0].device_name, "Front desk");
}

#[test]
fn a_restored_backup_catches_up() {
    let server = Server::start();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("b.db");
    let (a, b) = (named_store("Shop"), store());
    let tea = a.create_item(&draft("Tea"), 20).unwrap();
    server.join(&a);
    server.join(&b);
    a.backup_to(&backup).unwrap();
    sell(&a, &tea.id, 1);
    adjust(&b, &tea.id, 5);
    sync_all(&[&a, &b]);

    a.restore_from(&backup).unwrap();
    assert_eq!(a.item(&tea.id).unwrap().quantity, 20);
    sync_all(&[&a, &b]);
    assert_eq!((a.item(&tea.id).unwrap().quantity, receipts(&a).len()), (24, 1));
    assert_eq!(sell(&a, &tea.id, 1).seq, 2);

    // A replacement PC: restore first, connect after.
    let c = store();
    c.restore_from(&backup).unwrap();
    server.join(&c);
    sync_all(&[&a, &b, &c]);
}

#[test]
fn a_new_server_receives_the_whole_store() {
    let (old, new) = (Server::start(), Server::start());
    let (a, b) = (named_store("Shop"), store());
    let tea = a.create_item(&draft("Tea"), 20).unwrap();
    old.join(&a);
    old.join(&b);
    adjust(&b, &tea.id, 5);
    sync_all(&[&a, &b]);
    new.join(&a);
    let c = store();
    new.join(&c);
    assert_eq!(c.item(&tea.id).unwrap().quantity, 25);
    new.join(&b);
    sync_all(&[&a, &b, &c]);
    assert_eq!(a.item(&tea.id).unwrap().quantity, 25);
}

#[test]
fn an_unreadable_event_does_not_block_the_rest() {
    let server = Server::start();
    let a = named_store("Shop");
    server.join(&a);
    let odd = r#"{"events":[
        {"event_id":"x1","device_id":"d","hlc":"1735000000000-00000-d","op":{"type":"from_the_future"}},
        {"event_id":"x2","device_id":"d","hlc":"1735000000000-00001-d","op":{"type":"item_fields","item_id":"i","fields":{"name":"Fine","glow":1}}}
    ]}"#;
    let agent: ureq::Agent = ureq::Agent::config_builder().proxy(None).build().into();
    let push = agent.post(format!("{}/v1/events", server.http.url())).header("authorization", format!("Bearer {TOKEN}"));
    push.content_type("application/json").send(odd).unwrap();
    assert_eq!(run_once(&a).unwrap(), Outcome { pushed: 0, pulled: 1 });
    assert_eq!(a.item("i").unwrap().name, "Fine");
    assert_eq!(run_once(&a).unwrap(), Outcome::default());
}

#[test]
fn logos_travel() {
    let server = Server::start();
    let (a, b) = (named_store("Shop"), store());
    for n in 0..6 {
        let logo = Some(format!("data:image/png;base64,{n}{}", "A".repeat(1_900_000)));
        let template = Some(ReceiptTemplate { logo, ..Default::default() });
        a.update_settings(&SettingsPatch { template, ..Default::default() }).unwrap();
    }
    server.join(&a);
    server.join(&b);
    sync_all(&[&a, &b]);
}

#[test]
fn failures_say_what_is_wrong() {
    let server = Server::start();
    let bad_token = |token: &str| inv_sync::test(&ServerArgs { token: token.into(), ..server.args() }).unwrap_err();
    for token in ["wrong", "", "a\nb"] {
        assert_eq!(bad_token(token).field.as_deref(), Some("token"));
    }
    let s = named_store("Shop");
    let wrong = ServerArgs { token: "wrong".into(), ..server.args() };
    assert_eq!(connect(&s, &wrong).unwrap_err().field.as_deref(), Some("token"));
    assert_eq!(s.server().unwrap(), None, "a failed connect changes nothing");

    let args = server.args();
    server.join(&s);
    drop(server);
    assert_eq!(inv_sync::test(&args).unwrap_err().kind, ErrorKind::Network);
    s.create_item(&draft("Offline"), 1).unwrap();
    assert_eq!(run_once(&s).unwrap_err().kind, ErrorKind::Network);
    assert_eq!(s.pending_count().unwrap(), 2);
    assert_eq!(inv_sync::test(&ServerArgs { url: "http://shop.example.com".into(), ..args }).unwrap_err().field.as_deref(), Some("url"));
}

#[test]
fn another_web_server_is_not_mistaken_for_ours() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let _ = client.read(&mut [0; 4096]);
        let _ = client.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nhello");
    });
    let e = inv_sync::test(&ServerArgs { url, token: TOKEN.into() }).unwrap_err();
    assert_eq!((e.kind, e.field.as_deref()), (ErrorKind::Validation, Some("url")));
}
