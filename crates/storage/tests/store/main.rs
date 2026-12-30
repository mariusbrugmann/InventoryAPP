mod backup;
mod csv;
mod events;
mod items;
mod receipts;
mod settings;

use inv_core::sync::{RegisterResponse, SyncEvent, SyncOp};
use inv_core::*;
use inv_storage::{NewServer, Store};
use serde_json::{Map, Value};

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn draft(name: &str) -> ItemDraft {
    ItemDraft {
        name: name.into(),
        sku: String::new(),
        barcode: None,
        brand: String::new(),
        category: String::new(),
        unit: "pcs".into(),
        price_minor: 1000,
        tax_rate_bp: None,
        low_stock_threshold: None,
    }
}

fn add(s: &Store, name: &str, quantity: i64) -> Item {
    s.create_item(&draft(name), quantity).unwrap()
}

fn query(search: &str) -> InventoryQuery {
    InventoryQuery {
        filter: InventoryFilter::All,
        search: search.into(),
        category: None,
        sort: InventorySort::Name,
        limit: 100,
        offset: 0,
    }
}

fn names(s: &Store, q: &InventoryQuery) -> Vec<String> {
    s.list_items(q).unwrap().items.into_iter().map(|i| i.name).collect()
}

fn adjust(s: &Store, item: &Item, delta: i64) -> Item {
    let args = StockAdjustArgs { item_id: item.id.clone(), delta, reason: StockReason::Manual, note: None };
    s.adjust_stock(&args).unwrap()
}

fn line(item: &Item, quantity: i64) -> SaleLine {
    SaleLine { item_id: item.id.clone(), quantity, unit_price_minor: item.price_minor }
}

fn sale(lines: Vec<SaleLine>) -> SaleDraft {
    SaleDraft { lines, payment: PaymentMethod::Card, note: None }
}

fn fault<T: std::fmt::Debug>(r: ApiResult<T>) -> (ErrorKind, Option<String>) {
    let e = r.unwrap_err();
    assert!(!e.message.is_empty());
    (e.kind, e.field)
}

fn invalid(field: &str) -> (ErrorKind, Option<String>) {
    (ErrorKind::Validation, Some(field.into()))
}

fn event(id: &str, ms: i64, op: SyncOp) -> SyncEvent {
    SyncEvent { event_id: id.into(), device_id: "other".into(), hlc: format!("{ms:013}-00000-other"), op }
}

fn fields(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

fn item_event(id: &str, ms: i64, item_id: &str, pairs: &[(&str, Value)]) -> SyncEvent {
    event(id, ms, SyncOp::ItemFields { item_id: item_id.into(), fields: fields(pairs) })
}

fn delta_event(id: &str, item_id: &str, delta: i64) -> SyncEvent {
    let op = SyncOp::StockDelta {
        movement_id: format!("m-{id}"),
        item_id: item_id.into(),
        delta,
        reason: StockReason::Restock,
        note: None,
        receipt_id: None,
        at: now_ms(),
    };
    event(id, now_ms(), op)
}

/// Connects to a server that has nothing this register has not read.
fn set_server(s: &Store, store_id: &str, code: &str, joining_existing: bool) -> Settings {
    let reply = RegisterResponse { store_id: store_id.into(), register_code: code.into() };
    let cursor = s.cursor_for(store_id).unwrap();
    s.set_server(s.generation(), &NewServer { args: &server(), reply: &reply, joining_existing, events: &[], cursor }).unwrap()
}

fn server() -> ServerArgs {
    ServerArgs { url: "http://10.0.0.2:4780".into(), token: "very-secret-token".into() }
}
