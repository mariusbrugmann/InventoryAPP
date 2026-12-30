use inv_core::codes::{random_code, register_code};
use inv_core::hlc::Hlc;
use inv_core::now_ms;
use inv_core::sync::{PushResponse, RegisterRequest, RegisterResponse};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const APPLICATION_ID: i32 = 0x494E_5653; // "INVS"

/// `cursor` is assigned while the write lock is held, so numbers become visible in order
/// and a reader can never step over an event that is still being written.
const SCHEMA: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE devices(device_id TEXT PRIMARY KEY, name TEXT NOT NULL, register_code TEXT NOT NULL UNIQUE) WITHOUT ROWID;
CREATE TABLE events(
  cursor INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id TEXT NOT NULL UNIQUE,
  device_id TEXT NOT NULL,
  hlc TEXT NOT NULL,
  op TEXT NOT NULL,
  store_name TEXT
);
CREATE INDEX events_hlc ON events(hlc);
CREATE INDEX events_store_name ON events(hlc) WHERE store_name IS NOT NULL;
";

/// A clock further ahead than this belongs to a PC with the wrong date.
const MAX_AHEAD_MS: i64 = 10 * 60 * 1000;
const MAX_PAGE_EVENTS: i64 = 1000;
/// Events carry logos, so a page is limited by size too.
const MAX_PAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Sql(#[from] rusqlite::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("this file is a database, but not one made by inv-sync-server")]
    ForeignFile,
    #[error("the token is empty")]
    EmptyToken,
}

type Result<T> = std::result::Result<T, Error>;

/// Like `SyncEvent`, with the operation left unread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawEvent {
    pub event_id: String,
    pub device_id: String,
    pub hlc: String,
    pub op: Value,
}

#[derive(Debug, Deserialize)]
pub struct RawPush {
    pub events: Vec<RawEvent>,
}

/// `PullResponse` with raw events.
#[derive(Debug, Serialize)]
pub struct RawPull {
    pub events: Vec<RawEvent>,
    pub cursor: i64,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
pub struct StoreInfo {
    pub store_id: String,
    pub store_name: Option<String>,
}

pub struct EventLog {
    conn: Mutex<Connection>,
    store_id: String,
    token: String,
}

impl EventLog {
    /// Without a token, one is generated on the first run and reused after that.
    pub fn open(path: &Path, token: Option<String>) -> Result<EventLog> {
        let mut conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        prepare(&mut conn)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let store_id = meta_or(&conn, "store_id", || uuid::Uuid::new_v4().to_string())?;
        let token = match token.map(|t| t.trim().to_owned()) {
            Some(t) if t.is_empty() => return Err(Error::EmptyToken),
            Some(t) => t,
            None => meta_or(&conn, "token", generate_token)?,
        };
        Ok(EventLog { conn: Mutex::new(conn), store_id, token })
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn store_info(&self) -> Result<StoreInfo> {
        let sql = "SELECT store_name FROM events WHERE store_name IS NOT NULL ORDER BY hlc DESC LIMIT 1";
        let store_name = self.lock().query_row(sql, [], |r| r.get(0)).optional()?;
        Ok(StoreInfo { store_id: self.store_id.clone(), store_name })
    }

    /// A device keeps the first code it was given here for good: receipts already carry it.
    pub(crate) fn register(&self, request: &RegisterRequest) -> Result<RegisterResponse> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let known: Option<String> = tx
            .query_row("SELECT register_code FROM devices WHERE device_id = ?1", [&request.device_id], |r| r.get(0))
            .optional()?;
        let register_code = match known {
            Some(code) => {
                tx.execute("UPDATE devices SET name = ?2 WHERE device_id = ?1", [&request.device_id, &request.name])?;
                code
            }
            None => {
                let code = free_code(&tx, &request.register_code)?;
                tx.execute(
                    "INSERT INTO devices(device_id, name, register_code) VALUES (?1, ?2, ?3)",
                    [&request.device_id, &request.name, &code],
                )?;
                code
            }
        };
        tx.commit()?;
        Ok(RegisterResponse { store_id: self.store_id.clone(), register_code })
    }

    pub(crate) fn push(&self, events: &[RawEvent]) -> Result<PushResponse> {
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut accepted = 0;
        for event in events {
            if is_known(&tx, &event.event_id)? {
                continue;
            }
            tx.prepare_cached("INSERT INTO events(event_id, device_id, hlc, op, store_name) VALUES (?1, ?2, ?3, ?4, ?5)")?
                .execute(params![
                    event.event_id,
                    event.device_id,
                    fair_clock(&tx, event)?,
                    serde_json::to_string(&event.op)?,
                    store_name(&event.op),
                ])?;
            accepted += 1;
        }
        tx.commit()?;
        Ok(PushResponse { accepted, duplicates: events.len() - accepted })
    }

    pub(crate) fn pull(&self, after: i64, limit: i64) -> Result<RawPull> {
        let limit = limit.clamp(1, MAX_PAGE_EVENTS);
        let conn = self.lock();
        let mut stmt =
            conn.prepare_cached("SELECT cursor, event_id, device_id, hlc, op FROM events WHERE cursor > ?1 ORDER BY cursor LIMIT ?2")?;
        let mut rows = stmt.query([after, limit + 1])?;
        let mut page = RawPull { events: Vec::new(), cursor: after, has_more: false };
        let mut bytes = 0;
        while let Some(row) = rows.next()? {
            let op: String = row.get(4)?;
            bytes += op.len();
            let full = page.events.len() as i64 == limit || bytes > MAX_PAGE_BYTES;
            if full && !page.events.is_empty() {
                page.has_more = true;
                break;
            }
            page.cursor = row.get(0)?;
            page.events.push(RawEvent {
                event_id: row.get(1)?,
                device_id: row.get(2)?,
                hlc: row.get(3)?,
                op: serde_json::from_str(&op)?,
            });
        }
        Ok(page)
    }
}

fn prepare(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let id: i32 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
    if id != APPLICATION_ID {
        if !tx.query_row("SELECT COUNT(*) = 0 FROM sqlite_schema", [], |r| r.get(0))? {
            return Err(Error::ForeignFile);
        }
        tx.execute_batch(SCHEMA)?;
        tx.pragma_update(None, "application_id", APPLICATION_ID)?;
        tx.pragma_update(None, "user_version", 1)?;
    }
    tx.commit()?;
    Ok(())
}

fn meta_or(conn: &Connection, key: &str, make: impl FnOnce() -> String) -> Result<String> {
    let stored = conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?;
    if let Some(value) = stored {
        return Ok(value);
    }
    let value = make();
    conn.execute("INSERT INTO meta(key, value) VALUES (?1, ?2)", [key, &value])?;
    Ok(value)
}

/// 120 bits, in groups that can be typed on another PC.
fn generate_token() -> String {
    [(); 4].map(|()| random_code(6)).join("-")
}

fn is_known(conn: &Connection, event_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM events WHERE event_id = ?1)")?
        .query_row([event_id], |r| r.get(0))?)
}

/// The event's own clock, unless it is unreadable or from a PC whose date is ahead. Then it
/// becomes the newest here, which is what it was meant to be, and later edits can still win.
fn fair_clock(conn: &Connection, event: &RawEvent) -> Result<String> {
    let limit = now_ms() + MAX_AHEAD_MS;
    if Hlc::parse(&event.hlc).is_some_and(|c| c.ms <= limit) {
        return Ok(event.hlc.clone());
    }
    let newest: Option<String> = conn.query_row("SELECT MAX(hlc) FROM events", [], |r| r.get(0))?;
    let device = if event.device_id.is_empty() { "unknown" } else { &event.device_id };
    Ok(Hlc::after(newest.as_deref().and_then(Hlc::parse).as_ref(), now_ms(), device).to_string())
}

fn store_name(op: &Value) -> Option<&str> {
    if op.get("type")?.as_str()? != "store_fields" {
        return None;
    }
    op.get("fields")?.get("store_name")?.as_str().filter(|name| !name.trim().is_empty())
}

fn free_code(conn: &Connection, wanted: &str) -> Result<String> {
    let taken = |code: &str| {
        conn.query_row("SELECT EXISTS(SELECT 1 FROM devices WHERE register_code = ?1)", [code], |r| r.get::<_, bool>(0))
    };
    let usable = (2..=4).contains(&wanted.len()) && wanted.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if usable && !taken(wanted)? {
        return Ok(wanted.to_owned());
    }
    for _ in 0..64 {
        let code = register_code();
        if !taken(&code)? {
            return Ok(code);
        }
    }
    // Nearly every two-character code is in use.
    loop {
        let code = random_code(4);
        if !taken(&code)? {
            return Ok(code);
        }
    }
}
