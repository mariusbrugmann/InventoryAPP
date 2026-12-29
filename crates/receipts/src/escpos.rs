use inv_core::{Align, ApiResult, LayoutBlock, ReceiptLayout, ReceiptPrinter};

use crate::barcode::{module_width, symbology, Symbology};
use crate::logo::{self, Raster};
use crate::text::{clean, fits, width, wrap};

/// Font A is 12 dots wide.
pub const DOTS_PER_COLUMN: usize = 12;
/// Printable dots of an 80 mm head.
pub const MAX_DOTS: usize = 576;
/// Raster rows per command, small enough for the buffers of cheap printers.
const BAND_ROWS: usize = 128;

/// Turns a layout into the bytes for an ESC/POS receipt printer.
pub fn render_escpos(layout: &ReceiptLayout, printer: &ReceiptPrinter) -> ApiResult<Vec<u8>> {
    let columns = (layout.columns as usize).clamp(16, MAX_DOTS / DOTS_PER_COLUMN);
    let mut out = EscPos::new(columns);
    if printer.open_drawer {
        out.bytes.extend([0x1b, b'p', 0, 25, 250]);
    }
    for block in &layout.blocks {
        match block {
            LayoutBlock::Logo { data_url } => {
                // A broken logo must not keep a customer from getting a receipt.
                if let Some(raster) = logo::raster(data_url, columns * DOTS_PER_COLUMN) {
                    out.raster(&raster);
                }
            }
            LayoutBlock::Text {
                text,
                align,
                bold,
                large,
            } => out.text(text, *align, *bold, *large),
            LayoutBlock::Row {
                left,
                right,
                bold,
                large,
            } => out.row(left, right, *bold, *large),
            LayoutBlock::Rule => out.line(&"-".repeat(columns)),
            LayoutBlock::Space => out.line(""),
            LayoutBlock::Barcode { value } => out.receipt_barcode(value),
        }
    }
    out.feed(4);
    if printer.cut {
        out.bytes.extend([0x1d, b'V', 66, 0]);
    }
    Ok(out.bytes)
}

pub struct EscPos {
    pub bytes: Vec<u8>,
    columns: usize,
}

impl EscPos {
    /// Resets the printer and selects code page 1252.
    pub fn new(columns: usize) -> Self {
        Self {
            bytes: vec![0x1b, b'@', 0x1b, b't', 16],
            columns,
        }
    }

    fn line(&mut self, text: &str) {
        self.bytes.extend(clean(text).chars().map(cp1252));
        self.bytes.push(b'\n');
    }

    pub fn align(&mut self, align: Align) {
        let n = match align {
            Align::Left => 0,
            Align::Center => 1,
            Align::Right => 2,
        };
        self.bytes.extend([0x1b, b'a', n]);
    }

    fn style(&mut self, bold: bool, large: bool) {
        if bold {
            self.bytes.extend([0x1b, b'E', 1]);
        }
        if large {
            self.bytes.extend([0x1d, b'!', 0x11]);
        }
    }

    fn unstyle(&mut self, bold: bool, large: bool) {
        if large {
            self.bytes.extend([0x1d, b'!', 0]);
        }
        if bold {
            self.bytes.extend([0x1b, b'E', 0]);
        }
    }

    pub fn text(&mut self, text: &str, align: Align, bold: bool, large: bool) {
        if align != Align::Left {
            self.align(align);
        }
        self.style(bold, large);
        self.line(text);
        self.unstyle(bold, large);
        if align != Align::Left {
            self.align(Align::Left);
        }
    }

    fn row(&mut self, left: &str, right: &str, bold: bool, large: bool) {
        let columns = if large { self.columns / 2 } else { self.columns };
        let (left, right) = (clean(left), clean(right));
        self.style(bold, large);
        if fits(&left, &right, columns) {
            let gap = columns - width(&left) - width(&right);
            self.line(&format!("{left}{}{right}", " ".repeat(gap)));
        } else {
            for text in wrap(&left, columns) {
                self.line(&text);
            }
            for text in wrap(&right, columns) {
                self.line(&format!("{text:>columns$}"));
            }
        }
        self.unstyle(bold, large);
    }

    fn raster(&mut self, raster: &Raster) {
        self.align(Align::Center);
        for band in raster.bits.chunks(raster.stride * BAND_ROWS) {
            let rows = band.len() / raster.stride;
            self.bytes.extend([0x1d, b'v', b'0', 0]);
            self.bytes.extend((raster.stride as u16).to_le_bytes());
            self.bytes.extend((rows as u16).to_le_bytes());
            self.bytes.extend(band);
        }
        self.align(Align::Left);
    }

    fn receipt_barcode(&mut self, value: &str) {
        let value = clean(value);
        let dots = self.columns * DOTS_PER_COLUMN;
        // Receipt numbers are always Code128, whatever their length looks like.
        let bars = symbology(&value).and_then(|_| module_width(Symbology::Code128, &value, dots, 2));
        self.align(Align::Center);
        match bars {
            Some(module) => self.barcode(Symbology::Code128, &value, module as u8, 80),
            None => {
                for text in wrap(&value, self.columns) {
                    self.line(&text);
                }
            }
        }
        self.align(Align::Left);
    }

    /// `value` must be what `symbology` accepted and short enough to fit the paper.
    pub fn barcode(&mut self, kind: Symbology, value: &str, module: u8, height: u8) {
        let (m, data) = match kind {
            Symbology::Ean13 => (67, value.to_string()),
            Symbology::Ean8 => (68, value.to_string()),
            // `{B` selects code set B, where a literal `{` is doubled.
            Symbology::Code128 => (73, format!("{{B{}", value.replace('{', "{{"))),
        };
        let Ok(length) = u8::try_from(data.len()) else { return };
        self.bytes.extend([
            0x1d, b'h', height, 0x1d, b'w', module, 0x1d, b'H', 2, 0x1d, b'k', m, length,
        ]);
        self.bytes.extend(data.bytes());
        self.bytes.push(b'\n');
    }

    pub fn feed(&mut self, lines: u8) {
        self.bytes.extend([0x1b, b'd', lines]);
    }
}

/// Windows-1252, with a readable stand-in for what it lacks.
fn cp1252(c: char) -> u8 {
    const HIGH: &str = "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0Ž\0\0‘’“”•–—˜™š›œ\0žŸ";
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u8,
        'ł' => b'l',
        'Ł' => b'L',
        'đ' => b'd',
        'Đ' => b'D',
        'ć' | 'č' => b'c',
        'Ć' | 'Č' => b'C',
        'ę' | 'ě' => b'e',
        'ń' | 'ň' => b'n',
        'ř' => b'r',
        'ś' => b's',
        'ź' | 'ż' => b'z',
        '‐' | '‑' | '−' => b'-',
        _ => HIGH
            .chars()
            .position(|h| h == c && h != '\0')
            .map_or(b'?', |i| 0x80 + i as u8),
    }
}
