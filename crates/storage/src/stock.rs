use crate::error::Result;
use crate::{events, items, rules, text, Store};
use inv_core::sync::{SyncEvent, SyncOp};
use inv_core::*;
use rusqlite::{params, Connection};
use serde::Deserialize;

/// A change of stock before it becomes an event.
pub struct Movement<'a> {
    pub id: String,
    pub item_id: &'a str,
    pub delta: i64,
    pub reason: StockReason,
    pub note: Option<String>,
    pub receipt_id: Option<&'a str>,
}

pub fn record(tx: &Connection, device_id: &str, m: Movement) -> Result<()> {
    events::record(
        tx,
        device_id,
        SyncOp::StockDelta {
            movement_id: m.id,
            item_id: m.item_id.into(),
            delta: m.delta,
            reason: m.reason,
            note: m.note,
            receipt_id: m.receipt_id.map(Into::into),
            at: now_ms(),
        },
    )
}

/// The movement id is the guard: a delta that is already there does not count again.
pub fn apply_delta(tx: &Connection, event: &SyncEvent) -> Result<()> {
    let SyncOp::StockDelta { movement_id, item_id, delta, reason, note, receipt_id, at } = &event.op else {
        return Ok(());
    };
    if movement_id.is_empty() || item_id.is_empty() || rules::quantity("delta", *delta).is_err() {
        return Ok(());
    }
    items::ensure(tx, item_id, *at)?;
    let reason = reason_text(*reason)?;
    let inserted = tx
        .prepare_cached(
            "INSERT OR IGNORE INTO stock_movements(id, item_id, delta, reason, note, receipt_id, device_id, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![movement_id, item_id, delta, reason, note, receipt_id, event.device_id, at])?;
    if inserted == 0 {
        // Two registers voided the same receipt. The later one is kept, whichever arrived
        // first, so both show the same history.
        tx.prepare_cached(
            "UPDATE stock_movements SET at = ?2, device_id = ?3 WHERE id = ?1 AND (at, device_id) < (?2, ?3)",
        )?
        .execute(params![movement_id, at, event.device_id])?;
    }
    let counted = if inserted == 1 { *delta } else { 0 };
    tx.prepare_cached("UPDATE items SET quantity = quantity + ?2, updated_at = MAX(updated_at, ?3) WHERE id = ?1")?
        .execute(params![item_id, counted, at])?;
    Ok(())
}

fn reason_text(reason: StockReason) -> Result<String> {
    Ok(serde_json::to_value(reason)?.as_str().unwrap_or_default().to_owned())
}

fn reason_from(text: String) -> Result<StockReason> {
    Ok(StockReason::deserialize(serde_json::Value::String(text))?)
}

impl Store {
    /// A count that finds what was expected changes nothing and is not an error.
    pub fn adjust_stock(&self, args: &StockAdjustArgs) -> ApiResult<Item> {
        self.write(|tx| {
            let delta = rules::quantity("delta", args.delta)?;
            let item = items::live(tx, &args.item_id)?;
            if delta == 0 {
                if args.reason == StockReason::Count {
                    return Ok(item);
                }
                return Err(ApiError::invalid("delta", "Enter how many to add or remove.").into());
            }
            let note = text::optional(args.note.as_deref());
            let movement = Movement { id: new_id(), item_id: &item.id, delta, reason: args.reason, note, receipt_id: None };
            record(tx, self.device(), movement)?;
            items::live(tx, &item.id)
        })
    }

    /// Someone counted the shelf. Reading and correcting happen in one transaction, so a
    /// screen that is behind cannot turn a right count into a wrong one.
    pub fn count_stock(&self, item_id: &str, counted: i64) -> ApiResult<Item> {
        self.write(|tx| {
            let counted = rules::quantity("quantity", counted)?;
            let item = items::live(tx, item_id)?;
            let delta = counted.saturating_sub(item.quantity);
            if delta != 0 {
                let delta = rules::quantity("quantity", delta)?;
                let reason = StockReason::Count;
                record(tx, self.device(), Movement { id: new_id(), item_id, delta, reason, note: None, receipt_id: None })?;
            }
            items::live(tx, item_id)
        })
    }

    /// Newest first.
    pub fn stock_history(&self, item_id: &str) -> ApiResult<Vec<StockMovement>> {
        self.read(|c| {
            let mut stmt = c.prepare_cached(
                "SELECT m.id, m.item_id, m.delta, m.reason, m.note, m.receipt_id, COALESCE(d.name, 'Another register'), m.at
                 FROM stock_movements m LEFT JOIN devices d ON d.id = m.device_id
                 WHERE m.item_id = ?1 ORDER BY m.at DESC, m.rowid DESC",
            )?;
            let mut rows = stmt.query([item_id])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                out.push(StockMovement {
                    id: r.get(0)?,
                    item_id: r.get(1)?,
                    delta: r.get(2)?,
                    reason: reason_from(r.get(3)?)?,
                    note: r.get(4)?,
                    receipt_id: r.get(5)?,
                    device_name: r.get(6)?,
                    at: r.get(7)?,
                });
            }
            Ok(out)
        })
    }
}
