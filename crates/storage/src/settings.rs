use crate::error::Result;
use crate::{clock, events, items, rules, sync_state, Store};
use inv_core::sync::SyncOp;
use inv_core::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;

pub const DEVICE_ID: &str = "device_id";
pub const REGISTER_CODE: &str = "register_code";
pub const SERVER_URL: &str = "server_url";
pub const SERVER_TOKEN: &str = "server_token";
const DEVICE_NAME: &str = "device_name";
/// Stay with the PC when a backup is restored on it.
pub const DEVICE_ONLY: [&str; 10] = [
    DEVICE_ID, REGISTER_CODE, SERVER_URL, SERVER_TOKEN, DEVICE_NAME,
    "lookup_enabled", "auto_print", "theme", "receipt_printer", "label_printer",
];

/// Clock entity for everything carried by `StoreFields`.
const STORE: &str = "store";
/// `StoreFields` keys `device:<id>` carry register names, for stock history.
const DEVICE_PREFIX: &str = "device:";

fn defaults() -> Settings {
    Settings {
        setup_complete: false,
        store_name: String::new(),
        currency: Currency { code: "DKK".into(), symbol: "kr".into(), decimals: 2, position: SymbolPosition::After },
        default_low_stock_threshold: 5,
        default_tax_rate_bp: 2500,
        storage_mode: StorageMode::Local,
        server_url: None,
        device_name: String::new(),
        register_code: String::new(),
        lookup_enabled: true,
        auto_print: false,
        theme: ThemePreference::System,
        template: ReceiptTemplate::default(),
        receipt_printer: None,
        label_printer: None,
    }
}

pub fn get<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>> {
    let text: Option<String> = conn
        .prepare_cached("SELECT value FROM settings WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?;
    Ok(text.map(|t| serde_json::from_str(&t)).transpose()?)
}

pub fn put(conn: &Connection, key: &str, value: &impl Serialize) -> Result<()> {
    conn.prepare_cached("INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT DO UPDATE SET value = excluded.value")?
        .execute(params![key, serde_json::to_string(value)?])?;
    Ok(())
}

pub fn load(conn: &Connection) -> Result<Settings> {
    let mut all = match serde_json::to_value(defaults())? {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    let mut rows = conn.prepare_cached("SELECT key, value FROM settings")?;
    let rows = rows.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, text) = row?;
        if let Some(slot) = all.get_mut(&key) {
            *slot = serde_json::from_str(&text)?;
        }
    }
    let mut settings: Settings = serde_json::from_value(Value::Object(all))?;
    if settings.server_url.is_some() {
        settings.storage_mode = StorageMode::Server;
    }
    Ok(settings)
}

pub fn default_threshold(conn: &Connection) -> Result<i64> {
    Ok(get(conn, "default_low_stock_threshold")?.unwrap_or(defaults().default_low_stock_threshold))
}

/// First open: gives this installation an id, a register code and a name.
pub fn ensure_identity(tx: &Connection) -> Result<String> {
    if let Some(id) = get(tx, DEVICE_ID)? {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    put(tx, DEVICE_ID, &id)?;
    put(tx, REGISTER_CODE, &codes::register_code())?;
    let name = std::env::var("COMPUTERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Register".into());
    put(tx, DEVICE_NAME, &name)?;
    remember_device(tx, &id, &name)?;
    Ok(id)
}

pub fn remember_device(tx: &Connection, id: &str, name: &str) -> Result<()> {
    tx.execute("INSERT INTO devices(id, name) VALUES (?1, ?2) ON CONFLICT DO UPDATE SET name = excluded.name", [id, name])?;
    Ok(())
}

/// Tells the other registers what this one is called.
pub fn announce_device(tx: &Connection, device_id: &str) -> Result<()> {
    let name: String = get(tx, DEVICE_NAME)?.unwrap_or_default();
    record_changed(tx, device_id, Map::from_iter([(format!("{DEVICE_PREFIX}{device_id}"), name.into())]))
}

pub fn apply_store_fields(tx: &Connection, fields: &Map<String, Value>, hlc: &str) -> Result<()> {
    for (key, value) in fields {
        if let Some(id) = key.strip_prefix(DEVICE_PREFIX) {
            let name = value.as_str().map(str::trim).filter(|n| !n.is_empty() && !id.is_empty());
            if let Some(name) = name {
                if clock::wins(tx, STORE, "", key, hlc)? {
                    remember_device(tx, id, name)?;
                }
            }
        } else if let Some(value) = store_value(key, value) {
            if clock::wins(tx, STORE, "", key, hlc)? {
                put(tx, key, &value)?;
            }
        }
    }
    Ok(())
}

/// Forgets this register's say in the shared settings, so the server's win whatever their
/// age. The current values stay in use until then, except the template: it is the one
/// setting the server may never have been given.
pub fn drop_shared(tx: &Connection) -> Result<()> {
    tx.execute("DELETE FROM sync_events WHERE json_extract(op, '$.type') = 'store_fields'", [])?;
    tx.execute("DELETE FROM field_clocks WHERE entity = ?1", [STORE])?;
    tx.execute("DELETE FROM settings WHERE key = 'template'", [])?;
    Ok(())
}

/// The value in its stored form, or None for unknown fields and values that break the rules.
fn store_value(key: &str, value: &Value) -> Option<Value> {
    fn checked<T: DeserializeOwned, U: Serialize>(value: &Value, rule: impl Fn(T) -> ApiResult<U>) -> Option<Value> {
        serde_json::to_value(rule(T::deserialize(value).ok()?).ok()?).ok()
    }
    match key {
        "store_name" => checked(value, |v: String| rules::store_name(&v)),
        "currency" => checked(value, |v: Currency| rules::currency(&v)),
        "default_low_stock_threshold" => checked(value, |v| rules::threshold(key, v)),
        "default_tax_rate_bp" => checked(value, |v| rules::tax(key, v)),
        "template" => checked(value, |v: ReceiptTemplate| rules::template(&v)),
        _ => None,
    }
}

/// Logs the fields that differ from what is known. A field nobody ever set counts as
/// different even when it equals the default, so choosing the default is still a choice.
fn record_changed(tx: &Connection, device_id: &str, mut fields: Map<String, Value>) -> Result<()> {
    let mut same = Vec::new();
    for (key, value) in &fields {
        let set_before: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM field_clocks WHERE entity = ?1 AND entity_id = '' AND field = ?2)",
            [STORE, key],
            |r| r.get(0),
        )?;
        let current: Option<Value> = match key.strip_prefix(DEVICE_PREFIX) {
            Some(id) => tx.query_row("SELECT name FROM devices WHERE id = ?1", [id], |r| r.get(0)).optional()?.map(Value::String),
            None => get(tx, key)?,
        };
        if set_before && current.as_ref() == Some(value) {
            same.push(key.clone());
        }
    }
    for key in same {
        fields.remove(&key);
    }
    if fields.is_empty() {
        return Ok(());
    }
    events::record(tx, device_id, SyncOp::StoreFields { fields })
}

fn set_field(fields: &mut Map<String, Value>, key: &str, value: impl Serialize) -> Result<()> {
    fields.insert(key.into(), serde_json::to_value(value)?);
    Ok(())
}

fn setup_fields(args: &SetupArgs) -> Result<Map<String, Value>> {
    let mut shared = Map::new();
    set_field(&mut shared, "store_name", rules::store_name(&args.store_name)?)?;
    set_field(&mut shared, "currency", rules::currency(&args.currency)?)?;
    let key = "default_low_stock_threshold";
    set_field(&mut shared, key, rules::threshold(key, args.default_low_stock_threshold)?)?;
    let key = "default_tax_rate_bp";
    set_field(&mut shared, key, rules::tax(key, args.default_tax_rate_bp)?)?;
    Ok(shared)
}

impl Store {
    /// Finds mistakes in the wizard's answers before anything is connected or saved.
    pub fn check_setup(&self, args: &SetupArgs) -> ApiResult<()> {
        setup_fields(args)?;
        Ok(())
    }

    pub fn settings(&self) -> ApiResult<Settings> {
        self.read(load)
    }

    pub fn update_settings(&self, patch: &SettingsPatch) -> ApiResult<Settings> {
        self.write(|tx| {
            let mut shared = Map::new();
            if let Some(v) = &patch.store_name {
                set_field(&mut shared, "store_name", rules::store_name(v)?)?;
            }
            if let Some(v) = &patch.currency {
                let currency = rules::currency(v)?;
                items::rescale_prices(tx, self.device(), load(tx)?.currency.decimals, currency.decimals, &HashSet::new())?;
                set_field(&mut shared, "currency", currency)?;
            }
            if let Some(v) = patch.default_low_stock_threshold {
                let key = "default_low_stock_threshold";
                set_field(&mut shared, key, rules::threshold(key, v)?)?;
            }
            if let Some(v) = patch.default_tax_rate_bp {
                let key = "default_tax_rate_bp";
                set_field(&mut shared, key, rules::tax(key, v)?)?;
            }
            if let Some(v) = &patch.template {
                set_field(&mut shared, "template", rules::template(v)?)?;
            }
            record_changed(tx, self.device(), shared)?;

            if let Some(v) = &patch.device_name {
                put(tx, DEVICE_NAME, &rules::required(DEVICE_NAME, v, "Enter a name for this register.")?)?;
                announce_device(tx, self.device())?;
            }
            if let Some(v) = patch.lookup_enabled {
                put(tx, "lookup_enabled", &v)?;
            }
            if let Some(v) = patch.auto_print {
                put(tx, "auto_print", &v)?;
            }
            if let Some(v) = patch.theme {
                put(tx, "theme", &v)?;
            }
            if patch.receipt_printer.is_some() || patch.clear_receipt_printer == Some(true) {
                put(tx, "receipt_printer", &patch.receipt_printer)?;
            }
            if patch.label_printer.is_some() || patch.clear_label_printer == Some(true) {
                put(tx, "label_printer", &patch.label_printer)?;
            }
            load(tx)
        })
    }

    /// Finishes the first-launch wizard. With a server, `inv_sync::connect` ran before this.
    /// Without one the store ends up local, even if an earlier try had connected; coming
    /// back to that server later counts as joining it.
    pub fn complete_setup(&self, args: &SetupArgs) -> ApiResult<Settings> {
        self.write(|tx| {
            let shared = setup_fields(args)?;
            if args.server.is_none() && sync_state::server_store_id(tx)?.is_some() {
                self.start_generation();
                sync_state::forget_server(tx)?;
                sync_state::forget_progress(tx)?;
                tx.execute("UPDATE sync_cursor SET server_store_id = NULL, last_synced_at = NULL", [])?;
            }
            record_changed(tx, self.device(), shared)?;
            if args.receipt_printer.is_some() {
                put(tx, "receipt_printer", &args.receipt_printer)?;
            }
            put(tx, "setup_complete", &true)?;
            load(tx)
        })
    }
}
