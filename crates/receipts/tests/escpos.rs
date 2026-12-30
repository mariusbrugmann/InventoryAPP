mod common;

use std::io::Cursor;

use base64::{engine::general_purpose::STANDARD, Engine};
use common::*;
use image::{ImageFormat, Rgba, RgbaImage};
use inv_core::*;
use inv_receipts::{layout, render_escpos, sample_receipt};

fn printer(cut: bool, open_drawer: bool) -> ReceiptPrinter {
    ReceiptPrinter {
        connection: PrinterConnection::Network {
            host: "printer".into(),
            port: 9100,
        },
        cut,
        open_drawer,
    }
}

fn render(columns: u32, blocks: Vec<LayoutBlock>) -> Vec<u8> {
    render_escpos(&ReceiptLayout { columns, blocks }, &printer(false, false)).unwrap()
}

/// What `blocks` add between the preamble and the final feed.
fn body(blocks: Vec<LayoutBlock>) -> Vec<u8> {
    let all = render(32, blocks);
    all[PREAMBLE.len()..all.len() - FEED.len()].to_vec()
}

const PREAMBLE: &[u8] = b"\x1b@\x1bt\x10";
const FEED: &[u8] = b"\x1bd\x04";

fn text(s: &str, align: Align, bold: bool, large: bool) -> LayoutBlock {
    LayoutBlock::Text {
        text: s.into(),
        align,
        bold,
        large,
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn png(width: u32, height: u32, pixel: Rgba<u8>) -> String {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(width, height, pixel)
        .write_to(&mut bytes, ImageFormat::Png)
        .unwrap();
    format!("data:image/png;base64,{}", STANDARD.encode(bytes.into_inner()))
}

/// `(width in bytes, rows)` of every raster band.
fn bands(mut out: &[u8]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    while let Some(at) = out.windows(4).position(|w| w == b"\x1dv0\x00") {
        let h = &out[at + 4..at + 8];
        let (x, y) = (
            usize::from(h[0]) | usize::from(h[1]) << 8,
            usize::from(h[2]) | usize::from(h[3]) << 8,
        );
        found.push((x, y));
        out = &out[at + 8 + x * y..];
    }
    found
}

#[test]
fn preamble_and_feed() {
    assert_eq!(render(32, vec![]), [PREAMBLE, FEED].concat());
}

#[test]
fn drawer_first_and_partial_cut_last() {
    let layout = ReceiptLayout {
        columns: 32,
        blocks: vec![text("x", Align::Left, false, false)],
    };
    let out = render_escpos(&layout, &printer(true, true)).unwrap();
    assert!(out.starts_with(b"\x1b@\x1bt\x10\x1bp\x00\x19\xfa"));
    assert!(out.ends_with(b"x\n\x1bd\x04\x1dVB\x00"));
}

#[test]
fn styles() {
    assert_eq!(
        body(vec![
            text("A", Align::Center, true, true),
            text("B", Align::Right, false, false)
        ]),
        b"\x1ba\x01\x1bE\x01\x1d!\x11A\n\x1d!\x00\x1bE\x00\x1ba\x00\x1ba\x02B\n\x1ba\x00"
    );
}

#[test]
fn rows_rules_and_space() {
    let row = LayoutBlock::Row {
        left: "ab".into(),
        right: "9".into(),
        bold: false,
        large: false,
    };
    assert_eq!(body(vec![row]), format!("ab{}9\n", " ".repeat(29)).into_bytes());
    let big = LayoutBlock::Row {
        left: "ab".into(),
        right: "9".into(),
        bold: false,
        large: true,
    };
    assert_eq!(
        body(vec![big]),
        format!("\x1d!\x11ab{}9\n\x1d!\x00", " ".repeat(13)).into_bytes()
    );
    let full = LayoutBlock::Row {
        left: "a".repeat(30),
        right: "123".into(),
        bold: false,
        large: false,
    };
    assert_eq!(
        body(vec![full]),
        format!("{}\n{}123\n", "a".repeat(30), " ".repeat(29)).into_bytes()
    );
    assert_eq!(
        body(vec![LayoutBlock::Rule, LayoutBlock::Space]),
        format!("{}\n\n", "-".repeat(32)).into_bytes()
    );
}

#[test]
fn code_page_1252() {
    assert_eq!(
        body(vec![text("æøåÆØÅäöüÄÖé€", Align::Left, false, false)]),
        b"\xe6\xf8\xe5\xc6\xd8\xc5\xe4\xf6\xfc\xc4\xd6\xe9\x80\n"
    );
    assert_eq!(
        body(vec![text("Łódź – 茶\u{2212}1", Align::Left, false, false)]),
        b"L\xf3dz \x96 ?-1\n"
    );
}

#[test]
fn code128() {
    let out = body(vec![LayoutBlock::Barcode {
        value: "K7-00042".into(),
    }]);
    assert!(contains(&out, b"\x1dkI\x0a{BK7-00042"), "{out:?}");
    let brace = body(vec![LayoutBlock::Barcode { value: "a{b".into() }]);
    assert!(contains(&brace, b"\x1dkI\x06{Ba{{b"), "{brace:?}");
}

#[test]
fn barcode_that_cannot_fit_is_printed_as_text() {
    let long = "A".repeat(40);
    let out = body(vec![LayoutBlock::Barcode { value: long.clone() }]);
    assert!(!contains(&out, b"\x1dk"));
    assert!(contains(&out, &long.as_bytes()[..32]));
}

#[test]
fn injected_commands_are_neutralised() {
    let mut r = sample_receipt(&dkk(), 2500);
    let template = ReceiptTemplate::default();
    r.lines = vec![line("Te\x1bp\x00\x19\x1dV\x00", 1, 100)];
    let hostile = render_escpos(&layout(&r, &template, "S"), &printer(false, false)).unwrap();
    r.lines = vec![line("TepV", 1, 100)];
    let clean = render_escpos(&layout(&r, &template, "S"), &printer(false, false)).unwrap();
    assert_eq!(hostile, clean);
    // Also when a layout did not come from `layout`.
    assert_eq!(body(vec![text("a\x1b@\x1d\nb", Align::Left, false, false)]), b"a@ b\n");
    let code = body(vec![LayoutBlock::Barcode { value: "A\x1bB".into() }]);
    assert!(contains(&code, b"{BAB") && !contains(&code, b"A\x1b"));
}

#[test]
fn logo_is_rastered_in_bands() {
    let out = body(vec![LayoutBlock::Logo {
        data_url: png(16, 200, Rgba([0, 0, 0, 255])),
    }]);
    assert!(
        out.starts_with(b"\x1ba\x01\x1dv0\x00\x02\x00\x80\x00\xff\xff"),
        "{:?}",
        &out[..16]
    );
    assert_eq!(bands(&out), [(2, 128), (2, 72)]);
    assert!(out.ends_with(b"\x1ba\x00"));
}

#[test]
fn logo_transparency_is_white() {
    let out = body(vec![LayoutBlock::Logo {
        data_url: png(8, 2, Rgba([0, 0, 0, 0])),
    }]);
    assert_eq!(out, b"\x1ba\x01\x1dv0\x00\x01\x00\x02\x00\x00\x00\x1ba\x00");
}

#[test]
fn logo_grey_is_dithered() {
    let out = body(vec![LayoutBlock::Logo {
        data_url: png(64, 64, Rgba([128, 128, 128, 255])),
    }]);
    let dots: u32 = out[11..out.len() - 3].iter().map(|b| b.count_ones()).sum();
    assert!((1700..2400).contains(&dots), "{dots}");
}

#[test]
fn logo_is_scaled_to_the_paper() {
    let logo = || LayoutBlock::Logo {
        data_url: png(1200, 300, Rgba([0, 0, 0, 255])),
    };
    assert_eq!(bands(&render(32, vec![logo()]))[0].0, 48);
    assert_eq!(bands(&render(48, vec![logo()]))[0].0, 72);
    assert_eq!(bands(&render(48, vec![logo()])).iter().map(|b| b.1).sum::<usize>(), 144);
    let tall = LayoutBlock::Logo {
        data_url: png(100, 3000, Rgba([0, 0, 0, 255])),
    };
    assert_eq!(bands(&render(48, vec![tall])).iter().map(|b| b.1).sum::<usize>(), 384);
}

/// A PNG header that claims a huge picture.
fn bomb() -> String {
    fn crc(data: &[u8]) -> u32 {
        !data.iter().fold(!0u32, |mut c, &b| {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
            c
        })
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend(20_000u32.to_be_bytes());
    ihdr.extend(20_000u32.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    for chunk in [ihdr, b"IDAT\x78\x9c\x03\x00\x00\x00\x00\x01".to_vec(), b"IEND".to_vec()] {
        out.extend((chunk.len() as u32 - 4).to_be_bytes());
        out.extend(&chunk);
        out.extend(crc(&chunk).to_be_bytes());
    }
    format!("data:image/png;base64,{}", STANDARD.encode(out))
}

#[test]
fn bad_logos_are_skipped_and_the_receipt_still_prints() {
    let after = || text("x", Align::Left, false, false);
    let bad = [
        "data:image/png;base64,AAAA".to_string(),
        "data:image/png;base64,!!!".to_string(),
        "http://example.com/logo.png".to_string(),
        String::new(),
        bomb(),
    ];
    for data_url in bad {
        assert_eq!(body(vec![LayoutBlock::Logo { data_url }, after()]), b"x\n");
    }
}
