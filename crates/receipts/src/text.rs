use inv_core::Currency;

/// Drops control characters so user text can never carry printer commands.
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if matches!(c, '\t' | '\n' | '\r') { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect()
}

pub fn width(s: &str) -> usize {
    s.chars().count()
}

/// Word wrap; a word longer than the line is broken.
pub fn wrap(s: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in clean(s).split_whitespace() {
        if !line.is_empty() && width(&line) + 1 + width(word) > columns {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        for c in word.chars() {
            if width(&line) == columns {
                lines.push(std::mem::take(&mut line));
            }
            line.push(c);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Whether two ends of a row fit on one line with a space between them.
pub fn fits(left: &str, right: &str, columns: usize) -> bool {
    width(left) + usize::from(!left.is_empty() && !right.is_empty()) + width(right) <= columns
}

/// The currency comes from settings, and an absurd `decimals` would overflow the formatter.
pub fn safe(currency: &Currency) -> Currency {
    Currency {
        decimals: currency.decimals.min(4),
        ..currency.clone()
    }
}
