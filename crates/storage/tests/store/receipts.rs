use super::*;
use std::collections::BTreeSet;

fn search(s: &Store, text: &str) -> ReceiptPage {
    s.receipts(&ReceiptQuery { search: text.into(), limit: 100, offset: 0 }).unwrap()
}

#[test]
fn a_sale_is_a_snapshot_and_moves_stock() {
    let s = store();
    let tea = add(&s, "Tea", 1);
    let book = s.create_item(&ItemDraft { tax_rate_bp: Some(0), price_minor: 500, ..draft("Book") }, 5).unwrap();
    let cheaper = SaleLine { unit_price_minor: 900, ..line(&tea, 1) };
    let r = s.issue_receipt(&sale(vec![line(&tea, 1), line(&book, 1), line(&tea, 2), cheaper])).unwrap();

    let lines: Vec<_> = r.lines.iter().map(|l| (l.name.as_str(), l.quantity, l.total_minor, l.tax_rate_bp)).collect();
    assert_eq!(lines, [("Tea", 3, 3000, 2500), ("Book", 1, 500, 0), ("Tea", 1, 900, 2500)]);
    assert_eq!(r.taxes, [
        TaxTotal { rate_bp: 0, gross_minor: 500, tax_minor: 0 },
        TaxTotal { rate_bp: 2500, gross_minor: 3900, tax_minor: 780 },
    ]);
    assert_eq!((r.total_minor, r.seq), (4400, 1));
    assert_eq!(r.number, format!("{}-00001", s.settings().unwrap().register_code));
    assert_eq!(s.item(&tea.id).unwrap().quantity, -3, "a sale is never blocked by the count");
    assert_eq!(s.stock_history(&tea.id).unwrap()[0].receipt_id.as_ref(), Some(&r.id));

    s.update_item(&tea.id, &ItemDraft { price_minor: 1, ..draft("Renamed") }).unwrap();
    assert_eq!(s.receipt(&r.id).unwrap(), r);
}

#[test]
fn bad_sales_leave_no_trace() {
    let s = store();
    let tea = add(&s, "Tea", 1);
    let priced = |unit_price_minor, quantity| SaleLine { item_id: tea.id.clone(), quantity, unit_price_minor };
    assert_eq!(fault(s.issue_receipt(&sale(vec![]))), invalid("lines"));
    assert_eq!(fault(s.issue_receipt(&sale(vec![line(&tea, 0)]))), invalid("quantity"));
    assert_eq!(fault(s.issue_receipt(&sale(vec![line(&tea, -1)]))), invalid("quantity"));
    assert_eq!(fault(s.issue_receipt(&sale(vec![priced(-1, 1)]))), invalid("unit_price_minor"));
    assert_eq!(fault(s.issue_receipt(&sale(vec![priced(i64::MAX, 2)]))), invalid("lines"));
    assert_eq!(fault(s.issue_receipt(&sale(vec![priced(i64::MAX, 1), priced(1, 1)]))), invalid("lines"));
    assert_eq!(fault(s.issue_receipt(&sale(vec![line(&tea, i64::MAX), line(&tea, i64::MAX)]))), invalid("quantity"));
    let gone = SaleLine { item_id: "gone".into(), ..line(&tea, 1) };
    assert_eq!(fault(s.issue_receipt(&sale(vec![line(&tea, 1), gone]))).0, ErrorKind::NotFound);
    assert_eq!(s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap().seq, 1, "failed sales use no number");
}

#[test]
fn voiding_twice_restores_stock_once() {
    let s = store();
    let tea = add(&s, "Tea", 10);
    let r = s.issue_receipt(&sale(vec![line(&tea, 4)])).unwrap();
    let voided = s.void_receipt(&r.id).unwrap();
    assert!(voided.voided_at.is_some());
    assert_eq!(s.void_receipt(&r.id).unwrap(), voided);
    assert_eq!(s.item(&tea.id).unwrap().quantity, 10);
    assert_eq!(fault(s.void_receipt("nope")).0, ErrorKind::NotFound);
    assert_eq!(search(&s, "").total, 1);
}

#[test]
fn two_registers_voiding_one_receipt_restore_stock_once() {
    let (a, b) = (store(), store());
    let tea = add(&a, "Tea", 10);
    let r = a.issue_receipt(&sale(vec![line(&tea, 4)])).unwrap();
    let shared = a.pending_events(100).unwrap();
    b.apply_remote(&shared, 1).unwrap();

    a.void_receipt(&r.id).unwrap();
    b.void_receipt(&r.id).unwrap();
    let from_a = a.pending_events(100).unwrap().split_off(shared.len());
    a.apply_remote(&b.pending_events(100).unwrap(), 2).unwrap();
    b.apply_remote(&from_a, 2).unwrap();
    for s in [&a, &b] {
        assert_eq!(s.item(&tea.id).unwrap().quantity, 10);
    }
    assert_eq!(a.receipt(&r.id).unwrap(), b.receipt(&r.id).unwrap());
}

#[test]
fn a_void_may_arrive_before_its_receipt() {
    let (a, b) = (store(), store());
    let tea = add(&a, "Tea", 10);
    let r = a.issue_receipt(&sale(vec![line(&tea, 4)])).unwrap();
    a.void_receipt(&r.id).unwrap();
    let mut events = a.pending_events(100).unwrap();
    events.reverse();
    b.apply_remote(&events, 1).unwrap();
    assert_eq!(b.receipt(&r.id).unwrap(), a.receipt(&r.id).unwrap());
    assert_eq!(b.item(&tea.id).unwrap().quantity, 10);
}

#[test]
fn numbers_have_no_gaps_with_eight_tills_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("s.db")).unwrap();
    let tea = add(&s, "Tea", 0);
    let seqs: Vec<i64> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| -> Vec<i64> {
                    (0..25).map(|_| s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap().seq).collect()
                })
            })
            .collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(seqs.len(), 200);
    assert_eq!(seqs.into_iter().collect::<BTreeSet<_>>(), (1..=200).collect());
    assert_eq!(s.item(&tea.id).unwrap().quantity, -200);
}

#[test]
fn searches_receipts() {
    let s = store();
    let (tea, ale) = (add(&s, "Te", 0), add(&s, "ØL", 0));
    let first = s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap();
    s.issue_receipt(&SaleDraft { note: Some("Bord 4".into()), ..sale(vec![line(&ale, 1)]) }).unwrap();
    assert_eq!(search(&s, &first.number.to_lowercase()).receipts, [first]);
    assert_eq!(search(&s, "øl bord").total, 1);
    assert_eq!(search(&s, "%").total, 0);
    let page = s.receipts(&ReceiptQuery { search: "".into(), limit: 1, offset: 0 }).unwrap();
    assert_eq!((page.total, page.receipts[0].seq), (2, 2), "newest first");
}

#[test]
fn unsound_remote_receipts_are_skipped() {
    let s = store();
    let tea = add(&s, "Tea", 0);
    let good = s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap();
    let mut bad_currency = Receipt { id: "a".into(), ..good.clone() };
    bad_currency.currency.decimals = 200;
    let bad_seq = Receipt { id: "b".into(), seq: i64::MAX, ..good.clone() };
    let ahead = Receipt { id: "c".into(), seq: 40, number: "x".into(), ..good };
    let events: Vec<_> = [bad_currency, bad_seq, ahead]
        .into_iter()
        .enumerate()
        .map(|(n, receipt)| event(&format!("r{n}"), now_ms(), SyncOp::ReceiptIssued { receipt }))
        .collect();
    s.apply_remote(&events, 1).unwrap();
    assert_eq!(search(&s, "").total, 2);
    assert_eq!(s.issue_receipt(&sale(vec![line(&tea, 1)])).unwrap().seq, 41, "numbers we already used are not reused");
}
