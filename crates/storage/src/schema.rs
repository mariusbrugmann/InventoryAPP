use crate::error::Result;
use inv_core::ApiError;
use rusqlite::{Connection, TransactionBehavior};

/// "INVT". Marks a file as ours, so a restore can refuse any other SQLite database.
const APPLICATION_ID: i32 = 0x494E_5654;

/// Entry `n` upgrades a database from `user_version` n to n + 1. Never edit a shipped entry.
const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;

-- `name` is '' for a placeholder: stock arrived before the item itself. Hidden until named.
-- `search` is the lower-cased name, brand, sku and barcode, one per line, name first.
CREATE TABLE items(
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL DEFAULT '',
  sku TEXT NOT NULL DEFAULT '',
  barcode TEXT,
  brand TEXT NOT NULL DEFAULT '',
  category TEXT NOT NULL DEFAULT '',
  unit TEXT NOT NULL DEFAULT '',
  price_minor INTEGER NOT NULL DEFAULT 0,
  tax_rate_bp INTEGER,
  low_stock_threshold INTEGER,
  archived INTEGER NOT NULL DEFAULT 0,
  quantity INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  search TEXT NOT NULL DEFAULT ''
);
CREATE INDEX items_barcode ON items(barcode) WHERE barcode IS NOT NULL;
CREATE INDEX items_sku ON items(sku COLLATE NOCASE);

CREATE TABLE stock_movements(
  id TEXT PRIMARY KEY,
  item_id TEXT NOT NULL REFERENCES items(id),
  delta INTEGER NOT NULL,
  reason TEXT NOT NULL,
  note TEXT,
  receipt_id TEXT,
  device_id TEXT NOT NULL,
  at INTEGER NOT NULL
);
CREATE INDEX stock_movements_item ON stock_movements(item_id, at);

CREATE TABLE receipts(
  id TEXT PRIMARY KEY,
  number TEXT NOT NULL,
  register_code TEXT NOT NULL,
  seq INTEGER NOT NULL,
  issued_at INTEGER NOT NULL,
  total_minor INTEGER NOT NULL,
  body TEXT NOT NULL,
  search TEXT NOT NULL,
  UNIQUE(register_code, seq, id)
);
CREATE INDEX receipts_issued ON receipts(issued_at);

-- Separate from receipts so that a void may arrive before its receipt.
CREATE TABLE receipt_voids(receipt_id TEXT PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;

CREATE TABLE receipt_counter(register_code TEXT PRIMARY KEY, last_seq INTEGER NOT NULL) WITHOUT ROWID;

CREATE TABLE sync_events(
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id TEXT NOT NULL UNIQUE,
  device_id TEXT NOT NULL,
  hlc TEXT NOT NULL,
  op TEXT NOT NULL,
  pushed INTEGER NOT NULL
);
CREATE INDEX sync_events_hlc ON sync_events(hlc);
CREATE INDEX sync_events_pending ON sync_events(seq) WHERE pushed = 0;

CREATE TABLE field_clocks(
  entity TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  field TEXT NOT NULL,
  hlc TEXT NOT NULL,
  PRIMARY KEY(entity, entity_id, field)
) WITHOUT ROWID;

CREATE TABLE sync_cursor(
  id INTEGER PRIMARY KEY CHECK(id = 1),
  server_store_id TEXT,
  cursor INTEGER NOT NULL DEFAULT 0,
  last_synced_at INTEGER
);
INSERT INTO sync_cursor(id) VALUES (1);

CREATE TABLE devices(id TEXT PRIMARY KEY, name TEXT NOT NULL) WITHOUT ROWID;
"#];

fn version(conn: &Connection) -> Result<usize> {
    Ok(conn.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize)
}

fn application_id(conn: &Connection) -> Result<i32> {
    Ok(conn.pragma_query_value(None, "application_id", |r| r.get(0))?)
}

/// Refuses files written by a newer version of the app and databases of other programs.
pub fn check(conn: &Connection) -> Result<()> {
    let version = version(conn)?;
    if application_id(conn)? != APPLICATION_ID {
        return Err(ApiError::invalid("path", "That file is not a store from this app. Choose another file.").into());
    }
    if version > MIGRATIONS.len() {
        return Err(ApiError::invalid(
            "path",
            "This store was saved by a newer version of the app. Update the app, then try again.",
        )
        .into());
    }
    Ok(())
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let empty = tx.query_row("SELECT COUNT(*) = 0 FROM sqlite_schema", [], |r| r.get(0))?;
    if empty {
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
    }
    check(&tx)?;
    for (n, sql) in MIGRATIONS.iter().enumerate().skip(version(&tx)?) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", n as i64 + 1)?;
    }
    tx.commit()?;
    Ok(())
}
