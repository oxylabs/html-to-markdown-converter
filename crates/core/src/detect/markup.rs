//! Markup patterns: words in the addresses of scripts and frames, in form actions, and in ids
//! and class names.

use crate::dom::{Dom, Element};

use super::patterns::{Kind, PATTERNS};

/// Whether a `<script>` is JavaScript a browser runs, not data such as JSON-LD: no type, a
/// JavaScript MIME type, or `module`.
fn runs(element: &Element) -> bool {
    let Some(kind) = element.attr("type") else {
        return true;
    };
    let kind = kind
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    kind.is_empty()
        || kind == "module"
        || matches!(
            kind.strip_prefix("text/")
                .or_else(|| kind.strip_prefix("application/")),
            Some("javascript" | "ecmascript" | "x-javascript" | "x-ecmascript" | "jscript")
        )
}

/// Matches the markup patterns on every element; returns the number of scripts that run.
pub(super) fn match_markup(dom: &Dom, matched: &mut Vec<usize>) -> u64 {
    let mut scripts = 0u64;
    let mut found = |kind: Kind, value: &str| {
        let lower = value.to_ascii_lowercase();
        for (index, pattern) in PATTERNS.iter().enumerate() {
            if pattern.kind == kind && lower.contains(pattern.needle) {
                matched.push(index);
            }
        }
    };
    for id in dom.ids() {
        let Some(element) = dom.element(id) else {
            continue;
        };
        match element.html_name().map(|name| &**name) {
            Some("script") => {
                scripts += u64::from(runs(element));
                if let Some(src) = element.attr("src") {
                    found(Kind::Source, src);
                }
            }
            Some("iframe") => {
                if let Some(src) = element.attr("src") {
                    found(Kind::Source, src);
                }
            }
            Some("form") => {
                if let Some(action) = element.attr("action") {
                    found(Kind::FormAction, action);
                }
            }
            _ => {}
        }
        if let Some(value) = element.attr("id") {
            found(Kind::Markup, value);
        }
        if let Some(classes) = element.attr("class") {
            for class in classes.split_ascii_whitespace() {
                found(Kind::Markup, class);
            }
        }
    }
    scripts
}
