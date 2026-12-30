use inv_scanner::{canonical, normalize};

#[test]
fn accepts_each_gtin_family_and_strips_separators() {
    assert_eq!(normalize(" 40-06381 333931 ").as_deref(), Some("4006381333931"));
    assert_eq!(normalize("96385074").as_deref(), Some("96385074"));
    assert_eq!(normalize("15012345678907").as_deref(), Some("15012345678907"));
}

#[test]
fn upc_a_and_its_ean_13_form_are_the_same_product() {
    assert_eq!(normalize("036000291452"), normalize("0036000291452"));
    assert_eq!(normalize("036000291452").as_deref(), Some("0036000291452"));
    assert_eq!(normalize("00036000291452").as_deref(), Some("0036000291452"));
}

#[test]
fn isbn_10_becomes_isbn_13() {
    assert_eq!(normalize("0-306-40615-2").as_deref(), Some("9780306406157"));
    assert_eq!(normalize("080442957x").as_deref(), Some("9780804429573"));
}

#[test]
fn wrong_check_digit_or_non_digits_are_rejected() {
    for bad in [
        "4006381333932",
        "036000291453",
        "96385075",
        "0306406153",
        "abc",
        "",
        "123",
        "40063813339X1",
        "４００６３８１３３３９３１",
    ] {
        assert_eq!(normalize(bad), None, "{bad}");
    }
}

#[test]
fn canonical_prefers_gtin_then_gs1_then_text() {
    assert_eq!(canonical("036000291452\r").as_deref(), Some("0036000291452"));
    assert_eq!(canonical("https://id.gs1.org/01/09506000134352/10/AB?x=1").as_deref(), Some("9506000134352"));
    assert_eq!(canonical("(01)09506000134352(17)261231").as_deref(), Some("9506000134352"));
    assert_eq!(canonical("  SHELF-A 12  ").as_deref(), Some("SHELF-A 12"));
    assert_eq!(canonical("https://example.com/01/123").as_deref(), Some("https://example.com/01/123"));
}

#[test]
fn canonical_rejects_empty_oversized_and_control_characters() {
    assert_eq!(canonical("   "), None);
    assert_eq!(canonical(&"a".repeat(257)), None);
    assert_eq!(canonical("ab\u{0}cd"), None);
    assert_eq!(canonical(&"é".repeat(256)).map(|c| c.chars().count()), Some(256));
}
