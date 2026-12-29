mod common;

use chrono::{Local, TimeZone};
use common::*;
use inv_core::*;
use inv_receipts::{layout, sample_receipt};

const STORE: &str = "Hansens Købmand";

fn date(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .unwrap()
        .format("%Y-%m-%d %H:%M")
        .to_string()
}

fn template(paper: PaperWidth) -> ReceiptTemplate {
    ReceiptTemplate {
        paper,
        ..ReceiptTemplate::default()
    }
}

fn text(receipt: &Receipt, template: &ReceiptTemplate) -> String {
    plain(&layout(receipt, template, STORE))
}

#[test]
fn golden_default_80mm() {
    let r = sample_receipt(&dkk(), 2500);
    let expected = format!(
        "                Hansens Købmand
K7-00042                        {}
------------------------------------------------
Økologisk rugbrød                          32,00
2 x Letmælk 1 l                            25,90
Mellemlagret ost 450 g                     69,95
------------------------------------------------
Total          127,85 kr
VAT 25%                                    25,57
",
        date(r.issued_at)
    );
    assert_eq!(text(&r, &template(PaperWidth::Mm80)), expected);
}

#[test]
fn golden_default_58mm() {
    let r = sample_receipt(&dkk(), 2500);
    let expected = format!(
        "        Hansens Købmand
K7-00042        {}
--------------------------------
Økologisk rugbrød          32,00
2 x Letmælk 1 l            25,90
Mellemlagret ost 450 g     69,95
--------------------------------
Total  127,85 kr
VAT 25%                    25,57
",
        date(r.issued_at)
    );
    assert_eq!(text(&r, &template(PaperWidth::Mm58)), expected);
}

#[test]
fn sample_is_consistent() {
    let r = sample_receipt(&dkk(), 1500);
    assert_eq!(r, sample_receipt(&dkk(), 1500));
    assert_eq!(r.number, "K7-00042");
    assert_eq!(r.lines.len(), 3);
    assert!(r.lines.iter().all(|l| l.total_minor == l.quantity * l.unit_price_minor));
    assert_eq!(r.total_minor, r.lines.iter().map(|l| l.total_minor).sum::<i64>());
    assert_eq!(r.taxes.len(), 1);
    assert_eq!(r.taxes[0].gross_minor, r.total_minor);
    assert_eq!(r.taxes[0].tax_minor, inv_core::money::tax_included(r.total_minor, 1500));
    let whole = Currency { decimals: 0, ..dkk() };
    assert_eq!(sample_receipt(&whole, 0).lines[0].unit_price_minor, 32);
}

#[test]
fn long_names_wrap_beside_the_amount() {
    let mut r = sample_receipt(&dkk(), 2500);
    let name = "Økologisk hakket oksekød fra frilandskvæg med lavt fedtindhold ialt";
    assert!(name.chars().count() >= 60);
    r.lines = vec![line(name, 2, 4995)];
    let out = text(&r, &template(PaperWidth::Mm58));
    assert!(
        out.contains(
            "2 x Økologisk hakket       99,90
oksekød fra frilandskvæg
med lavt fedtindhold ialt
"
        ),
        "{out}"
    );
}

#[test]
fn a_word_longer_than_the_line_is_broken() {
    let mut r = sample_receipt(&dkk(), 2500);
    r.lines = vec![line(&"x".repeat(60), 1, 100)];
    let out = text(&r, &template(PaperWidth::Mm58));
    assert_eq!(out.matches('x').count(), 60);
}

#[test]
fn total_stays_large_only_when_it_fits() {
    let large = |minor: i64, paper| {
        let mut r = sample_receipt(&dkk(), 2500);
        r.total_minor = minor;
        let l = layout(&r, &template(paper), STORE);
        plain(&l);
        l.blocks
            .iter()
            .any(|b| matches!(b, LayoutBlock::Row { left, large: true, .. } if left == "Total"))
    };
    assert!(large(12_785, PaperWidth::Mm58));
    assert!(!large(123_456_700, PaperWidth::Mm58));
    assert!(large(123_456_700, PaperWidth::Mm80));
}

#[test]
fn absurd_amounts_and_symbols_never_overflow() {
    let mut r = sample_receipt(&dkk(), 2500);
    r.total_minor = i64::MIN;
    r.lines = vec![
        line("Gavekort", 1, i64::MAX),
        line("Retur", -3, 1000),
        line("Gratis", 1, 0),
    ];
    r.taxes = vec![TaxTotal {
        rate_bp: 1250,
        gross_minor: i64::MIN,
        tax_minor: i64::MIN,
    }];
    r.currency.symbol = "kroner".repeat(8);
    r.currency.decimals = 200;
    for paper in [PaperWidth::Mm58, PaperWidth::Mm80] {
        let out = text(&r, &template(paper));
        assert!(out.contains("-3 x Retur"), "{out}");
        assert!(out.contains("VAT 12,5%"), "{out}");
    }
}

#[test]
fn negative_and_zero() {
    let mut r = sample_receipt(&dkk(), 2500);
    r.lines = vec![line("Retur", -1, 1000), line("Pose", 1, 0)];
    r.total_minor = -1000;
    let out = text(&r, &template(PaperWidth::Mm58));
    assert!(out.contains("-1 x Retur"));
    assert!(out.contains("-10,00\n"));
    assert!(out.contains("Total  -10,00 kr"));
    assert!(out.contains(" 0,00\n"));
}

#[test]
fn every_toggle() {
    let r = sample_receipt(&dkk(), 2500);
    let base = template(PaperWidth::Mm80);
    let with = |f: &dyn Fn(&mut ReceiptTemplate)| {
        let mut t = base.clone();
        f(&mut t);
        text(&r, &t)
    };
    let logo = Some("data:image/png;base64,AAAA".to_string());

    assert!(!with(&|t| t.logo = logo.clone()).contains("[logo]"));
    assert!(with(&|t| {
        t.logo = logo.clone();
        t.show_logo = true;
    })
    .starts_with("[logo]\n"));
    assert!(!with(&|t| t.show_logo = true).contains("[logo]"));
    assert!(!with(&|t| t.show_date = false).contains(&date(r.issued_at)));
    assert!(!with(&|t| t.show_number = false).contains("K7-00042"));
    assert!(with(&|t| t.show_unit_price = true).contains("\n  2 x 12,95\n"));
    assert!(!with(&|_| {}).contains("12,95"));
    assert!(!with(&|t| t.show_tax = false).contains("VAT"));
    assert!(with(&|t| t.show_payment = true).contains("Paid by"));
    assert!(!with(&|_| {}).contains("Paid by"));
    assert!(with(&|t| t.show_barcode = true).ends_with("[barcode K7-00042]\n"));
}

#[test]
fn title_header_footer() {
    let r = sample_receipt(&dkk(), 2500);
    let mut t = template(PaperWidth::Mm58);
    t.title = "Butikken".into();
    t.header = "Torvet 1\r\n\n  \nCVR 12345678\n".into();
    t.footer = "Tak for besøget og på gensyn en anden god gang".into();
    let out = text(&r, &t);
    assert!(
        out.starts_with("            Butikken\n            Torvet 1\n          CVR 12345678\nK7-"),
        "{out}"
    );
    assert!(
        out.ends_with("\n\nTak for besøget og på gensyn en\n         anden god gang\n"),
        "{out}"
    );
    assert!(!out.contains(STORE));
}

#[test]
fn empty_parts_leave_no_gaps() {
    let mut r = sample_receipt(&dkk(), 2500);
    r.lines.clear();
    let mut t = template(PaperWidth::Mm58);
    t.show_number = false;
    t.show_date = false;
    t.header = "\n \n".into();
    let l = layout(&r, &t, "");
    assert!(!l.blocks.iter().any(|b| matches!(b, LayoutBlock::Space)));
    assert!(!l
        .blocks
        .windows(2)
        .any(|w| w[0] == LayoutBlock::Rule && w[1] == LayoutBlock::Rule));
    assert_ne!(l.blocks.first(), Some(&LayoutBlock::Rule));
}

#[test]
fn voided_says_so_first() {
    let mut r = sample_receipt(&dkk(), 2500);
    r.voided_at = Some(r.issued_at + 60_000);
    for paper in [PaperWidth::Mm58, PaperWidth::Mm80] {
        let out = text(&r, &template(paper));
        assert!(out.lines().next().unwrap().contains("VOIDED"), "{out}");
    }
}

#[test]
fn control_characters_are_stripped_from_all_user_text() {
    let evil = "a\x1b@\x1dV\x00\u{9b}b\nc";
    let mut r = sample_receipt(&dkk(), 2500);
    r.number = evil.into();
    r.currency.symbol = evil.into();
    r.lines = vec![line(evil, 1, 100)];
    let mut t = template(PaperWidth::Mm80);
    t.title = evil.into();
    t.header = evil.into();
    t.footer = evil.into();
    t.show_barcode = true;
    let out = text(&r, &t);
    assert!(out.chars().all(|c| c == '\n' || !c.is_control()), "{out:?}");
}

#[test]
fn an_impossible_date_is_left_out() {
    let mut r = sample_receipt(&dkk(), 2500);
    r.issued_at = i64::MAX;
    assert!(text(&r, &template(PaperWidth::Mm58)).contains("K7-00042\n"));
}
