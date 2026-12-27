//! The names of modes, verdicts, source kinds and warning codes: `as_str` and `Display` give the
//! name the JSON result uses.

use html_to_markdown_converter::{Mode, SourceKind, Verdict, WarningCode};

fn json_name(value: impl serde::Serialize) -> Option<String> {
    serde_json::to_value(value)
        .ok()?
        .as_str()
        .map(str::to_owned)
}

#[test]
fn modes_are_named_as_in_json() {
    for (mode, name) in [(Mode::Llm, "llm"), (Mode::Full, "full")] {
        assert_eq!(mode.as_str(), name);
        assert_eq!(json_name(mode).as_deref(), Some(name));
        assert_eq!(mode.to_string(), name);
    }
}

#[test]
fn verdicts_are_named_as_in_json() {
    for verdict in [
        Verdict::Ok,
        Verdict::Thin,
        Verdict::Empty,
        Verdict::JsShell,
        Verdict::Challenge,
        Verdict::AccessDenied,
        Verdict::RateLimited,
        Verdict::ErrorPage,
    ] {
        assert_eq!(json_name(verdict).as_deref(), Some(verdict.as_str()));
        assert_eq!(verdict.to_string(), verdict.as_str());
    }
}

#[test]
fn source_kinds_and_warning_codes_are_named_as_in_json() {
    for kind in [SourceKind::Input, SourceKind::Oxylabs] {
        assert_eq!(json_name(kind).as_deref(), Some(kind.as_str()));
        assert_eq!(kind.to_string(), kind.as_str());
    }
    let code = WarningCode::ExtractionFallback;
    assert_eq!(code.to_string(), "extraction_fallback");
}
