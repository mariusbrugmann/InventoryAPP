use chrono::{Local, TimeZone};
use inv_core::{Align, LayoutBlock, PaymentMethod, Receipt, ReceiptLine, ReceiptTemplate};

use crate::text::{clean, fits, safe, width, wrap};

/// Below this many characters beside the amount, the name gets lines of its own.
const MIN_NAME_COLUMNS: usize = 8;

/// Lays a receipt out for the template's paper. The preview and the printer both use this.
pub fn layout(receipt: &Receipt, template: &ReceiptTemplate, store_name: &str) -> inv_core::ReceiptLayout {
    let columns = template.paper.columns();
    let mut page = Page {
        columns: columns as usize,
        blocks: Vec::new(),
    };
    let currency = safe(&receipt.currency);

    if template.show_logo {
        if let Some(logo) = &template.logo {
            page.blocks.push(LayoutBlock::Logo { data_url: logo.clone() });
        }
    }
    if receipt.voided_at.is_some() {
        page.text("*** VOIDED ***", Align::Center, true, true);
        page.text("This receipt is not valid", Align::Center, true, false);
        page.rule();
    }

    let title = if clean(&template.title).trim().is_empty() {
        store_name
    } else {
        &template.title
    };
    page.text(title, Align::Center, true, false);
    for line in template.header.lines() {
        page.text(line, Align::Center, false, false);
    }

    let number = if template.show_number {
        clean(&receipt.number)
    } else {
        String::new()
    };
    let date = Local
        .timestamp_millis_opt(receipt.issued_at)
        .single()
        .filter(|_| template.show_date)
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    page.pair(&number, &date, false);

    page.rule();
    for line in &receipt.lines {
        page.item(line, currency.format_plain(line.total_minor));
        if template.show_unit_price && line.quantity != 1 {
            let each = currency.format_plain(line.unit_price_minor);
            page.text(&format!("{} x {each}", line.quantity), Align::Left, false, false);
            page.indent_last();
        }
    }
    page.rule();

    page.total(&clean(&currency.format(receipt.total_minor)));
    if template.show_tax {
        for tax in &receipt.taxes {
            page.pair(
                &format!("VAT {}", percent(tax.rate_bp)),
                &currency.format_plain(tax.tax_minor),
                false,
            );
        }
    }
    if template.show_payment {
        let method = match receipt.payment {
            PaymentMethod::Cash => "Cash",
            PaymentMethod::Card => "Card",
            PaymentMethod::Mobile => "Mobile",
            PaymentMethod::Other => "Other",
        };
        page.pair("Paid by", method, false);
    }

    let footer: Vec<&str> = template
        .footer
        .lines()
        .filter(|l| !clean(l).trim().is_empty())
        .collect();
    if !footer.is_empty() {
        page.blocks.push(LayoutBlock::Space);
        for line in footer {
            page.text(line, Align::Center, false, false);
        }
    }
    let code = clean(&receipt.number);
    if template.show_barcode && !code.is_empty() {
        page.blocks.push(LayoutBlock::Barcode { value: code });
    }

    inv_core::ReceiptLayout {
        columns,
        blocks: page.blocks,
    }
}

fn percent(rate_bp: u32) -> String {
    let (whole, hundredths) = (rate_bp / 100, rate_bp % 100);
    if hundredths == 0 {
        format!("{whole}%")
    } else {
        let fraction = format!("{hundredths:02}");
        format!("{whole},{}%", fraction.trim_end_matches('0'))
    }
}

struct Page {
    columns: usize,
    blocks: Vec<LayoutBlock>,
}

impl Page {
    fn text(&mut self, text: &str, align: Align, bold: bool, large: bool) {
        let columns = if large { self.columns / 2 } else { self.columns };
        for text in wrap(text, columns) {
            self.blocks.push(LayoutBlock::Text {
                text,
                align,
                bold,
                large,
            });
        }
    }

    /// `wrap` collapses leading spaces, so the indent is added afterwards.
    fn indent_last(&mut self) {
        if let Some(LayoutBlock::Text { text, .. }) = self.blocks.last_mut() {
            if width(text) + 2 <= self.columns {
                text.insert_str(0, "  ");
            }
        }
    }

    fn rule(&mut self) {
        if !matches!(self.blocks.last(), None | Some(LayoutBlock::Rule)) {
            self.blocks.push(LayoutBlock::Rule);
        }
    }

    fn row(&mut self, left: String, right: String, bold: bool, large: bool) {
        self.blocks.push(LayoutBlock::Row {
            left,
            right,
            bold,
            large,
        });
    }

    /// A row when both ends fit, otherwise one under the other.
    fn pair(&mut self, left: &str, right: &str, bold: bool) {
        if !left.is_empty() && !right.is_empty() && fits(left, right, self.columns) {
            self.row(left.into(), right.into(), bold, false);
        } else {
            self.text(left, Align::Left, bold, false);
            self.text(right, Align::Right, bold, false);
        }
    }

    fn item(&mut self, line: &ReceiptLine, amount: String) {
        let name = if line.quantity == 1 {
            clean(&line.name)
        } else {
            format!("{} x {}", line.quantity, clean(&line.name))
        };
        let beside = self.columns.saturating_sub(width(&amount) + 1);
        if beside >= MIN_NAME_COLUMNS || width(&name) <= beside {
            let mut lines = wrap(&name, beside).into_iter();
            self.row(lines.next().unwrap_or_default(), amount, false, false);
            for text in lines {
                self.blocks.push(LayoutBlock::Text {
                    text,
                    align: Align::Left,
                    bold: false,
                    large: false,
                });
            }
        } else {
            self.text(&name, Align::Left, false, false);
            self.pair("", &amount, false);
        }
    }

    fn total(&mut self, amount: &str) {
        if fits("Total", amount, self.columns / 2) {
            self.row("Total".into(), amount.into(), true, true);
        } else {
            self.pair("Total", amount, true);
        }
    }
}
