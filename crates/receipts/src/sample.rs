use inv_core::{money::tax_included, Currency, PaymentMethod, Receipt, ReceiptLine, TaxTotal};

/// Made-up sale for previews and printer tests.
pub fn sample_receipt(currency: &Currency, tax_rate_bp: u32) -> Receipt {
    let scale = 10i64.pow(u32::from(currency.decimals.min(4)));
    let lines: Vec<ReceiptLine> = [
        ("Økologisk rugbrød", 1, 3200),
        ("Letmælk 1 l", 2, 1295),
        ("Mellemlagret ost 450 g", 1, 6995),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, quantity, hundredths))| {
        let unit_price_minor = hundredths * scale / 100;
        ReceiptLine {
            item_id: format!("sample-{}", i + 1),
            name: name.into(),
            quantity,
            unit_price_minor,
            total_minor: quantity * unit_price_minor,
            tax_rate_bp,
        }
    })
    .collect();
    let total_minor = lines.iter().map(|l| l.total_minor).sum();
    Receipt {
        id: "sample".into(),
        number: "K7-00042".into(),
        register_code: "K7".into(),
        seq: 42,
        issued_at: 1_798_550_700_000,
        lines,
        taxes: vec![TaxTotal {
            rate_bp: tax_rate_bp,
            gross_minor: total_minor,
            tax_minor: tax_included(total_minor, tax_rate_bp),
        }],
        total_minor,
        currency: currency.clone(),
        payment: PaymentMethod::Card,
        note: None,
        voided_at: None,
    }
}
