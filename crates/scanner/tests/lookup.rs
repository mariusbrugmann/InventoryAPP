mod mock;

use std::time::{Duration, Instant};

use inv_core::LookupResult;
use inv_scanner::{Concurrent, Lookup, OpenFacts, OpenLibrary, Provider, UpcItemDb};
use mock::{Mock, Reply};

const EAN: &str = "5449000000996";
const ISBN: &str = "9780306406157";

fn facts(base: &str) -> Box<dyn Provider> {
    Box::new(OpenFacts::new("Open Food Facts", base))
}

fn found(result: LookupResult) -> inv_core::ProductInfo {
    match result {
        LookupResult::Found { product } => product,
        other => panic!("expected a product, got {other:?}"),
    }
}

#[test]
fn open_facts_fields_are_requested_and_cleaned() {
    let mock = Mock::start(|_| {
        Reply::ok(
            r#"{"status":1,"product":{"product_name":"Coke","product_name_da":"  Coca-Cola \n Original ",
            "brands":"Coca-Cola, The Coca-Cola Company","categories":"Beverages, Sodas, en:cola-sodas","quantity":"330 ml"}}"#,
        )
    });
    let product = found(Lookup::new(vec![facts(&mock.url)]).find(EAN));
    assert_eq!(product.name, "Coca-Cola Original");
    assert_eq!(product.brand, "Coca-Cola");
    assert_eq!(product.category, "Cola sodas");
    assert_eq!(product.unit, "330 ml");
    assert_eq!(product.source, "Open Food Facts");
    let request = mock.requests().remove(0);
    assert!(request.path.starts_with(&format!("/api/v2/product/{EAN}.json?fields=")), "{}", request.path);
    assert_eq!(request.user_agent, "InventoryApp/0.1");
}

#[test]
fn open_library_answers_for_books_only() {
    let mock = Mock::start(|_| {
        Reply::ok(r#"{"ISBN:9780306406157":{"title":"Plasma","publishers":[{"name":"Plenum"}]}}"#)
    });
    let books = OpenLibrary::new(&mock.url);
    assert!(books.accepts(ISBN) && !books.accepts(EAN));
    let product = found(Lookup::new(vec![Box::new(books)]).find("0306406152"));
    assert_eq!(
        (product.name.as_str(), product.brand.as_str(), product.category.as_str()),
        ("Plasma", "Plenum", "Books")
    );
}

#[test]
fn upcitemdb_takes_the_last_category_segment() {
    let mock = Mock::start(|_| {
        Reply::ok(
            r#"{"code":"OK","items":[{"title":"Widget","brand":"Acme","category":"Home > Tools > Hammers"}]}"#,
        )
    });
    let product = found(Lookup::new(vec![Box::new(UpcItemDb::new(&mock.url))]).find(EAN));
    assert_eq!((product.name.as_str(), product.category.as_str()), ("Widget", "Hammers"));
}

#[test]
fn invalid_code_is_not_sent_anywhere() {
    let mock = Mock::start(|_| Reply::ok("{}"));
    assert_eq!(Lookup::new(vec![facts(&mock.url)]).find("4006381333932"), LookupResult::Invalid);
    assert!(mock.requests().is_empty());
}

#[test]
fn a_slow_provider_times_out_and_the_next_one_answers() {
    let slow = Mock::start(|_| Reply::ok("{}").after(Duration::from_secs(3)));
    let fast = Mock::start(|_| Reply::ok(r#"{"items":[{"title":"Widget"}]}"#));
    let lookup = Lookup::new(vec![facts(&slow.url), Box::new(UpcItemDb::new(&fast.url))])
        .with_budget(Duration::from_millis(300), Duration::from_secs(2));
    let started = Instant::now();
    assert_eq!(found(lookup.find(EAN)).name, "Widget");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn the_overall_budget_stops_the_chain() {
    let slow = Mock::start(|_| Reply::ok("{}").after(Duration::from_secs(3)));
    let lookup = Lookup::new(vec![facts(&slow.url), facts(&slow.url), facts(&slow.url)])
        .with_budget(Duration::from_millis(300), Duration::from_millis(400));
    let started = Instant::now();
    assert_eq!(lookup.find(EAN), LookupResult::Offline);
    assert!(started.elapsed() < Duration::from_millis(700));
}

#[test]
fn malformed_json_or_a_server_error_is_not_offline() {
    for reply in [Reply::ok("<html>oops"), Reply::status(500, ""), Reply::ok(r#"{"status":1,"product":[]}"#)]
    {
        let mock = Mock::start(move |_| reply.clone());
        assert_eq!(Lookup::new(vec![facts(&mock.url)]).find(EAN), LookupResult::NotFound);
    }
}

#[test]
fn offline_only_when_nothing_could_be_reached() {
    let dead = mock::unreachable_url();
    let offline = Lookup::new(vec![facts(&dead), Box::new(UpcItemDb::new(&dead))]);
    assert_eq!(offline.find(EAN), LookupResult::Offline);

    let missing = Mock::start(|_| Reply::status(404, r#"{"status":0}"#));
    let mixed = Lookup::new(vec![facts(&dead), facts(&missing.url)]);
    assert_eq!(mixed.find(EAN), LookupResult::NotFound);
}

#[test]
fn concurrent_sources_keep_priority_order() {
    let first = Mock::start(|_| {
        Reply::ok(r#"{"status":1,"product":{"product_name":"First"}}"#).after(Duration::from_millis(200))
    });
    let second = Mock::start(|_| Reply::ok(r#"{"status":1,"product":{"product_name":"Second"}}"#));
    let group = Concurrent::new("Open Facts", vec![facts(&first.url), facts(&second.url)]);
    assert_eq!(found(Lookup::new(vec![Box::new(group)]).find(EAN)).name, "First");
}

#[test]
fn concurrent_sources_fall_back_to_a_later_hit() {
    let second = Mock::start(|_| Reply::ok(r#"{"status":1,"product":{"product_name":"Second"}}"#));
    let group = Concurrent::new("Open Facts", vec![facts(&mock::unreachable_url()), facts(&second.url)]);
    assert_eq!(found(Lookup::new(vec![Box::new(group)]).find(EAN)).name, "Second");
}
