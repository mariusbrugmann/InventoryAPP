use super::*;
use inv_core::hlc::Hlc;
use serde_json::json;

const YEAR: i64 = 365 * 24 * 3600 * 1000;

fn exchange(a: &Store, b: &Store) {
    let (from_a, from_b) = (a.pending_events(1000).unwrap(), b.pending_events(1000).unwrap());
    a.apply_remote(&from_b, 1).unwrap();
    b.apply_remote(&from_a, 1).unwrap();
}

fn named(name: &str) -> SettingsPatch {
    SettingsPatch { store_name: Some(name.into()), ..Default::default() }
}

#[test]
fn clocks_only_move_forward_and_absorb_remote_ones() {
    let s = store();
    let ahead = now_ms() + 3_600_000;
    s.apply_remote(&[item_event("e", ahead, "i", &[("name", json!("Remote"))])], 1).unwrap();
    for n in 0..5 {
        s.update_item("i", &draft(&format!("Local {n}"))).unwrap();
    }
    let clocks: Vec<_> = s.pending_events(10).unwrap().into_iter().map(|e| e.hlc).collect();
    assert!(clocks.windows(2).all(|w| w[0] < w[1]));
    assert!(clocks.iter().all(|c| Hlc::parse(c).unwrap().ms >= ahead));
    assert_eq!(s.item("i").unwrap().name, "Local 4");
}

#[test]
fn an_absurd_clock_cannot_poison_the_store() {
    let s = store();
    let far = 9_999_999_999_999;
    s.apply_remote(&[item_event("e", far, "i", &[("name", json!("Bad clock"))])], 1).unwrap();
    s.apply_remote(&[item_event("e", far, "i", &[("name", json!("Bad clock"))])], 2).unwrap();
    assert_eq!(s.item("i").unwrap().name, "Bad clock");
    let edited = s.update_item("i", &draft("Fixed")).unwrap();
    assert_eq!(edited.name, "Fixed");
    assert!(Hlc::parse(&s.pending_events(1).unwrap()[0].hlc).unwrap().ms < now_ms() + YEAR);
}

#[test]
fn a_clock_corrected_by_the_server_is_adopted() {
    let s = store();
    let item = add(&s, "Mine", 0);
    let mut own = s.pending_events(10).unwrap().remove(0);
    let corrected = now_ms() - 5000;
    own.hlc = format!("{corrected:013}-00000-{}", own.device_id);
    let newer = item_event("e", corrected + 1, &item.id, &[("name", json!("Theirs"))]);
    assert_eq!(s.apply_remote(&[own, newer], 2).unwrap(), 1);
    assert_eq!(s.item(&item.id).unwrap().name, "Theirs");
    assert_eq!(s.pending_count().unwrap(), 0, "the server has it");
}

#[test]
fn unreadable_clocks_and_values_do_not_stop_a_batch() {
    let s = store();
    let mut odd = item_event("e1", 1, "i", &[
        ("name", json!("Kept")),
        ("price_minor", json!("ten")),
        ("tax_rate_bp", json!(-1)),
        ("barcode", json!(["x"])),
        ("quantity", json!(99)),
        ("id = 'x' --", json!(1)),
        ("from_the_future", json!({})),
    ]);
    odd.hlc = "yesterday".into();
    let events = [
        odd,
        item_event("e2", now_ms(), "", &[("name", json!("No id"))]),
        item_event("e3", now_ms(), "blank", &[("name", json!(" "))]),
        delta_event("e4", "i", i64::MAX),
        delta_event("e5", "i", 3),
    ];
    assert_eq!(s.apply_remote(&events, 9).unwrap(), 5);
    assert_eq!(s.cursor().unwrap(), 9);
    let page = s.list_items(&query("")).unwrap();
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    assert_eq!((item.name.as_str(), item.price_minor, item.quantity, item.barcode.as_ref()), ("Kept", 0, 3, None));
}

#[test]
fn stock_may_arrive_before_its_item() {
    let s = store();
    s.apply_remote(&[delta_event("d", "i", 4)], 1).unwrap();
    assert_eq!(s.list_items(&query("")).unwrap().counts.all, 0);
    assert_eq!(fault(s.item("i")).0, ErrorKind::NotFound);
    s.apply_remote(&[item_event("e", now_ms(), "i", &[("name", json!("Late"))])], 2).unwrap();
    assert_eq!(s.item("i").unwrap().quantity, 4);
}

#[test]
fn applying_again_changes_nothing() {
    let s = store();
    let batch = [item_event("e", now_ms(), "i", &[("name", json!("A"))]), delta_event("d", "i", 4)];
    assert_eq!(s.apply_remote(&batch, 1).unwrap(), 2);
    assert_eq!(s.apply_remote(&batch, 1).unwrap(), 0);
    let mut same_movement = batch[1].clone();
    same_movement.event_id = "d2".into();
    s.apply_remote(&[same_movement], 1).unwrap();
    assert_eq!(s.item("i").unwrap().quantity, 4);
}

#[test]
fn fields_merge_and_the_later_write_wins_in_any_order() {
    let (a, b) = (store(), store());
    let item = add(&a, "Tea", 0);
    exchange(&a, &b);
    let base = ItemDraft { sku: item.sku.clone(), ..draft("Tea") };
    a.update_item(&item.id, &ItemDraft { price_minor: 7, brand: "First".into(), ..base.clone() }).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    b.update_item(&item.id, &ItemDraft { category: "Hot".into(), brand: "Second".into(), ..base }).unwrap();
    exchange(&a, &b);
    let merged = a.item(&item.id).unwrap();
    assert_eq!((merged.price_minor, merged.category.as_str(), merged.brand.as_str()), (7, "Hot", "Second"));
    assert_eq!(merged, b.item(&item.id).unwrap());
}

#[test]
fn two_items_with_one_barcode_both_sync() {
    let (a, b) = (store(), store());
    let coded = |name: &str| ItemDraft { barcode: Some("570".into()), ..draft(name) };
    let first = a.create_item(&coded("From A"), 1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    b.create_item(&coded("From B"), 1).unwrap();
    exchange(&a, &b);
    for s in [&a, &b] {
        assert_eq!(s.list_items(&query("")).unwrap().total, 2);
        assert_eq!(s.item_by_barcode("570").unwrap().unwrap().id, first.id);
    }
    a.update_item(&first.id, &ItemDraft { price_minor: 1, ..coded("From A") }).unwrap();
}

#[test]
fn outbox_is_oldest_first_and_shrinks() {
    let s = store();
    let item = add(&s, "Tea", 1);
    adjust(&s, &item, 1);
    let events = s.pending_events(2).unwrap();
    assert!(matches!(events[0].op, SyncOp::ItemFields { .. }));
    assert_eq!((events.len(), s.pending_count().unwrap()), (2, 3));
    s.mark_pushed(&[events[0].event_id.clone(), "unknown".into()]).unwrap();
    assert_eq!(s.pending_count().unwrap(), 2);
    assert_eq!(s.pending_events(1).unwrap()[0], events[1]);
}

#[test]
fn joining_drops_own_store_fields_only() {
    let s = store();
    s.update_settings(&named("Mine")).unwrap();
    let footer = ReceiptTemplate { footer: "Mine".into(), ..Default::default() };
    s.update_settings(&SettingsPatch { template: Some(footer), ..Default::default() }).unwrap();
    add(&s, "Tea", 1);
    let after = set_server(&s, "S", "QQ", true);
    assert_eq!((after.storage_mode, after.register_code.as_str()), (StorageMode::Server, "QQ"));
    assert_eq!(after.server_url.as_deref(), Some("http://10.0.0.2:4780"));
    assert_eq!(after.template, ReceiptTemplate::default());
    assert_eq!(s.server().unwrap(), Some(server()));
    let shared: Vec<_> = s
        .pending_events(10)
        .unwrap()
        .into_iter()
        .filter_map(|e| if let SyncOp::StoreFields { fields } = e.op { Some(fields) } else { None })
        .flat_map(|f| f.keys().cloned().collect::<Vec<_>>())
        .collect();
    assert_eq!(shared, [format!("device:{}", s.device_id())]);
    assert_eq!(s.pending_count().unwrap(), 3);

    let old = event("n", 1000, SyncOp::StoreFields { fields: fields(&[("store_name", json!("Theirs"))]) });
    s.apply_remote(&[old], 1).unwrap();
    assert_eq!(s.settings().unwrap().store_name, "Theirs");
}

#[test]
fn reconnecting_keeps_offline_edits_and_another_server_gets_everything() {
    let s = store();
    s.update_settings(&named("Mine")).unwrap();
    set_server(&s, "S", "QQ", false);
    let ids: Vec<_> = s.pending_events(10).unwrap().into_iter().map(|e| e.event_id).collect();
    s.mark_pushed(&ids).unwrap();
    s.apply_remote(&[], 7).unwrap();
    s.set_last_synced_at(5).unwrap();

    let local = s.clear_server().unwrap();
    assert_eq!((local.storage_mode, local.server_url, s.server().unwrap()), (StorageMode::Local, None, None));
    s.update_settings(&named("Renamed")).unwrap();
    set_server(&s, "S", "QQ", true);
    assert_eq!((s.pending_count().unwrap(), s.cursor().unwrap(), s.last_synced_at().unwrap()), (1, 7, Some(5)));

    set_server(&s, "T", "QQ", false);
    assert_eq!((s.pending_count().unwrap(), s.cursor().unwrap(), s.last_synced_at().unwrap()), (3, 0, None));
}

#[test]
fn two_registers_voiding_one_receipt_agree_on_everything() {
    let (a, b) = (store(), store());
    let item = add(&a, "Tea", 10);
    let sold = a.issue_receipt(&sale(vec![line(&item, 2)])).unwrap();
    exchange(&a, &b);
    a.void_receipt(&sold.id).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    b.void_receipt(&sold.id).unwrap();
    exchange(&a, &b);
    assert_eq!(a.item(&item.id).unwrap(), b.item(&item.id).unwrap());
    assert_eq!(a.item(&item.id).unwrap().quantity, 10);
    let times = |s: &Store| s.stock_history(&item.id).unwrap().into_iter().map(|m| (m.id, m.at)).collect::<Vec<_>>();
    assert_eq!(times(&a), times(&b));
}

#[test]
fn a_session_ends_when_the_connection_changes() {
    let s = store();
    assert!(s.session().unwrap().is_none());
    set_server(&s, "S", "QQ", false);
    let item = add(&s, "Tea", 1);
    let ids: Vec<_> = s.pending_events(10).unwrap().into_iter().map(|e| e.event_id).collect();
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("b.db");
    s.backup_to(&backup).unwrap();

    let changes: [&dyn Fn(); 3] = [
        &|| s.restore_from(&backup).unwrap(),
        &|| drop(set_server(&s, "S", "QQ", true)),
        &|| drop(s.clear_server().unwrap()),
    ];
    for change in changes {
        let old = s.session().unwrap().unwrap();
        let generation = s.generation();
        assert_eq!(old.apply_remote(&[], 7).unwrap(), 0);
        change();
        let before = (s.pending_count().unwrap(), s.cursor().unwrap(), s.last_synced_at().unwrap());
        assert_eq!(fault(old.pending_events(1)).0, ErrorKind::Conflict);
        assert!(old.mark_pushed(&ids).is_err() && old.cursor().is_err() && old.set_last_synced_at(1).is_err());
        assert!(old.apply_remote(&[delta_event("late", &item.id, 5)], 99).is_err());
        let reply = RegisterResponse { store_id: "T".into(), register_code: "TT".into() };
        let late = NewServer { args: &server(), reply: &reply, joining_existing: false, events: &[], cursor: 0 };
        assert!(s.set_server(generation, &late).is_err(), "a connect that was overtaken");
        assert_eq!((s.pending_count().unwrap(), s.cursor().unwrap(), s.last_synced_at().unwrap()), before);
        assert_eq!(s.item(&item.id).unwrap().quantity, 1);
    }
}
