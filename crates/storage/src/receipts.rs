use crate::error::Result;
use crate::stock::{self, Movement};
use crate::{events, items, rules, settings, text, Store};
use inv_core::money::tax_included;
use inv_core::sync::SyncOp;
use inv_core::*;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, Row};
use std::collections::BTreeMap;

const SELECT: &str = "SELECT r.body, v.at FROM receipts r LEFT JOIN receipt_voids v ON v.receipt_id = r.id";

pub fn apply_issued(tx: &Connection, receipt: &Receipt) -> Result<()> {
    if !rules::is_sound_receipt(receipt) {
        return Ok(());
    }
    let mut words = vec![receipt.number.as_str(), receipt.note.as_deref().unwrap_or_default()];
    words.extend(receipt.lines.iter().map(|l| l.name.as_str()));
    tx.prepare_cached(
        "INSERT OR IGNORE INTO receipts(id, number, register_code, seq, issued_at, total_minor, body, search)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?
    .execute(params![
        receipt.id,
        receipt.number,
        receipt.register_code,
        receipt.seq,
        receipt.issued_at,
        receipt.total_minor,
        serde_json::to_string(receipt)?,
        text::fold(&words),
    ])?;
    raise_counter(tx, &receipt.register_code, receipt.seq)?;
    if let Some(at) = receipt.voided_at {
        apply_voided(tx, &receipt.id, at)?;
    }
    Ok(())
}

/// Two registers may void one receipt; the earliest time stands on both.
pub fn apply_voided(tx: &Connection, receipt_id: &str, at: i64) -> Result<()> {
    tx.prepare_cached("INSERT INTO receipt_voids(receipt_id, at) VALUES (?1, ?2) ON CONFLICT DO UPDATE SET at = MIN(at, excluded.at)")?
        .execute(params![receipt_id, at])?;
    Ok(())
}

/// The counter never falls behind a receipt that exists, whoever brought it here.
pub fn raise_counter(tx: &Connection, register_code: &str, seq: i64) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO receipt_counter(register_code, last_seq) VALUES (?1, ?2)
         ON CONFLICT DO UPDATE SET last_seq = MAX(last_seq, excluded.last_seq)",
    )?
    .execute(params![register_code, seq])?;
    Ok(())
}

fn next_seq(tx: &Connection, register_code: &str) -> Result<i64> {
    Ok(tx.query_row(
        "INSERT INTO receipt_counter(register_code, last_seq) VALUES (?1, 1)
         ON CONFLICT DO UPDATE SET last_seq = last_seq + 1 RETURNING last_seq",
        [register_code],
        |r| r.get(0),
    )?)
}

fn load(conn: &Connection, id: &str) -> Result<Receipt> {
    select(conn, "WHERE r.id = ?", vec![id.to_owned().into()])?
        .pop()
        .ok_or_else(|| ApiError::not_found("That receipt was not found.").into())
}

fn from_row(row: &Row) -> Result<Receipt> {
    let mut receipt: Receipt = serde_json::from_str(&row.get::<_, String>(0)?)?;
    receipt.voided_at = row.get(1)?;
    Ok(receipt)
}

pub fn select(conn: &Connection, rest: &str, args: Vec<Sql>) -> Result<Vec<Receipt>> {
    let mut stmt = conn.prepare_cached(&format!("{SELECT} {rest}"))?;
    let mut rows = stmt.query(params_from_iter(args))?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        out.push(from_row(row)?);
    }
    Ok(out)
}

/// Same item at the same price becomes one line, in the order first scanned.
fn merge(lines: &[SaleLine]) -> ApiResult<Vec<SaleLine>> {
    if lines.is_empty() {
        return Err(ApiError::invalid("lines", "Add at least one item to the sale."));
    }
    let mut merged: Vec<SaleLine> = Vec::new();
    for line in lines {
        if line.quantity <= 0 {
            return Err(ApiError::invalid("quantity", "Every line needs a quantity of at least 1."));
        }
        rules::price("unit_price_minor", line.unit_price_minor)?;
        match merged.iter_mut().find(|m| m.item_id == line.item_id && m.unit_price_minor == line.unit_price_minor) {
            Some(m) => m.quantity = m.quantity.saturating_add(line.quantity),
            None => merged.push(line.clone()),
        }
    }
    for line in &merged {
        rules::quantity("quantity", line.quantity)?;
    }
    Ok(merged)
}

fn too_large() -> ApiError {
    ApiError::invalid("lines", "The total is too large. Check the prices and quantities.")
}

fn price_lines(tx: &Connection, sale: &[SaleLine], default_rate: u32) -> Result<Vec<ReceiptLine>> {
    sale.iter()
        .map(|line| {
            let item = items::for_sale(tx, &line.item_id)?;
            Ok(ReceiptLine {
                item_id: item.id,
                name: item.name,
                quantity: line.quantity,
                unit_price_minor: line.unit_price_minor,
                total_minor: line.quantity.checked_mul(line.unit_price_minor).ok_or_else(too_large)?,
                tax_rate_bp: item.tax_rate_bp.unwrap_or(default_rate),
            })
        })
        .collect()
}

/// Tax is worked out per rate on the sum, so rounding happens once per rate.
fn totals(lines: &[ReceiptLine]) -> ApiResult<(Vec<TaxTotal>, i64)> {
    let mut by_rate: BTreeMap<u32, i64> = BTreeMap::new();
    let mut total = 0i64;
    for line in lines {
        total = total.checked_add(line.total_minor).ok_or_else(too_large)?;
        // Cannot overflow: no line is negative, so every group is at most the total.
        *by_rate.entry(line.tax_rate_bp).or_default() += line.total_minor;
    }
    let taxes = by_rate
        .into_iter()
        .map(|(rate_bp, gross_minor)| TaxTotal { rate_bp, gross_minor, tax_minor: tax_included(gross_minor, rate_bp) })
        .collect();
    Ok((taxes, total))
}

/// One movement per item. Its id is derived from the receipt, so a void made on two
/// registers yields the same movement and the stock comes back once.
fn move_stock(tx: &Connection, device_id: &str, receipt: &Receipt, reason: StockReason) -> Result<()> {
    let (label, sign) = if reason == StockReason::Void { ("void", 1) } else { ("sale", -1) };
    let mut per_item: BTreeMap<&str, i64> = BTreeMap::new();
    for line in &receipt.lines {
        *per_item.entry(&line.item_id).or_default() += line.quantity;
    }
    for (item_id, quantity) in per_item {
        let movement = Movement {
            id: format!("{}:{label}:{item_id}", receipt.id),
            item_id,
            delta: sign * quantity,
            reason,
            note: None,
            receipt_id: Some(&receipt.id),
        };
        stock::record(tx, device_id, movement)?;
    }
    Ok(())
}

impl Store {
    pub fn issue_receipt(&self, sale: &SaleDraft) -> ApiResult<Receipt> {
        self.write(|tx| {
            let settings = settings::load(tx)?;
            let lines = price_lines(tx, &merge(&sale.lines)?, settings.default_tax_rate_bp)?;
            let (taxes, total_minor) = totals(&lines)?;
            let seq = next_seq(tx, &settings.register_code)?;
            let receipt = Receipt {
                id: new_id(),
                number: format!("{}-{seq:05}", settings.register_code),
                register_code: settings.register_code,
                seq,
                issued_at: now_ms(),
                lines,
                taxes,
                total_minor,
                currency: settings.currency,
                payment: sale.payment,
                note: text::optional(sale.note.as_deref()),
                voided_at: None,
            };
            events::record(tx, self.device(), SyncOp::ReceiptIssued { receipt: receipt.clone() })?;
            move_stock(tx, self.device(), &receipt, StockReason::Sale)?;
            Ok(receipt)
        })
    }

    /// Voiding a voided receipt returns it unchanged.
    pub fn void_receipt(&self, id: &str) -> ApiResult<Receipt> {
        self.write(|tx| {
            let receipt = load(tx, id)?;
            if receipt.voided_at.is_some() {
                return Ok(receipt);
            }
            events::record(tx, self.device(), SyncOp::ReceiptVoided { receipt_id: id.into(), at: now_ms() })?;
            move_stock(tx, self.device(), &receipt, StockReason::Void)?;
            load(tx, id)
        })
    }

    pub fn receipt(&self, id: &str) -> ApiResult<Receipt> {
        self.read(|c| load(c, id))
    }

    /// Newest first. Searches number, item names and note.
    pub fn receipts(&self, query: &ReceiptQuery) -> ApiResult<ReceiptPage> {
        self.read(|c| {
            let mut scope = "WHERE 1".to_owned();
            let mut args = Vec::new();
            text::match_words(&query.search, &mut scope, &mut args);
            let total =
                c.query_row(&format!("SELECT COUNT(*) FROM receipts {scope}"), params_from_iter(args.clone()), |r| r.get(0))?;
            args.extend([i64::from(query.limit).into(), i64::from(query.offset).into()]);
            let page = format!("{scope} ORDER BY r.issued_at DESC, r.seq DESC, r.id LIMIT ? OFFSET ?");
            Ok(ReceiptPage { receipts: select(c, &page, args)?, total })
        })
    }
}
