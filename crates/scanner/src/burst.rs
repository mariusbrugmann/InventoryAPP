use inv_core::KeyStroke;

const MAX_MEDIAN_GAP_MS: f64 = 35.0;
/// Longer than any scanner stutter, so whatever came before was typed by someone else.
const NEW_BURST_PAUSE_MS: f64 = 500.0;
const MIN_CODE_CHARS: usize = 4;
const MODIFIERS: [&str; 7] = ["Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock", "NumLock"];

/// The code, if these key presses came from a keyboard-wedge scanner rather than a person.
pub fn classify_burst(keys: &[KeyStroke]) -> Option<String> {
    let keys: Vec<&KeyStroke> = keys.iter().filter(|k| !MODIFIERS.contains(&k.key.as_str())).collect();
    let start = keys
        .windows(2)
        .rposition(|pair| pair[1].at_ms - pair[0].at_ms >= NEW_BURST_PAUSE_MS)
        .map_or(0, |i| i + 1);
    let burst = &keys[start..];
    let (terminator, typed) = burst.split_last()?;
    if !matches!(terminator.key.as_str(), "Enter" | "Tab") || typed.len() < MIN_CODE_CHARS {
        return None;
    }

    let mut gaps: Vec<f64> = burst.windows(2).map(|pair| pair[1].at_ms - pair[0].at_ms).collect();
    gaps.sort_by(f64::total_cmp);
    if gaps[gaps.len() / 2] >= MAX_MEDIAN_GAP_MS {
        return None;
    }

    // Named keys such as "Backspace" are longer than one character.
    typed
        .iter()
        .map(|k| {
            let mut chars = k.key.chars();
            chars.next().filter(|c| chars.next().is_none() && !c.is_control())
        })
        .collect()
}
