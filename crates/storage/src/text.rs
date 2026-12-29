//! Text matching that knows æøåäö. SQLite's LIKE and NOCASE only fold ASCII, so folded
//! text is stored beside the original.

use rusqlite::types::Value;

pub fn fold(parts: &[&str]) -> String {
    parts.join("\n").to_lowercase()
}

/// Adds one condition per word, so words match in any order and across fields.
/// `instr` has no wildcards, so `%` and `_` are ordinary characters.
pub fn match_words(search: &str, sql: &mut String, params: &mut Vec<Value>) {
    for word in search.to_lowercase().split_whitespace() {
        sql.push_str(" AND instr(search, ?) > 0");
        params.push(word.to_owned().into());
    }
}

/// Trimmed, with blank meaning absent.
pub fn optional(text: Option<&str>) -> Option<String> {
    text.map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned)
}
