use crate::error::Result;
use inv_core::hlc::Hlc;
use inv_core::now_ms;
use rusqlite::{params, Connection};

/// Start of the year this app was first released. A PC with a dead clock battery wakes up
/// years behind this, and must not mistake everyone else's clock for the broken one.
const EARLIEST_NOW: i64 = 1_767_225_600_000; // 2026-01-01

/// The server already re-stamps clocks that run ahead of its own. This is the last defence
/// against a value that would beat every edit for years.
const MAX_AHEAD_MS: i64 = 2 * 366 * 24 * 3600 * 1000;

/// Later than every event this register has written or seen.
pub fn next(conn: &Connection, device_id: &str) -> Result<Hlc> {
    after_newest(conn, now_ms(), device_id)
}

/// A usable clock for a remote event: its own, or "the newest so far" when that is
/// unreadable or absurdly far ahead.
pub fn accept(conn: &Connection, hlc: &str, device_id: &str) -> Result<Hlc> {
    match sane(hlc) {
        Some(clock) => Ok(clock),
        None => after_newest(conn, now_ms().max(EARLIEST_NOW), device_id),
    }
}

pub fn sane(hlc: &str) -> Option<Hlc> {
    Hlc::parse(hlc).filter(|c| c.ms <= now_ms().max(EARLIEST_NOW) + MAX_AHEAD_MS)
}

fn after_newest(conn: &Connection, now: i64, device_id: &str) -> Result<Hlc> {
    let newest: Option<String> = conn.query_row("SELECT MAX(hlc) FROM sync_events", [], |r| r.get(0))?;
    Ok(Hlc::after(newest.as_deref().and_then(Hlc::parse).as_ref(), now, device_id))
}

/// Records `hlc` as the field's clock if it is the newest. False = an older write, ignore it.
pub fn wins(conn: &Connection, entity: &str, entity_id: &str, field: &str, hlc: &str) -> Result<bool> {
    let changed = conn
        .prepare_cached(
            "INSERT INTO field_clocks(entity, entity_id, field, hlc) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET hlc = excluded.hlc WHERE excluded.hlc > field_clocks.hlc",
        )?
        .execute(params![entity, entity_id, field, hlc])?;
    Ok(changed == 1)
}
