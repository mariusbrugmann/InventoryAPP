//! Money is an integer count of minor units (øre, cents). Never a float.

use crate::dto::{Currency, SymbolPosition};

impl Currency {
    pub fn preset(code: &str) -> Option<Currency> {
        let (symbol, position) = match code {
            "DKK" | "SEK" | "NOK" => ("kr", SymbolPosition::After),
            "EUR" => ("€", SymbolPosition::After),
            _ => return None,
        };
        Some(Currency { code: code.into(), symbol: symbol.into(), decimals: 2, position })
    }

    /// `123456` -> `1.234,56 kr`. Nordic/continental separators for every currency.
    pub fn format(&self, minor: i64) -> String {
        let n = self.format_plain(minor);
        match self.position {
            _ if self.symbol.is_empty() => format!("{n} {}", self.code),
            SymbolPosition::After => format!("{n} {}", self.symbol),
            SymbolPosition::Before => match n.strip_prefix('-') {
                Some(rest) => format!("-{}{rest}", self.symbol),
                None => format!("{}{n}", self.symbol),
            },
        }
    }

    /// The number without a symbol: `1.234,56`.
    pub fn format_plain(&self, minor: i64) -> String {
        let scale = 10u64.pow(self.decimals as u32);
        let abs = minor.unsigned_abs();
        let digits = (abs / scale).to_string();
        let mut out = String::new();
        if minor < 0 {
            out.push('-');
        }
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push('.');
            }
            out.push(c);
        }
        if self.decimals > 0 {
            out.push_str(&format!(",{:0w$}", abs % scale, w = self.decimals as usize));
        }
        out
    }
}

/// Tax contained in a tax-inclusive amount, rounded half away from zero.
/// 25% is `2500` basis points: `tax_included(12500, 2500) == 2500`.
pub fn tax_included(gross_minor: i64, rate_bp: u32) -> i64 {
    let r = rate_bp as i128;
    let d = 10_000 + r;
    let n = gross_minor as i128 * r;
    let half = if n >= 0 { d / 2 } else { -(d / 2) };
    ((n + half) / d) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let kr = Currency::preset("DKK").unwrap();
        assert_eq!(kr.format(123456), "1.234,56 kr");
        assert_eq!(kr.format(-5), "-0,05 kr");
        assert_eq!(kr.format(100_000_000), "1.000.000,00 kr");
        let usd = Currency { code: "USD".into(), symbol: "$".into(), decimals: 2, position: SymbolPosition::Before };
        assert_eq!(usd.format(-1050), "-$10,50");
        let isk = Currency { code: "ISK".into(), symbol: "".into(), decimals: 0, position: SymbolPosition::After };
        assert_eq!(isk.format(1500), "1.500 ISK");
    }

    #[test]
    fn tax() {
        assert_eq!(tax_included(12500, 2500), 2500);
        assert_eq!(tax_included(1000, 2500), 200);
        assert_eq!(tax_included(999, 1200), 107);
        assert_eq!(tax_included(999, 0), 0);
        assert_eq!(tax_included(-12500, 2500), -2500);
    }
}
