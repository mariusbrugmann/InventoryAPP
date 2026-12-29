use super::*;
use serde_json::json;

#[test]
fn creates_reads_and_trims() {
    let s = store();
    let d = ItemDraft { name: "  Rødgrød ".into(), barcode: Some(" 570 ".into()), brand: " B ".into(), ..draft("") };
    let item = s.create_item(&d, 7).unwrap();
    assert_eq!((item.name.as_str(), item.brand.as_str(), item.barcode.as_deref()), ("Rødgrød", "B", Some("570")));
    assert_eq!((item.quantity, item.status), (7, StockStatus::InStock));
    assert_eq!(item.sku.len(), 6);
    assert_eq!(s.item(&item.id).unwrap(), item);
    assert_eq!(s.item_by_barcode(" 570").unwrap(), Some(item));
    assert_eq!(s.item_by_barcode("571").unwrap(), None);
    let blank = s.create_item(&ItemDraft { barcode: Some("  ".into()), ..draft("X") }, 0).unwrap();
    assert_eq!(blank.barcode, None);
}

#[test]
fn rejects_bad_input_naming_the_field() {
    let s = store();
    let try_with = |f: fn(&mut ItemDraft)| {
        let mut d = draft("A");
        f(&mut d);
        fault(s.create_item(&d, 0))
    };
    assert_eq!(try_with(|d| d.name = "  ".into()), invalid("name"));
    assert_eq!(try_with(|d| d.price_minor = -1), invalid("price_minor"));
    assert_eq!(try_with(|d| d.tax_rate_bp = Some(10_001)), invalid("tax_rate_bp"));
    assert_eq!(try_with(|d| d.low_stock_threshold = Some(-1)), invalid("low_stock_threshold"));
    assert_eq!(fault(s.create_item(&draft("A"), -1)), invalid("initial_quantity"));
    assert_eq!(fault(s.create_item(&draft("A"), i64::MAX)), invalid("initial_quantity"));
    assert_eq!(s.list_items(&query("")).unwrap().total, 0);
    assert_eq!(s.pending_count().unwrap(), 0);
}

#[test]
fn duplicate_codes_name_the_other_item() {
    let s = store();
    let coded = |name: &str, sku: &str, barcode: &str| ItemDraft { sku: sku.into(), barcode: Some(barcode.into()), ..draft(name) };
    let first = s.create_item(&coded("Milk", "m1", "111"), 0).unwrap();

    let e = s.create_item(&coded("Other", "x", "111"), 0).unwrap_err();
    assert_eq!((e.kind, e.field.as_deref()), (ErrorKind::Conflict, Some("barcode")));
    assert!(e.message.contains("Milk"));
    assert_eq!(fault(s.create_item(&coded("Other", "M1", "222"), 0)), (ErrorKind::Conflict, Some("sku".into())));

    let second = s.create_item(&coded("Other", "x", "222"), 0).unwrap();
    assert_eq!(fault(s.update_item(&second.id, &coded("Other", "x", "111"))).0, ErrorKind::Conflict);
    s.update_item(&first.id, &coded("Milk 2", "m1", "111")).unwrap();

    s.archive_item(&first.id).unwrap();
    s.create_item(&coded("Replacement", "m1", "111"), 0).unwrap();
}

#[test]
fn update_logs_only_what_changed() {
    let s = store();
    let item = add(&s, "Tea", 0);
    let before = s.pending_count().unwrap();
    let same = s.update_item(&item.id, &draft("Tea")).unwrap();
    assert_eq!(same.sku, item.sku, "a blank SKU keeps the current one");
    assert_eq!(s.pending_count().unwrap(), before);

    s.update_item(&item.id, &ItemDraft { price_minor: 5, ..draft("Tea") }).unwrap();
    let last = s.pending_events(100).unwrap().pop().unwrap();
    assert_eq!(last.op, SyncOp::ItemFields { item_id: item.id, fields: fields(&[("price_minor", json!(5))]) });
}

#[test]
fn archived_items_are_gone_but_keep_their_history() {
    let s = store();
    let item = add(&s, "Tea", 3);
    s.archive_item(&item.id).unwrap();
    assert_eq!(fault(s.item(&item.id)).0, ErrorKind::NotFound);
    assert_eq!(fault(s.archive_item(&item.id)).0, ErrorKind::NotFound);
    assert_eq!(fault(s.update_item("nope", &draft("X"))).0, ErrorKind::NotFound);
    assert!(names(&s, &query("")).is_empty());
    assert_eq!(s.stock_history(&item.id).unwrap().len(), 1);
}

#[test]
fn search_folds_nordic_letters_and_matches_every_word() {
    let s = store();
    s.create_item(&ItemDraft { brand: "Løgismose".into(), ..draft("ÆBLEJUICE Økologisk") }, 0).unwrap();
    s.create_item(&ItemDraft { barcode: Some("5701".into()), sku: "ab_1".into(), ..draft("Ägg 100% Åre") }, 0).unwrap();
    add(&s, "Plain", 0);
    let hits = |text: &str| names(&s, &query(text)).len();
    assert_eq!(hits("æblejuice"), 1);
    assert_eq!(hits("øko LØGIS"), 1);
    assert_eq!(hits("øko plain"), 0);
    assert_eq!(hits("ägg ÅRE"), 1);
    assert_eq!(hits("570"), 1);
    assert_eq!(hits("%"), 1);
    assert_eq!(hits("_"), 1);
    assert_eq!(hits("  "), 3);
    assert_eq!(hits("'\"\\"), 0);
}

#[test]
fn filters_and_counts() {
    let s = store();
    add(&s, "None", 0);
    add(&s, "Low", 5);
    add(&s, "Plenty", 6);
    s.create_item(&ItemDraft { low_stock_threshold: Some(50), category: "Drinks".into(), ..draft("Own limit") }, 50).unwrap();
    let old = now_ms() - 8 * 24 * 3600 * 1000;
    s.apply_remote(&[item_event("e", old, "old", &[("name", json!("Old")), ("created_at", json!(old))])], 1).unwrap();

    let by = |filter| names(&s, &InventoryQuery { filter, ..query("") });
    assert_eq!(by(InventoryFilter::InStock), ["Plenty"]);
    assert_eq!(by(InventoryFilter::LowStock), ["Low", "Own limit"]);
    assert_eq!(by(InventoryFilter::OutOfStock), ["None", "Old"]);
    assert_eq!(by(InventoryFilter::RecentlyAdded), ["Low", "None", "Own limit", "Plenty"]);

    let page = s.list_items(&InventoryQuery { filter: InventoryFilter::LowStock, limit: 1, ..query("") }).unwrap();
    assert_eq!((page.items.len(), page.total), (1, 2));
    assert_eq!(page.counts, FilterCounts { all: 5, in_stock: 1, low_stock: 2, out_of_stock: 2, recently_added: 4 });

    let drinks = s.list_items(&InventoryQuery { category: Some("Drinks".into()), ..query("") }).unwrap();
    assert_eq!((drinks.total, drinks.counts.all), (1, 1));
}

#[test]
fn sorts_and_pages() {
    let s = store();
    for (name, price, quantity) in [("banana", 3, 1), ("Apple", 2, 3), ("Ål", 1, 2)] {
        s.create_item(&ItemDraft { price_minor: price, ..draft(name) }, quantity).unwrap();
    }
    let by = |sort| names(&s, &InventoryQuery { sort, ..query("") });
    assert_eq!(by(InventorySort::Name), ["Apple", "banana", "Ål"]);
    assert_eq!(by(InventorySort::Price), ["Ål", "Apple", "banana"]);
    assert_eq!(by(InventorySort::Quantity), ["banana", "Ål", "Apple"]);
    assert_eq!(names(&s, &InventoryQuery { limit: 1, offset: 1, ..query("") }), ["banana"]);
}

#[test]
fn categories_are_distinct_and_sorted() {
    let s = store();
    for c in ["tea", "Coffee", "tea", ""] {
        s.create_item(&ItemDraft { category: c.into(), ..draft("X") }, 0).unwrap();
    }
    assert_eq!(s.categories().unwrap(), ["Coffee", "tea"]);
}

#[test]
fn stock_changes_are_remembered() {
    let s = store();
    let item = add(&s, "Tea", 3);
    let note = Some("  broken ".to_owned());
    let args = StockAdjustArgs { item_id: item.id.clone(), delta: -4, reason: StockReason::Count, note };
    let after = s.adjust_stock(&args).unwrap();
    assert_eq!((after.quantity, after.status), (-1, StockStatus::OutOfStock));

    let history = s.stock_history(&item.id).unwrap();
    assert_eq!(history.iter().map(|m| (m.delta, m.reason)).collect::<Vec<_>>(), [
        (-4, StockReason::Count),
        (3, StockReason::Initial)
    ]);
    assert_eq!(history[0].note.as_deref(), Some("broken"));
    assert_eq!(history[0].device_name, s.settings().unwrap().device_name);

    let zero = |reason| s.adjust_stock(&StockAdjustArgs { delta: 0, reason, note: None, ..args.clone() });
    assert_eq!(fault(zero(StockReason::Manual)), invalid("delta"));
    assert_eq!(zero(StockReason::Count).unwrap().quantity, -1);
    assert_eq!(fault(s.adjust_stock(&StockAdjustArgs { delta: i64::MIN, ..args.clone() })), invalid("delta"));
}
