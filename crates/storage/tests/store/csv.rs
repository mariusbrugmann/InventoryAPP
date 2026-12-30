use super::*;

#[test]
fn inventory_opens_in_excel_and_runs_no_formulas() {
    let s = store();
    let d = ItemDraft { brand: "a;b \"c\"".into(), category: "@x".into(), price_minor: 123_456_789, ..draft("=1+1 æøå") };
    s.create_item(&d, 3).unwrap();
    adjust(&s, &add(&s, "Neg", 0), -2);
    let csv = s.inventory_csv().unwrap();
    assert!(csv.starts_with("\u{feff}\"Name\";\"SKU\""));
    assert_eq!(csv.matches("\r\n").count(), 3);
    assert!(csv.contains("\"'=1+1 æøå\";"));
    assert!(csv.contains(";\"a;b \"\"c\"\"\";\"'@x\";\"pcs\";1234567,89;\"DKK\";3;\"low stock\";"));
    assert!(csv.contains(";-2;\"out of stock\";"));
}

#[test]
fn receipts_list_totals_and_voids() {
    let s = store();
    let tea = add(&s, "Tea", 0);
    let r = s.issue_receipt(&SaleDraft { note: Some("-2".into()), ..sale(vec![line(&tea, 2)]) }).unwrap();
    let csv = s.receipts_csv().unwrap();
    assert!(csv.contains(&format!("\"{}\";", r.number)));
    assert!(csv.contains(";20,00;4,00;\"DKK\";\"card\";\"2 x Tea\";\"'-2\";\"\"\r\n"));
    s.void_receipt(&r.id).unwrap();
    assert!(!s.receipts_csv().unwrap().contains(";\"\"\r\n"));
}
