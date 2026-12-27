//! The core's `content_unusable` message names no switch of one language or tool: each package
//! adds its own advice on fetching the page again.

use html_to_markdown_converter::{Options, WarningCode, convert};

#[test]
fn the_unusable_page_message_names_no_surface() {
    let result = convert("<!doctype html><p>x</p>", &Options::new()).expect("converts");
    let warning = result
        .warnings()
        .iter()
        .find(|w| w.code() == WarningCode::ContentUnusable)
        .expect("warned");
    for word in [
        "refetch=",
        "refetch:",
        "--",
        "MCP",
        "convertAsync",
        "convert_url",
    ] {
        assert!(!warning.message().contains(word), "{}", warning.message());
    }
    assert!(
        warning.message().contains("fetch the page again"),
        "{}",
        warning.message()
    );
}

#[test]
fn the_message_names_an_http_status_that_decides_the_verdict() {
    let options = Options::new().with_http_status(403);
    let result = convert("<!doctype html><p>Forbidden</p>", &options).expect("converts");
    let warning = result
        .warnings()
        .iter()
        .find(|w| w.code() == WarningCode::ContentUnusable)
        .expect("warned");
    assert!(
        warning.message().contains("(HTTP status 403)"),
        "{}",
        warning.message()
    );
}
