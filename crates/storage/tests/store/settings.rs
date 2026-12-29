use super::*;
use serde_json::json;

fn setup() -> SetupArgs {
    SetupArgs {
        store_name: " Hjørnet ".into(),
        currency: Currency::preset("DKK").unwrap(),
        default_low_stock_threshold: 5,
        default_tax_rate_bp: 2500,
        server: None,
        receipt_printer: None,
    }
}

#[test]
fn defaults_before_setup() {
    let s = store().settings().unwrap();
    assert!(!s.setup_complete && s.lookup_enabled && !s.auto_print);
    assert_eq!((s.currency.code.as_str(), s.default_low_stock_threshold, s.default_tax_rate_bp), ("DKK", 5, 2500));
    assert_eq!((s.storage_mode, s.server_url, s.register_code.len()), (StorageMode::Local, None, 2));
    assert!(!s.device_name.is_empty());
}

#[test]
fn setup_shares_even_the_defaults_once() {
    let s = store();
    let done = s.complete_setup(&setup()).unwrap();
    assert!(done.setup_complete);
    assert_eq!(done.store_name, "Hjørnet");
    let events = s.pending_events(10).unwrap();
    let [SyncEvent { op: SyncOp::StoreFields { fields }, .. }] = events.as_slice() else { panic!("{events:?}") };
    assert_eq!(fields.len(), 4);
    s.complete_setup(&setup()).unwrap();
    assert_eq!(s.pending_count().unwrap(), 1, "nothing changed, nothing to send");
}

#[test]
fn rejects_bad_settings_without_saving_any() {
    let s = store();
    let bad = |f: fn(&mut SettingsPatch)| {
        let mut p = SettingsPatch { auto_print: Some(true), ..Default::default() };
        f(&mut p);
        fault(s.update_settings(&p))
    };
    let currency = |code: &str, decimals| Some(Currency { code: code.into(), decimals, ..Currency::preset("DKK").unwrap() });
    assert_eq!(bad(|p| p.store_name = Some(" ".into())), invalid("store_name"));
    assert_eq!(bad(|p| p.device_name = Some("".into())), invalid("device_name"));
    assert_eq!(bad(|p| p.default_low_stock_threshold = Some(-1)), invalid("default_low_stock_threshold"));
    assert_eq!(bad(|p| p.default_tax_rate_bp = Some(99_999)), invalid("default_tax_rate_bp"));
    assert_eq!(bad(|p| p.template = Some(ReceiptTemplate { logo: Some("http://x".into()), ..Default::default() })), invalid("logo"));
    for c in [currency("KR", 2), currency("D1K", 2), currency("DKK", 20)] {
        assert_eq!(fault(s.update_settings(&SettingsPatch { currency: c, ..Default::default() })), invalid("currency"));
    }
    assert!(!s.settings().unwrap().auto_print);
    assert_eq!(fault(s.complete_setup(&SetupArgs { store_name: "".into(), ..setup() })), invalid("store_name"));
    assert!(!s.settings().unwrap().setup_complete);
}

#[test]
fn only_store_wide_changes_become_events() {
    let s = store();
    let printer = ReceiptPrinter {
        connection: PrinterConnection::Network { host: "10.0.0.9".into(), port: 9100 },
        cut: true,
        open_drawer: false,
    };
    let device_only = SettingsPatch {
        theme: Some(ThemePreference::Dark),
        lookup_enabled: Some(false),
        receipt_printer: Some(printer.clone()),
        ..Default::default()
    };
    let after = s.update_settings(&device_only).unwrap();
    assert_eq!((after.theme, after.lookup_enabled, after.receipt_printer), (ThemePreference::Dark, false, Some(printer)));
    assert_eq!(s.pending_count().unwrap(), 0);

    let cleared = s.update_settings(&SettingsPatch { clear_receipt_printer: Some(true), ..Default::default() }).unwrap();
    assert_eq!(cleared.receipt_printer, None);

    let eur = Currency { code: "eur".into(), ..Currency::preset("EUR").unwrap() };
    assert_eq!(s.update_settings(&SettingsPatch { currency: Some(eur), ..Default::default() }).unwrap().currency.code, "EUR");
    assert_eq!(s.pending_count().unwrap(), 1);
}

#[test]
fn remote_store_fields_skip_what_is_malformed() {
    let s = store();
    let e = event("e", now_ms(), SyncOp::StoreFields {
        fields: fields(&[
            ("store_name", json!("Remote")),
            ("currency", json!({"code": 7})),
            ("default_tax_rate_bp", json!(-4)),
            ("server_token", json!("stolen")),
            ("device_id", json!("stolen")),
            ("theme", json!("dark")),
            ("device:other", json!("Back room")),
        ]),
    });
    assert_eq!(s.apply_remote(&[e, delta_event("d", "i", 2)], 5).unwrap(), 2);
    let now = s.settings().unwrap();
    assert_eq!((now.store_name.as_str(), now.currency.code.as_str(), now.default_tax_rate_bp), ("Remote", "DKK", 2500));
    assert_eq!(now.theme, ThemePreference::System);
    assert_eq!(s.server().unwrap(), None);
    assert_eq!(s.stock_history("i").unwrap()[0].device_name, "Back room");
}

#[test]
fn prices_keep_their_value_when_the_currency_changes_decimals() {
    let s = store();
    let priced = |price_minor| s.create_item(&ItemDraft { price_minor, ..draft(&format!("At {price_minor}")) }, 1).unwrap().id;
    let (a, b) = (priced(4950), priced(4949));
    let item = s.item(&a).unwrap();
    let sold = s.issue_receipt(&sale(vec![line(&item, 1)])).unwrap();
    let switch = |code: &str, decimals| {
        let currency = Currency { code: code.into(), symbol: String::new(), decimals, position: SymbolPosition::After };
        s.update_settings(&SettingsPatch { currency: Some(currency), ..Default::default() })
    };
    let prices = || [&a, &b].map(|id| s.item(id).unwrap().price_minor);

    switch("SEK", 2).unwrap();
    assert_eq!(prices(), [4950, 4949]);
    switch("ISK", 0).unwrap();
    assert_eq!(prices(), [50, 49]);
    assert_eq!(s.receipt(&sold.id).unwrap().currency.decimals, 2, "issued receipts keep theirs");
    switch("DKK", 2).unwrap();
    assert_eq!(prices(), [5000, 4900]);
}
