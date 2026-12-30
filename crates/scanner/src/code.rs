const MAX_TEXT_CHARS: usize = 256;

/// The canonical GTIN behind a typed or scanned number, if its check digit holds.
///
/// UPC-A and zero-padded GTIN-14 become EAN-13, and ISBN-10 becomes ISBN-13, so one
/// product has one code however it was scanned.
pub fn normalize(input: &str) -> Option<String> {
    let compact: String = input.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if compact.len() == 10 {
        return isbn13_from_isbn10(&compact);
    }
    if !compact.bytes().all(|b| b.is_ascii_digit()) || !gtin_check_holds(&compact) {
        return None;
    }
    match compact.len() {
        8 | 13 => Some(compact),
        12 => Some(format!("0{compact}")),
        14 => Some(match compact.strip_prefix("000000") {
            Some(ean8) => ean8.to_owned(),
            None => compact.strip_prefix('0').map_or_else(|| compact.clone(), str::to_owned),
        }),
        _ => None,
    }
}

/// What to file any scanned code under: its GTIN when it carries one, else the text itself.
pub fn canonical(input: &str) -> Option<String> {
    let text = input.trim();
    if text.chars().any(char::is_control) {
        return None;
    }
    if let Some(gtin) = normalize(text).or_else(|| gs1_gtin(text)) {
        return Some(gtin);
    }
    (!text.is_empty() && text.chars().count() <= MAX_TEXT_CHARS).then(|| text.to_owned())
}

/// Application identifier 01 is always followed by a 14-digit GTIN.
fn gs1_gtin(text: &str) -> Option<String> {
    let after = if let Some(element) = text.strip_prefix("(01)") {
        element
    } else if text.starts_with("https://") || text.starts_with("http://") {
        let path = text.split(['?', '#']).next()?;
        path.split_once("/01/")?.1
    } else {
        return None;
    };
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    matches!(digits.len(), 8 | 12 | 13 | 14).then(|| normalize(&digits)).flatten()
}

/// Weights alternate 3, 1 leftwards from the digit beside the check digit.
fn gtin_check_holds(digits: &str) -> bool {
    !digits.is_empty() && weighted_sum(digits.bytes().rev(), [1, 3]).is_multiple_of(10)
}

fn weighted_sum(ascii_digits: impl Iterator<Item = u8>, weights: [u32; 2]) -> u32 {
    ascii_digits.zip(weights.into_iter().cycle()).map(|(d, w)| u32::from(d - b'0') * w).sum()
}

fn isbn13_from_isbn10(isbn: &str) -> Option<String> {
    let mut sum = 0;
    for (i, c) in isbn.chars().enumerate() {
        let value = match c {
            'x' | 'X' if i == 9 => 10,
            _ => c.to_digit(10)?,
        };
        sum += value * (10 - i as u32);
    }
    if !sum.is_multiple_of(11) {
        return None;
    }
    // Nine ASCII digits: the loop above rejected anything else in these positions.
    let body = format!("978{}", &isbn[..9]);
    let check = (10 - weighted_sum(body.bytes(), [1, 3]) % 10) % 10;
    Some(format!("{body}{check}"))
}
