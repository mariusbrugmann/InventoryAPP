//! The event log. A local write and a remote event take the same path: log it, apply it.
//! That is what makes every register reach the same state.

use crate::clock;
use crate::error::Result;
use crate::{items, receipts, settings, stock};
use inv_core::new_id;
use inv_core::sync::{SyncEvent, SyncOp};
use rusqlite::{params, Connection, OptionalExtension};

/// Logs and applies a change made on this register.
pub fn record(tx: &Connection, device_id: &str, op: SyncOp) -> Result<()> {
    let hlc = clock::next(tx, device_id)?.to_string();
    let event = SyncEvent { event_id: new_id(), device_id: device_id.into(), hlc, op };
    append(tx, &event, false)?;
    apply(tx, &event)
}

/// Logs and applies an event from the server. False if this register already had it.
pub fn receive(tx: &Connection, event: &SyncEvent) -> Result<bool> {
    let known: Option<String> = tx
        .prepare_cached("SELECT hlc FROM sync_events WHERE event_id = ?1")?
        .query_row([&event.event_id], |r| r.get(0))
        .optional()?;
    if let Some(ours) = known {
        if ours != event.hlc && clock::sane(&event.hlc).is_some() {
            adopt_clock(tx, &event.event_id, &ours, &event.hlc)?;
        }
        // The server has it, even if the reply to our push never arrived.
        tx.prepare_cached("UPDATE sync_events SET pushed = 1 WHERE event_id = ?1 AND pushed = 0")?
            .execute([&event.event_id])?;
        return Ok(false);
    }
    let hlc = clock::accept(tx, &event.hlc, &event.device_id)?.to_string();
    let event = SyncEvent { hlc, ..event.clone() };
    append(tx, &event, true)?;
    apply(tx, &event)?;
    Ok(true)
}

/// The server re-stamped one of our events because this PC's clock ran ahead. Taking over
/// its clock lets later edits from other registers win here as they do everywhere else.
fn adopt_clock(tx: &Connection, event_id: &str, ours: &str, theirs: &str) -> Result<()> {
    tx.execute("UPDATE sync_events SET hlc = ?2 WHERE event_id = ?1", [event_id, theirs])?;
    tx.execute("UPDATE field_clocks SET hlc = ?2 WHERE hlc = ?1", [ours, theirs])?;
    items::redate(tx, theirs)
}

fn append(tx: &Connection, event: &SyncEvent, pushed: bool) -> Result<()> {
    tx.prepare_cached("INSERT INTO sync_events(event_id, device_id, hlc, op, pushed) VALUES (?1, ?2, ?3, ?4, ?5)")?
        .execute(params![event.event_id, event.device_id, event.hlc, serde_json::to_string(&event.op)?, pushed])?;
    Ok(())
}

/// Values that break the rules are skipped, so one bad event cannot block a sync.
fn apply(tx: &Connection, event: &SyncEvent) -> Result<()> {
    match &event.op {
        SyncOp::ItemFields { item_id, fields } => items::apply_fields(tx, item_id, fields, &event.hlc),
        SyncOp::StockDelta { .. } => stock::apply_delta(tx, event),
        SyncOp::ReceiptIssued { receipt } => receipts::apply_issued(tx, receipt),
        SyncOp::ReceiptVoided { receipt_id, at } => receipts::apply_voided(tx, receipt_id, *at),
        SyncOp::StoreFields { fields } => settings::apply_store_fields(tx, fields, &event.hlc),
    }
}
