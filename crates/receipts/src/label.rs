use inv_core::{Align, ApiError, ApiResult, Currency, Item, LabelLanguage, LabelPrinter};

use crate::barcode::{module_width, modules, symbology, Symbology};
use crate::escpos::{EscPos, DOTS_PER_COLUMN, MAX_DOTS};
use crate::text::{clean, safe, width, wrap};

/// 203 dpi.
const DOTS_PER_MM: usize = 8;
const MARGIN: usize = 8;

/// Shelf or product labels in the printer's language.
pub fn render_label(item: &Item, currency: &Currency, printer: &LabelPrinter, copies: u32) -> ApiResult<Vec<u8>> {
    if !(20..=120).contains(&printer.width_mm) {
        return Err(ApiError::invalid(
            "width_mm",
            "Label width must be between 20 and 120 mm.",
        ));
    }
    if !(10..=200).contains(&printer.height_mm) {
        return Err(ApiError::invalid(
            "height_mm",
            "Label height must be between 10 and 200 mm.",
        ));
    }
    let code = item
        .barcode
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(item.sku.trim());
    let label = Label {
        name: clean(&item.name),
        price: clean(&safe(currency).format(item.price_minor)),
        code: clean(code),
        width: printer.width_mm as usize * DOTS_PER_MM,
        height: printer.height_mm as usize * DOTS_PER_MM,
        copies: copies.clamp(1, 100),
    };
    Ok(match printer.language {
        LabelLanguage::Zpl => label.zpl().into_bytes(),
        LabelLanguage::EscPos => label.escpos(),
    })
}

struct Label {
    name: String,
    price: String,
    code: String,
    width: usize,
    height: usize,
    copies: u32,
}

/// At most two lines, the second ending in `...` when the name is cut.
fn two_lines(name: &str, columns: usize) -> Vec<String> {
    let mut lines = wrap(name, columns);
    if lines.len() > 2 {
        lines.truncate(2);
        let kept: String = lines[1].chars().take(columns.saturating_sub(3)).collect();
        lines[1] = format!("{}...", kept.trim_end());
    }
    lines
}

/// A field in `^FH` form: the characters ZPL would read as commands become `_hex`.
fn field(text: &str) -> String {
    let mut out = String::from("^FH^FD");
    for c in text.chars() {
        match c {
            '^' | '~' | '\\' | '_' => out.push_str(&format!("_{:02X}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push_str("^FS\n");
    out
}

impl Label {
    fn zpl(&self) -> String {
        let (w, h) = (self.width, self.height);
        let inner = w - 2 * MARGIN;
        // The scalable font averages a little over half its height per character.
        let advance = |size: usize| (size * 11 / 20).max(1);
        let mut out = format!("^XA^CI28^PW{w}^LL{h}^LH0,0\n");
        let mut y = MARGIN;
        let mut centred = |y: usize, size: usize, text: &str| {
            out.push_str(&format!(
                "^FO{MARGIN},{y}^A0N,{size},{size}^FB{inner},1,0,C{}",
                field(text)
            ));
        };

        let name_size = (h / 8).clamp(18, 40);
        for line in two_lines(&self.name, inner / advance(name_size)) {
            centred(y, name_size, &line);
            y += name_size;
        }
        y += MARGIN / 2;
        let price_size = (h / 4).clamp(24, 90).min(inner * 20 / (11 * width(&self.price).max(1)));
        centred(y, price_size, &self.price);
        y += price_size + MARGIN;

        self.zpl_code(&mut out, y);
        out.push_str(&format!("^PQ{}\n^XZ\n", self.copies));
        out
    }

    fn zpl_code(&self, out: &mut String, y: usize) {
        /// Room under the bars for the printed digits.
        const DIGITS: usize = 28;
        const MIN_BARS: usize = 40;
        const TEXT: usize = 20;
        let room = self.height.saturating_sub(y);
        let bars = symbology(&self.code)
            .filter(|_| room >= MIN_BARS + DIGITS)
            .and_then(|kind| module_width(kind, &self.code, self.width, 3).map(|module| (kind, module)));
        let Some((kind, module)) = bars else {
            if !self.code.is_empty() && room >= TEXT {
                let inner = self.width - 2 * MARGIN;
                out.push_str(&format!(
                    "^FO{MARGIN},{y}^A0N,{TEXT},{TEXT}^FB{inner},1,0,C{}",
                    field(&self.code)
                ));
            }
            return;
        };
        let height = (room - DIGITS).min(120);
        let x = (self.width - modules(kind, &self.code).0 * module) / 2;
        // EAN check digits are computed by the printer.
        let (command, data) = match kind {
            Symbology::Ean13 => (format!("^BEN,{height},Y,N"), self.code[..12].to_string()),
            Symbology::Ean8 => (format!("^B8N,{height},Y,N"), self.code[..7].to_string()),
            // `>:` starts code set B, in which `>` itself is written `>0`.
            Symbology::Code128 => (
                format!("^BCN,{height},Y,N,N"),
                format!(">:{}", self.code.replace('>', ">0")),
            ),
        };
        out.push_str(&format!("^FO{x},{y}^BY{module},2,{height}{command}{}", field(&data)));
    }

    fn escpos(&self) -> Vec<u8> {
        let dots = self.width.min(MAX_DOTS);
        let columns = dots / DOTS_PER_COLUMN;
        let mut out = EscPos::new(columns);
        let start = out.bytes.len();
        out.align(Align::Center);
        for line in two_lines(&self.name, columns) {
            out.text(&line, Align::Left, false, false);
        }
        let large = width(&self.price) <= columns / 2;
        out.text(&self.price, Align::Left, true, large);
        let bars =
            symbology(&self.code).and_then(|kind| module_width(kind, &self.code, dots, 3).map(|module| (kind, module)));
        match bars {
            Some((kind, module)) => out.barcode(kind, &self.code, module as u8, 64),
            None => {
                for line in wrap(&self.code, columns) {
                    out.text(&line, Align::Left, false, false);
                }
            }
        }
        out.align(Align::Left);
        out.feed(3);
        let one = out.bytes.split_off(start);
        for _ in 0..self.copies {
            out.bytes.extend(&one);
        }
        out.bytes
    }
}
