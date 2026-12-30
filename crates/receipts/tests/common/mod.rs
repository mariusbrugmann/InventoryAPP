#![allow(dead_code)]

use inv_core::*;

pub fn dkk() -> Currency {
    Currency::preset("DKK").unwrap()
}

pub fn line(name: &str, quantity: i64, unit_price_minor: i64) -> ReceiptLine {
    ReceiptLine {
        item_id: "i".into(),
        name: name.into(),
        quantity,
        unit_price_minor,
        total_minor: quantity.saturating_mul(unit_price_minor),
        tax_rate_bp: 2500,
    }
}

/// Plain text of a layout, as paper would show it. Panics if anything is wider than the paper.
pub fn plain(layout: &ReceiptLayout) -> String {
    let columns = layout.columns as usize;
    let mut out = String::new();
    for block in &layout.blocks {
        let text = match block {
            LayoutBlock::Logo { .. } => "[logo]".to_string(),
            LayoutBlock::Barcode { value } => format!("[barcode {value}]"),
            LayoutBlock::Rule => "-".repeat(columns),
            LayoutBlock::Space => String::new(),
            LayoutBlock::Text { text, align, large, .. } => {
                let width = if *large { columns / 2 } else { columns };
                let len = text.chars().count();
                assert!(len <= width, "too wide ({len} > {width}): {text:?}");
                let pad = match align {
                    Align::Left => 0,
                    Align::Center => (width - len) / 2,
                    Align::Right => width - len,
                };
                format!("{}{text}", " ".repeat(pad))
            }
            LayoutBlock::Row { left, right, large, .. } => {
                let width = if *large { columns / 2 } else { columns };
                let (l, r) = (left.chars().count(), right.chars().count());
                let gap = usize::from(l > 0 && r > 0);
                assert!(l + r + gap <= width, "too wide row: {left:?} {right:?}");
                format!("{left}{}{right}", " ".repeat(width - l - r))
            }
        };
        out.push_str(&text);
        out.push('\n');
    }
    out
}
