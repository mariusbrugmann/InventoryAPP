//! What a barcode needs on paper, shared by receipts and labels.

/// Narrowest bar that still scans reliably at 203 dpi.
const MIN_MODULE_DOTS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbology {
    Ean13,
    Ean8,
    Code128,
}

/// `None` when the value cannot be encoded as it stands; altering it would scan as something else.
pub fn symbology(value: &str) -> Option<Symbology> {
    if value.is_empty() || !value.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return None;
    }
    Some(match value.len() {
        13 if check_digit_ok(value) => Symbology::Ean13,
        8 if check_digit_ok(value) => Symbology::Ean8,
        _ => Symbology::Code128,
    })
}

fn check_digit_ok(value: &str) -> bool {
    value.bytes().all(|b| b.is_ascii_digit())
        && value
            .bytes()
            .rev()
            .enumerate()
            .map(|(i, b)| u32::from(b - b'0') * if i % 2 == 0 { 1 } else { 3 })
            .sum::<u32>()
            % 10
            == 0
}

/// Bar modules in the symbol, and the blank modules needed around it.
pub fn modules(symbology: Symbology, value: &str) -> (usize, usize) {
    match symbology {
        Symbology::Ean13 => (95, 18),
        Symbology::Ean8 => (67, 14),
        Symbology::Code128 => (11 * (value.len() + 2) + 13, 20),
    }
}

/// Dots per module, `None` when the bars cannot fit legibly in `dots`.
pub fn module_width(symbology: Symbology, value: &str, dots: usize, preferred: usize) -> Option<usize> {
    let (bars, quiet) = modules(symbology, value);
    Some((dots / (bars + quiet)).min(preferred)).filter(|w| *w >= MIN_MODULE_DOTS)
}
