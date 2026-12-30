use inv_core::KeyStroke;
use inv_scanner::classify_burst;

fn keys(names: &[&str], gap_ms: f64) -> Vec<KeyStroke> {
    names.iter().enumerate().map(|(i, k)| KeyStroke { key: (*k).into(), at_ms: i as f64 * gap_ms }).collect()
}

#[test]
fn a_fast_burst_ended_by_enter_or_tab_is_a_scan() {
    assert_eq!(classify_burst(&keys(&["4", "0", "0", "6", "Enter"], 8.0)).as_deref(), Some("4006"));
    assert_eq!(
        classify_burst(&keys(&["Shift", "A", "Shift", "b", "1", "2", "Tab"], 8.0)).as_deref(),
        Some("Ab12")
    );
}

#[test]
fn human_typing_is_not_a_scan() {
    assert_eq!(classify_burst(&keys(&["4", "0", "0", "6", "Enter"], 120.0)), None);
}

#[test]
fn one_hiccup_does_not_reject_a_scan() {
    let mut burst = keys(&["1", "2", "3", "4", "5", "6", "Enter"], 10.0);
    for k in burst.iter_mut().skip(3) {
        k.at_ms += 90.0;
    }
    assert_eq!(classify_burst(&burst).as_deref(), Some("123456"));
}

#[test]
fn keys_typed_before_a_long_pause_are_not_part_of_the_code() {
    let mut burst = keys(&["x", "1", "2", "3", "4", "Enter"], 10.0);
    for k in burst.iter_mut().skip(1) {
        k.at_ms += 2000.0;
    }
    assert_eq!(classify_burst(&burst).as_deref(), Some("1234"));
}

#[test]
fn short_unterminated_or_edited_input_is_not_a_scan() {
    assert_eq!(classify_burst(&keys(&["1", "2", "3", "Enter"], 8.0)), None);
    assert_eq!(classify_burst(&keys(&["1", "2", "3", "4"], 8.0)), None);
    assert_eq!(classify_burst(&keys(&["1", "2", "Backspace", "3", "4", "Enter"], 8.0)), None);
    assert_eq!(classify_burst(&[]), None);
}
