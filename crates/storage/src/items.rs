use crate::error::Result;
use crate::stock::{self, Movement};
use crate::{clock, events, rules, settings, text, Store};
use inv_core::hlc::Hlc;
use inv_core::sync::SyncOp;
use inv_core::*;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::HashSet;

const RECENT_MS: i64 = 7 * 24 * 3600 * 1000;
const SKU_LEN: usize = 6;

const COLUMNS: &str = "id, name, sku, barcode, brand, category, unit, price_minor, tax_rate_bp, low_stock_threshold, \
                       quantity, created_at, updated_at";
const LIVE: &str = "archived = 0 AND name <> ''";

fn from_row(r: &Row, default_threshold: i64) -> rusqlite::Result<Item> {
    let quantity = r.get(10)?;
    let low_stock_threshold: Option<i64> = r.get(9)?;
    Ok(Item {
        id: r.get(0)?,
        name: r.get(1)?,
        sku: r.get(2)?,
        barcode: r.get(3)?,
        brand: r.get(4)?,
        category: r.get(5)?,
        unit: r.get(6)?,
        price_minor: r.get(7)?,
        tax_rate_bp: r.get(8)?,
        low_stock_threshold,
        quantity,
        status: StockStatus::of(quantity, low_stock_threshold.unwrap_or(default_threshold)),
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

/// `rest` follows `WHERE <live> AND`.
fn find(conn: &Connection, rest: &str, args: &[Sql]) -> Result<Vec<Item>> {
    let threshold = settings::default_threshold(conn)?;
    let mut stmt = conn.prepare_cached(&format!("SELECT {COLUMNS} FROM items WHERE {LIVE} AND {rest}"))?;
    let rows = stmt.query_map(params_from_iter(args), |r| from_row(r, threshold))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// An item that exists, has a name and is not archived.
pub fn live(conn: &Connection, id: &str) -> Result<Item> {
    find(conn, "id = ?", &[id.to_owned().into()])?
        .pop()
        .ok_or_else(|| ApiError::not_found("That item is no longer in the inventory.").into())
}

/// Like [`live`], for the till: names the item, so the cashier knows which line to remove.
pub fn for_sale(conn: &Connection, id: &str) -> Result<Item> {
    if let Some(item) = find(conn, "id = ?", &[id.to_owned().into()])?.pop() {
        return Ok(item);
    }
    let name: Option<String> =
        conn.query_row("SELECT name FROM items WHERE id = ?1 AND name <> ''", [id], |r| r.get(0)).optional()?;
    let what = name.map_or_else(|| "An item in this sale".into(), |n| format!("“{n}”"));
    Err(ApiError::not_found(format!("{what} was removed from the inventory. Take it off the sale and try again.")).into())
}

pub fn all(conn: &Connection) -> Result<Vec<Item>> {
    find(conn, "1 ORDER BY search, id", &[])
}

/// A hidden placeholder, so stock can be counted before the item's fields arrive.
pub fn ensure(tx: &Connection, id: &str, at: i64) -> Result<()> {
    tx.prepare_cached("INSERT OR IGNORE INTO items(id, created_at, updated_at) VALUES (?1, ?2, ?2)")?.execute(params![id, at])?;
    Ok(())
}

pub fn apply_fields(tx: &Connection, id: &str, fields: &Map<String, Value>, hlc: &str) -> Result<()> {
    let at = Hlc::parse(hlc).map_or_else(now_ms, |c| c.ms);
    if id.is_empty() {
        return Ok(());
    }
    ensure(tx, id, at)?;
    for (field, value) in fields {
        let Some((column, value)) = column(field, value) else { continue };
        if clock::wins(tx, "item", id, column, hlc)? {
            tx.prepare_cached(&format!("UPDATE items SET {column} = ?2 WHERE id = ?1"))?.execute(params![id, value])?;
        }
    }
    let words = tx.query_row("SELECT name, brand, sku, COALESCE(barcode, '') FROM items WHERE id = ?1", [id], |r| {
        Ok([r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?])
    })?;
    tx.prepare_cached("UPDATE items SET search = ?2, updated_at = MAX(updated_at, ?3) WHERE id = ?1")?
        .execute(params![id, text::fold(&words.each_ref().map(String::as_str)), at])?;
    Ok(())
}

/// Prices count minor units, so 49,50 is stored as 4950. When the currency gets fewer or
/// more decimals the stored numbers must follow, or 49,50 would become 4.950. Items in
/// `skip` already have a price in the new currency.
pub fn rescale_prices(tx: &Connection, device_id: &str, from: u8, to: u8, skip: &HashSet<String>) -> Result<()> {
    if from == to {
        return Ok(());
    }
    let factor = 10i64.pow(from.abs_diff(to).into());
    for item in all(tx)?.into_iter().filter(|i| i.price_minor != 0 && !skip.contains(&i.id)) {
        let price = if to > from {
            item.price_minor.saturating_mul(factor)
        } else {
            (item.price_minor + factor / 2) / factor
        };
        let price = rules::price("currency", price)?;
        let fields = Map::from_iter([("price_minor".to_owned(), price.into())]);
        events::record(tx, device_id, SyncOp::ItemFields { item_id: item.id, fields })?;
    }
    Ok(())
}

/// Works out `updated_at` again for items with a field whose clock was corrected to `hlc`.
pub fn redate(tx: &Connection, hlc: &str) -> Result<()> {
    tx.execute(
        "UPDATE items SET updated_at = MAX(
           (SELECT CAST(substr(MAX(hlc), 1, 13) AS INTEGER) FROM field_clocks WHERE entity = 'item' AND entity_id = items.id),
           COALESCE((SELECT MAX(at) FROM stock_movements WHERE item_id = items.id), 0))
         WHERE id IN (SELECT entity_id FROM field_clocks WHERE entity = 'item' AND hlc = ?1)",
        [hlc],
    )?;
    Ok(())
}

/// Column and value for a synced field. None for unknown fields and values that break the
/// rules; only names listed here ever reach SQL.
fn column(field: &str, value: &Value) -> Option<(&'static str, Sql)> {
    let words = |v: &Value| Some(Sql::from(v.as_str()?.trim().to_owned()));
    let or_null = |v: &Value, parse: &dyn Fn(&Value) -> Option<Sql>| if v.is_null() { Some(Sql::Null) } else { parse(v) };
    Some(match field {
        "name" => ("name", rules::required(field, value.as_str()?, "").ok()?.into()),
        "sku" => ("sku", words(value)?),
        "barcode" => ("barcode", or_null(value, &|v| Some(text::optional(Some(v.as_str()?)).into()))?),
        "brand" => ("brand", words(value)?),
        "category" => ("category", words(value)?),
        "unit" => ("unit", words(value)?),
        "price_minor" => ("price_minor", rules::price(field, value.as_i64()?).ok()?.into()),
        "tax_rate_bp" => (
            "tax_rate_bp",
            or_null(value, &|v| Some(i64::from(rules::tax(field, u32::deserialize(v).ok()?).ok()?).into()))?,
        ),
        "low_stock_threshold" => {
            ("low_stock_threshold", or_null(value, &|v| Some(rules::threshold(field, v.as_i64()?).ok()?.into()))?)
        }
        "archived" => ("archived", i64::from(value.as_bool()?).into()),
        "created_at" => ("created_at", value.as_i64().filter(|at| *at >= 0)?.into()),
        _ => return None,
    })
}

/// The draft's keys are the synced field names.
fn as_fields(draft: &ItemDraft) -> Result<Map<String, Value>> {
    match serde_json::to_value(draft)? {
        Value::Object(map) => Ok(map),
        _ => Ok(Map::new()),
    }
}

fn as_draft(item: &Item) -> ItemDraft {
    ItemDraft {
        name: item.name.clone(),
        sku: item.sku.clone(),
        barcode: item.barcode.clone(),
        brand: item.brand.clone(),
        category: item.category.clone(),
        unit: item.unit.clone(),
        price_minor: item.price_minor,
        tax_rate_bp: item.tax_rate_bp,
        low_stock_threshold: item.low_stock_threshold,
    }
}

fn refuse_taken(tx: &Connection, field: &str, what: &str, value: &str, own_id: &str) -> Result<()> {
    let condition = if field == "sku" { "sku = ? COLLATE NOCASE AND id <> ?" } else { "barcode = ? AND id <> ?" };
    match find(tx, condition, &[value.to_owned().into(), own_id.to_owned().into()])?.first() {
        None => Ok(()),
        Some(other) => Err(ApiError {
            kind: ErrorKind::Conflict,
            message: format!("“{}” already has this {what}. Use another, or edit that item instead.", other.name),
            field: Some(field.into()),
        }
        .into()),
    }
}

/// Short enough to type. Checked against every item, archived ones included.
fn free_sku(tx: &Connection) -> Result<String> {
    loop {
        let sku = codes::random_code(SKU_LEN);
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM items WHERE sku = ?1 COLLATE NOCASE)", [&sku], |r| r.get(0))? {
            return Ok(sku);
        }
    }
}

/// `?1` is the default threshold.
const COUNTS: &str = "SELECT COUNT(*),
    COALESCE(SUM(quantity > COALESCE(low_stock_threshold, ?1)), 0),
    COALESCE(SUM(quantity > 0 AND quantity <= COALESCE(low_stock_threshold, ?1)), 0),
    COALESCE(SUM(quantity <= 0), 0),
    COALESCE(SUM(created_at >= ?2), 0)
  FROM items WHERE ";

impl Store {
    pub fn list_items(&self, query: &InventoryQuery) -> ApiResult<InventoryPage> {
        self.read(|c| {
            let threshold = settings::default_threshold(c)?;
            let recent = now_ms() - RECENT_MS;
            let mut scope = LIVE.to_owned();
            let mut args: Vec<Sql> = Vec::new();
            text::match_words(&query.search, &mut scope, &mut args);
            if let Some(category) = &query.category {
                scope.push_str(" AND category = ?");
                args.push(category.clone().into());
            }

            let mut count_args = vec![threshold.into(), recent.into()];
            count_args.extend(args.iter().cloned());
            let counts = c.query_row(&format!("{COUNTS}{scope}"), params_from_iter(count_args), |r| {
                Ok(FilterCounts {
                    all: r.get(0)?,
                    in_stock: r.get(1)?,
                    low_stock: r.get(2)?,
                    out_of_stock: r.get(3)?,
                    recently_added: r.get(4)?,
                })
            })?;

            let level = "COALESCE(low_stock_threshold, ?)";
            let (condition, arg, total) = match query.filter {
                InventoryFilter::All => (String::new(), None, counts.all),
                InventoryFilter::InStock => (format!(" AND quantity > {level}"), Some(threshold), counts.in_stock),
                InventoryFilter::LowStock => {
                    (format!(" AND quantity > 0 AND quantity <= {level}"), Some(threshold), counts.low_stock)
                }
                InventoryFilter::OutOfStock => (" AND quantity <= 0".into(), None, counts.out_of_stock),
                InventoryFilter::RecentlyAdded => (" AND created_at >= ?".into(), Some(recent), counts.recently_added),
            };
            args.extend(arg.map(Sql::from));
            // `search` starts with the lower-cased name, so it sorts by name.
            let order = match query.sort {
                InventorySort::Name => "search",
                InventorySort::Quantity => "quantity, search",
                InventorySort::Newest => "created_at DESC",
                InventorySort::Price => "price_minor, search",
            };
            args.extend([i64::from(query.limit).into(), i64::from(query.offset).into()]);
            let sql = format!("SELECT {COLUMNS} FROM items WHERE {scope}{condition} ORDER BY {order}, id LIMIT ? OFFSET ?");
            let mut stmt = c.prepare_cached(&sql)?;
            let rows = stmt.query_map(params_from_iter(args), |r| from_row(r, threshold))?;
            Ok(InventoryPage { items: rows.collect::<rusqlite::Result<_>>()?, total, counts })
        })
    }

    pub fn categories(&self) -> ApiResult<Vec<String>> {
        self.read(|c| {
            let mut stmt = c.prepare_cached(&format!("SELECT DISTINCT category FROM items WHERE {LIVE} AND category <> ''"))?;
            let mut all = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            all.sort_by_cached_key(|name| name.to_lowercase());
            Ok(all)
        })
    }

    pub fn item(&self, id: &str) -> ApiResult<Item> {
        self.read(|c| live(c, id))
    }

    /// Sync can bring two items with one barcode; the oldest answers.
    pub fn item_by_barcode(&self, code: &str) -> ApiResult<Option<Item>> {
        self.read(|c| {
            let found = find(c, "barcode = ? ORDER BY created_at, id LIMIT 1", &[code.trim().to_owned().into()])?;
            Ok(found.into_iter().next())
        })
    }

    pub fn create_item(&self, draft: &ItemDraft, initial_quantity: i64) -> ApiResult<Item> {
        self.write(|tx| {
            let mut draft = rules::item(draft)?;
            if initial_quantity < 0 {
                return Err(ApiError::invalid("initial_quantity", "The starting quantity cannot be negative.").into());
            }
            rules::quantity("initial_quantity", initial_quantity)?;
            if let Some(code) = &draft.barcode {
                refuse_taken(tx, "barcode", "barcode", code, "")?;
            }
            if draft.sku.is_empty() {
                draft.sku = free_sku(tx)?;
            } else {
                refuse_taken(tx, "sku", "SKU", &draft.sku, "")?;
            }
            let id = new_id();
            let mut fields = as_fields(&draft)?;
            fields.insert("created_at".into(), now_ms().into());
            events::record(tx, self.device(), SyncOp::ItemFields { item_id: id.clone(), fields })?;
            if initial_quantity > 0 {
                let movement = Movement {
                    id: new_id(),
                    item_id: &id,
                    delta: initial_quantity,
                    reason: StockReason::Initial,
                    note: None,
                    receipt_id: None,
                };
                stock::record(tx, self.device(), movement)?;
            }
            live(tx, &id)
        })
    }

    /// A blank SKU keeps the current one: it may already be on a printed label.
    pub fn update_item(&self, id: &str, draft: &ItemDraft) -> ApiResult<Item> {
        self.write(|tx| {
            let mut draft = rules::item(draft)?;
            let current = as_draft(&live(tx, id)?);
            if draft.sku.is_empty() {
                draft.sku.clone_from(&current.sku);
            }
            // Only a changed code is checked, so a duplicate that came by sync can still be edited.
            if let Some(code) = draft.barcode.as_ref().filter(|_| draft.barcode != current.barcode) {
                refuse_taken(tx, "barcode", "barcode", code, id)?;
            }
            if draft.sku != current.sku {
                refuse_taken(tx, "sku", "SKU", &draft.sku, id)?;
            }
            let before = as_fields(&current)?;
            let mut fields = as_fields(&draft)?;
            fields.retain(|key, value| before.get(key) != Some(value));
            if !fields.is_empty() {
                events::record(tx, self.device(), SyncOp::ItemFields { item_id: id.into(), fields })?;
            }
            live(tx, id)
        })
    }

    pub fn archive_item(&self, id: &str) -> ApiResult<()> {
        self.write(|tx| {
            live(tx, id)?;
            let fields = Map::from_iter([("archived".to_owned(), true.into())]);
            events::record(tx, self.device(), SyncOp::ItemFields { item_id: id.into(), fields })
        })
    }
}
