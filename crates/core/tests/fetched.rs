//! Results of HTML that was fetched elsewhere: where it came from, and the warnings of the code
//! that fetched it.
#![expect(
    clippy::unwrap_used,
    reason = "a conversion that fails should stop the test"
)]

use html_to_markdown_converter::{
    Conversion, Mode, Options, Source, SourceKind, Warning, WarningCode, convert,
};

fn blocked() -> Conversion {
    let html =
        "<title>Just a moment...</title><p>Checking your browser before accessing the site.</p>";
    convert(html, &Options::new().with_mode(Mode::Full)).unwrap()
}

fn codes(conversion: &Conversion) -> Vec<WarningCode> {
    conversion.warnings().iter().map(Warning::code).collect()
}

#[test]
fn a_fetched_source_says_where_the_html_came_from() {
    let conversion = convert("<p>Hello</p>", &Options::new())
        .unwrap()
        .with_source(Source::fetched(
            "https://example.com/final",
            Some("req-1".into()),
            2,
        ));
    let source = conversion.source();
    assert_eq!(source.kind(), SourceKind::Oxylabs);
    assert_eq!(source.final_url(), Some("https://example.com/final"));
    assert_eq!(source.request_id(), Some("req-1"));
    assert_eq!(source.requests(), 2);
    let json = serde_json::to_value(&conversion).unwrap();
    assert_eq!(
        json["source"],
        serde_json::json!({"kind": "oxylabs", "final_url": "https://example.com/final", "request_id": "req-1", "requests": 2})
    );
}

#[test]
fn a_warning_with_a_new_code_comes_last() {
    let conversion = blocked();
    let before = codes(&conversion);
    let conversion = conversion.with_warning(Warning::new(
        WarningCode::FetchedViaOxylabs,
        "the page was fetched through the Oxylabs Web API".into(),
        1,
    ));
    let after = codes(&conversion);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.last(), Some(&WarningCode::FetchedViaOxylabs));
}

#[test]
fn a_warning_with_a_code_already_there_replaces_it_in_place() {
    let conversion = blocked();
    let position = codes(&conversion)
        .iter()
        .position(|code| *code == WarningCode::ContentUnusable)
        .expect("a verification page is unusable content");
    let conversion = conversion.with_warning(Warning::new(
        WarningCode::ContentUnusable,
        "the HTML looks like a verification or CAPTCHA page".into(),
        1,
    ));
    let warning = &conversion.warnings()[position];
    assert_eq!(warning.code(), WarningCode::ContentUnusable);
    assert_eq!(
        warning.message(),
        "the HTML looks like a verification or CAPTCHA page"
    );
    let unusable = codes(&conversion)
        .iter()
        .filter(|code| **code == WarningCode::ContentUnusable)
        .count();
    assert_eq!(unusable, 1);
}

#[test]
fn a_fetched_page_drops_the_status_of_the_html_given_before() {
    let options = Options::new().with_http_status(403);
    assert_eq!(options.http_status(), Some(403));
    let options = options.without_http_status();
    assert_eq!(options.http_status(), None);
    let short = "<p>Welcome.</p>";
    let given = convert(short, &Options::new().with_http_status(403)).unwrap();
    let fetched = convert(short, &options).unwrap();
    assert_ne!(given.signals().verdict(), fetched.signals().verdict());
}

#[test]
fn the_fallback_codes_are_shown_and_have_their_names() {
    for (code, name) in [
        (
            WarningCode::FallbackNotConfigured,
            "fallback_not_configured",
        ),
        (WarningCode::FallbackNoUrl, "fallback_no_url"),
        (WarningCode::FetchedViaOxylabs, "fetched_via_oxylabs"),
        (WarningCode::FallbackFailed, "fallback_failed"),
    ] {
        assert!(code.is_shown(), "{name}");
        assert_eq!(code.as_str(), name);
        assert_eq!(serde_json::to_value(code).unwrap(), name);
    }
}
