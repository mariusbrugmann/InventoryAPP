//! CSV for Excel in the Nordics: semicolons, decimal commas, and a BOM so æøå survive.

use crate::error::Result;
use crate::{items, receipts, settings, Store};
use inv_core::*;
use serde::Serialize;
use time::{macros::format_description, OffsetDateTime, UtcOffset};

const BOM: &str = "\u{feff}";

/// Quoted. A leading `'` stops Excel from running a product name as a formula.
fn text(value: &str) -> String {
    let guard = if value.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) { "'" } else { "" };
    format!("\"{guard}{}\"", value.replace('"', "\"\""))
}

fn money(currency: &Currency, minor: i64) -> String {
    currency.format_plain(minor).replace('.', "")
}

/// Local time, or UTC where the system will not say.
fn date(at: Millis) -> String {
    let format = format_description!("[year]-[month]-[day] [hour]:[minute]");
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000_000)
        .map(|t| t.to_offset(UtcOffset::local_offset_at(t).unwrap_or(UtcOffset::UTC)))
        .ok()
        .and_then(|t| t.format(format).ok())
        .unwrap_or_default()
}

fn label(choice: impl Serialize) -> Result<String> {
    Ok(serde_json::to_value(choice)?.as_str().unwrap_or_default().replace('_', " "))
}

fn row(out: &mut String, cells: &[String]) {
    out.push_str(&cells.join(";"));
    out.push_str("\r\n");
}

fn header(names: &[&str]) -> String {
    let mut out = BOM.to_owned();
    row(&mut out, &names.iter().map(|n| text(n)).collect::<Vec<_>>());
    out
}

impl Store {
    pub fn inventory_csv(&self) -> ApiResult<String> {
        self.read(|c| {
            let currency = settings::load(c)?.currency;
            let mut out = header(&[
                "Name", "SKU", "Barcode", "Brand", "Category", "Unit", "Price", "Currency", "Quantity", "Status", "Created",
            ]);
            for i in items::all(c)? {
                row(
                    &mut out,
                    &[
                        text(&i.name),
                        text(&i.sku),
                        text(i.barcode.as_deref().unwrap_or_default()),
                        text(&i.brand),
                        text(&i.category),
                        text(&i.unit),
                        money(&currency, i.price_minor),
                        text(&currency.code),
                        i.quantity.to_string(),
                        text(&label(i.status)?),
                        text(&date(i.created_at)),
                    ],
                );
            }
            Ok(out)
        })
    }

    pub fn receipts_csv(&self) -> ApiResult<String> {
        self.read(|c| {
            let mut out = header(&["Number", "Date", "Total", "Tax", "Currency", "Payment", "Items", "Note", "Voided"]);
            for r in receipts::select(c, "ORDER BY r.issued_at, r.seq, r.id", Vec::new())? {
                let items = r.lines.iter().map(|l| format!("{} x {}", l.quantity, l.name)).collect::<Vec<_>>().join(", ");
                row(
                    &mut out,
                    &[
                        text(&r.number),
                        text(&date(r.issued_at)),
                        money(&r.currency, r.total_minor),
                        money(&r.currency, r.taxes.iter().map(|t| t.tax_minor).sum()),
                        text(&r.currency.code),
                        text(&label(r.payment)?),
                        text(&items),
                        text(r.note.as_deref().unwrap_or_default()),
                        text(&r.voided_at.map(date).unwrap_or_default()),
                    ],
                );
            }
            Ok(out)
        })
    }
}
