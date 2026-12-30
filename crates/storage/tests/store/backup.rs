use super::*;
use rusqlite::Connection;
use std::path::Path;
use tempfile::tempdir;

const TOKEN: &str = "very-secret-token";

fn connect(s: &Store, store_id: &str, code: &str) {
    set_server(s, store_id, code, false);
}

fn contains(path: &Path, needle: &str) -> bool {
    std::fs::read(path).unwrap().windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn reopening_keeps_everything() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("new folder/s.db");
    let s = Store::open(&path).unwrap();
    let tea = add(&s, "Tea", 5);
    let r = s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap();
    s.apply_remote(&[], 12).unwrap();
    let (id, settings, pending) = (s.device_id(), s.settings().unwrap(), s.pending_events(100).unwrap());
    drop(s);

    let s = Store::open(&path).unwrap();
    assert_eq!((s.device_id(), s.settings().unwrap(), s.pending_events(100).unwrap()), (id, settings, pending));
    assert_eq!((s.item(&tea.id).unwrap().quantity, s.cursor().unwrap()), (4, 12));
    assert_eq!(s.receipt(&r.id).unwrap(), r);
    assert_eq!(s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap().seq, 2);
}

#[test]
fn a_backup_is_complete_and_holds_no_token() {
    let dir = tempdir().unwrap();
    let live = dir.path().join("s.db");
    let backup = dir.path().join("b.db");
    let s = Store::open(&live).unwrap();
    let tea = add(&s, "Tea", 5);
    connect(&s, "S", "AA");
    std::fs::write(&backup, "an older backup").unwrap();
    s.backup_to(&backup).unwrap();
    assert!(!contains(&backup, TOKEN));
    assert_eq!(s.server().unwrap().unwrap().token, TOKEN);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().filter(|f| {
        f.as_ref().unwrap().file_name().to_string_lossy().contains("partial")
    }).count(), 0);

    let other = store();
    other.restore_from(&backup).unwrap();
    assert_eq!(other.item(&tea.id).unwrap(), tea);
    assert_eq!(other.server().unwrap(), None);
    assert_eq!(other.settings().unwrap().storage_mode, StorageMode::Local);

    assert_eq!(fault(s.backup_to(&live)), invalid("path"));
    assert_eq!(fault(s.backup_to(&dir.path().join("missing/b.db"))).0, ErrorKind::Internal);
    assert_eq!(s.item(&tea.id).unwrap(), tea);
}

#[test]
fn restore_refuses_anything_but_a_store() {
    let dir = tempdir().unwrap();
    let s = store();
    let tea = add(&s, "Tea", 5);
    let text = dir.path().join("text.db");
    std::fs::write(&text, "hello ".repeat(1000)).unwrap();
    let foreign = dir.path().join("foreign.db");
    Connection::open(&foreign).unwrap().execute_batch("CREATE TABLE items(id)").unwrap();
    let empty = dir.path().join("empty.db");
    std::fs::write(&empty, "").unwrap();
    let newer = dir.path().join("newer.db");
    s.backup_to(&newer).unwrap();
    Connection::open(&newer).unwrap().pragma_update(None, "user_version", 999).unwrap();
    let damaged = dir.path().join("damaged.db");
    s.backup_to(&damaged).unwrap();
    let mut bytes = std::fs::read(&damaged).unwrap();
    bytes[4096..12288].fill(0xAA);
    std::fs::write(&damaged, bytes).unwrap();

    for path in [text, foreign.clone(), empty, newer, damaged, dir.path().join("absent.db")] {
        assert_eq!(fault(s.restore_from(&path)), invalid("path"), "{path:?}");
    }
    assert_eq!(s.item(&tea.id).unwrap(), tea);
    assert_eq!(fault(Store::open(&foreign).map(|_| ())).0, ErrorKind::Validation);
}

#[test]
fn restoring_an_older_backup_reuses_no_number_and_resets_the_cursor() {
    let dir = tempdir().unwrap();
    let live = dir.path().join("s.db");
    let backup = dir.path().join("b.db");
    let s = Store::open(&live).unwrap();
    let tea = add(&s, "Tea", 5);
    connect(&s, "S", "AA");
    s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap();
    s.apply_remote(&[], 40).unwrap();
    s.backup_to(&backup).unwrap();
    let lost = s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap();
    let id = s.device_id();

    s.restore_from(&backup).unwrap();
    assert_eq!((s.device_id(), s.cursor().unwrap(), s.item(&tea.id).unwrap().quantity), (id.clone(), 0, 4));
    assert_eq!(fault(s.receipt(&lost.id)).0, ErrorKind::NotFound);
    assert_eq!(s.server().unwrap().unwrap().token, TOKEN);
    assert_eq!(s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap().seq, 3);
    drop(s);
    let s = Store::open(&live).unwrap();
    assert_eq!((s.device_id(), s.item(&tea.id).unwrap().quantity), (id, 3), "the restored data is on disk");
}

#[test]
fn another_pc_restores_the_data_but_not_the_identity() {
    let dir = tempdir().unwrap();
    let backup = dir.path().join("b.db");
    let old = store();
    let tea = add(&old, "Tea", 5);
    connect(&old, "S", "AA");
    old.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap();
    let sent: Vec<_> = old.pending_events(100).unwrap().into_iter().map(|e| e.event_id).collect();
    old.mark_pushed(&sent).unwrap();
    old.backup_to(&backup).unwrap();

    let new = store();
    connect(&new, "T", "BB");
    new.restore_from(&backup).unwrap();
    assert_ne!(new.device_id(), old.device_id());
    assert_eq!(new.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap().number, "BB-00001");
    assert!(new.pending_count().unwrap() as usize > sent.len(), "server T has none of this yet");
}

#[test]
fn a_foreign_backup_takes_the_shops_currency_and_keeps_its_value() {
    let dir = tempdir().unwrap();
    let backup = dir.path().join("b.db");
    let old = store();
    let tea = add(&old, "Tea", 5);
    old.backup_to(&backup).unwrap();
    let new = store();
    let isk = Currency { code: "ISK".into(), decimals: 0, ..Currency::preset("DKK").unwrap() };
    new.update_settings(&SettingsPatch { currency: Some(isk.clone()), ..Default::default() }).unwrap();
    connect(&new, "S", "BB");
    new.restore_from(&backup).unwrap();
    assert_eq!((new.item(&tea.id).unwrap().price_minor, new.settings().unwrap().currency), (10, isk));
    let sends_currency = |e: &SyncEvent| matches!(&e.op, SyncOp::StoreFields { fields } if fields.contains_key("currency"));
    assert!(!new.pending_events(100).unwrap().iter().any(sends_currency));
}
