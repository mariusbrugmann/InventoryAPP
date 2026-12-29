//! Product text arrives from crowd-sourced databases; tidy it before it reaches a form.

const NAME_CHARS: usize = 120;
const BRAND_CHARS: usize = 60;
const CATEGORY_CHARS: usize = 60;
const UNIT_CHARS: usize = 30;

fn clean(text: &str, max_chars: usize) -> String {
    let words: Vec<&str> =
        text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    words.join(" ").chars().take(max_chars).collect::<String>().trim_end().to_owned()
}

pub fn name(text: &str) -> String {
    clean(text, NAME_CHARS)
}

pub fn unit(text: &str) -> String {
    clean(text, UNIT_CHARS)
}

/// The first of a comma-separated list.
pub fn brand(list: &str) -> String {
    clean(list.split(',').next().unwrap_or_default(), BRAND_CHARS)
}

/// The most specific readable entry of a general-to-specific list. Entries tagged with a
/// language other than English are skipped.
pub fn category<'a>(entries: impl DoubleEndedIterator<Item = &'a str>) -> String {
    entries.rev().filter_map(|entry| readable_category(entry.trim())).next().unwrap_or_default()
}

fn readable_category(entry: &str) -> Option<String> {
    let text = match entry.split_once(':') {
        Some(("en", slug)) => capitalise(&slug.replace('-', " ")),
        Some((lang, _)) if lang.len() == 2 => return None,
        _ => entry.to_owned(),
    };
    let text = clean(&text, CATEGORY_CHARS);
    let meaningless = ["", "null", "undefined", "unknown"].contains(&text.to_lowercase().as_str());
    (!meaningless).then_some(text)
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
