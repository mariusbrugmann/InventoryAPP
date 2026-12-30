mod common;

use common::*;
use inv_core::*;
use inv_receipts::render_label;

fn item(name: &str, sku: &str, barcode: Option<&str>) -> Item {
    Item {
        id: "i".into(),
        name: name.into(),
        sku: sku.into(),
        barcode: barcode.map(Into::into),
        brand: String::new(),
        category: String::new(),
        unit: "pcs".into(),
        price_minor: 1295,
        tax_rate_bp: None,
        low_stock_threshold: None,
        quantity: 1,
        status: StockStatus::InStock,
        created_at: 0,
        updated_at: 0,
    }
}

fn printer(language: LabelLanguage, width_mm: u32, height_mm: u32) -> LabelPrinter {
    let connection = PrinterConnection::Network {
        host: "p".into(),
        port: 9100,
    };
    LabelPrinter {
        connection,
        language,
        width_mm,
        height_mm,
    }
}

fn zpl(item: &Item, copies: u32) -> String {
    String::from_utf8(render_label(item, &dkk(), &printer(LabelLanguage::Zpl, 50, 30), copies).unwrap()).unwrap()
}

fn esc(item: &Item, copies: u32) -> Vec<u8> {
    render_label(item, &dkk(), &printer(LabelLanguage::EscPos, 50, 30), copies).unwrap()
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack.windows(needle.len()).filter(|w| *w == needle).count()
}

#[test]
fn zpl_frame_size_and_utf8() {
    let out = zpl(&item("Rugbrød", "R1", None), 3);
    assert!(out.starts_with("^XA^CI28^PW400^LL240^LH0,0\n"), "{out}");
    assert!(out.ends_with("^PQ3\n^XZ\n"), "{out}");
    assert!(out.contains("^FDRugbrød^FS"));
    assert!(out.contains("^FD12,95 kr^FS"));
}

#[test]
fn zpl_picks_the_symbology() {
    let ean13 = zpl(&item("a", "s", Some("5701234567899")), 1);
    assert!(
        ean13.contains("^BEN,") && ean13.contains("^FD570123456789^FS"),
        "{ean13}"
    );
    let ean8 = zpl(&item("a", "s", Some("96385074")), 1);
    assert!(ean8.contains("^B8N,") && ean8.contains("^FD9638507^FS"), "{ean8}");
    let wrong_check = zpl(&item("a", "s", Some("5701234567890")), 1);
    assert!(
        wrong_check.contains("^BCN,") && wrong_check.contains("^FD>:5701234567890^FS"),
        "{wrong_check}"
    );
    let sku = zpl(&item("a", "AB>1", None), 1);
    assert!(sku.contains("^FD>:AB>01^FS"), "{sku}");
    let blank = zpl(&item("a", "SKU9", Some("  ")), 1);
    assert!(blank.contains("^FD>:SKU9^FS"), "{blank}");
}

#[test]
fn zpl_commands_in_text_are_escaped() {
    let out = zpl(&item("A^XZ~JA\\_\x1b", "^XZ", None), 1);
    assert_eq!(out.matches("^XZ").count(), 1, "{out}");
    assert!(
        !out.contains('~') && !out.contains('\\') && !out.contains('\x1b'),
        "{out}"
    );
    assert!(out.contains("^FH^FDA_5EXZ_7EJA_5C_5F^FS"), "{out}");
}

#[test]
fn zpl_name_is_at_most_two_lines() {
    let name = "Økologisk hakket oksekød fra frilandskvæg med lavt fedtindhold ialt";
    let out = zpl(&item(name, "s", None), 1);
    assert!(out.contains("...^FS"), "{out}");
    assert!(!out.contains("ialt"));
    assert_eq!(out.matches("^FB").count(), 3, "two name lines and the price: {out}");
}

#[test]
fn barcode_too_wide_for_the_label_is_left_out() {
    let sku = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123";
    let out = zpl(&item("a", sku, None), 1);
    assert!(!out.contains("^BC"), "{out}");
    assert!(out.contains(sku));
    let narrow = zpl(&item("a", "ABCDEFGHIJKL", None), 1);
    assert!(narrow.contains("^BY2,"), "{narrow}");
    assert!(zpl(&item("a", "AB", None), 1).contains("^BY3,"));
    let bytes = esc(&item("a", sku, None), 1);
    assert_eq!(count(&bytes, b"\x1dk"), 0);
    assert_eq!(count(&bytes, sku.as_bytes()), 1);
}

#[test]
fn unencodable_or_missing_codes_have_no_bars() {
    for it in [item("a", "", None), item("a", "VÆ-1", None)] {
        assert!(!zpl(&it, 1).contains("^BY"));
        assert_eq!(count(&esc(&it, 1), b"\x1dk"), 0);
    }
}

#[test]
fn copies_are_clamped() {
    let it = item("a", "s", None);
    assert!(zpl(&it, 0).contains("^PQ1\n"));
    assert!(zpl(&it, 5000).contains("^PQ100\n"));
    assert_eq!(count(&esc(&it, 0), b"\x1dk"), 1);
    assert_eq!(count(&esc(&it, 5000), b"\x1dk"), 100);
}

#[test]
fn escpos_label() {
    let out = esc(&item("Rugbrød\x1dV", "R1", Some("5701234567899")), 1);
    assert!(out.starts_with(b"\x1b@\x1bt\x10"));
    assert_eq!(count(&out, b"Rugbr\xf8dV\n"), 1);
    assert_eq!(count(&out, b"\x1d!\x1112,95 kr\n\x1d!\x00"), 1);
    assert_eq!(count(&out, b"\x1dkC\x0d5701234567899"), 1);
    assert!(out.ends_with(b"\x1bd\x03"));
    assert_eq!(
        count(&esc(&item("a", "s", Some("96385074")), 1), b"\x1dkD\x0896385074"),
        1
    );
    assert_eq!(count(&esc(&item("a", "s", None), 1), b"\x1dkI\x03{Bs"), 1);
}

#[test]
fn impossible_label_size_is_refused() {
    for (w, h) in [(0, 30), (50, 0), (5000, 30), (50, 5000)] {
        let err = render_label(&item("a", "s", None), &dkk(), &printer(LabelLanguage::Zpl, w, h), 1).unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
    }
}
