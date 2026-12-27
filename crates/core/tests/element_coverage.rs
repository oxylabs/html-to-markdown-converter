//! Every HTML element the converter has a rule for appears in at least one fixture's input.

use std::path::Path;

/// The elements with a rule of their own, or a group's rule.
#[rustfmt::skip]
const ELEMENTS: &[&str] = &[
    "html", "body", "main", "article", "section", "div", "header", "footer", "nav", "aside",
    "search", "center", "hgroup", "form", "fieldset", "figure", "dialog", "p", "address", "legend",
    "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "listing", "xmp", "plaintext", "ul",
    "ol", "menu", "dir", "li", "dl", "dt", "dd", "table", "caption", "thead", "tbody", "tfoot",
    "tr", "th", "td", "colgroup", "col", "hr", "details", "summary", "figcaption", "a", "img",
    "picture", "source", "video", "audio", "iframe", "embed", "object", "strong", "b", "em", "i",
    "cite", "dfn", "var", "s", "strike", "del", "code", "kbd", "samp", "tt", "sub", "sup", "q",
    "br", "wbr", "ruby", "rt", "rp", "u", "ins", "mark", "small", "big", "font", "span", "abbr",
    "acronym", "time", "data", "bdi", "bdo", "label", "output", "meter", "progress", "slot",
    "button", "textarea", "math", "template", "svg", "script", "style", "noscript", "noembed",
    "noframes", "head", "title", "meta", "link", "base", "input", "select", "option", "optgroup",
    "datalist", "canvas", "map", "area", "track", "param",
];

/// Whether `html` has a start tag of `element`.
fn has_start_tag(html: &str, element: &str) -> bool {
    let html = html.to_ascii_lowercase();
    let tag = format!("<{element}");
    html.match_indices(&tag).any(|(at, _)| {
        html.get(at + tag.len()..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|ch| !(ch.is_ascii_alphanumeric() || ch == '-'))
    })
}

#[test]
fn every_element_appears_in_a_fixture() {
    let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let cases_dir = fixture_runner::fixtures_dir(&default).join("cases");
    let cases = fixture_runner::discover(&cases_dir).expect("the fixtures load");
    let inputs: Vec<String> = cases
        .iter()
        .filter_map(|case| std::fs::read(case.dir.join(&case.file.input)).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect();
    let missing: Vec<&str> = ELEMENTS
        .iter()
        .copied()
        .filter(|element| !inputs.iter().any(|html| has_start_tag(html, element)))
        .collect();
    assert!(
        missing.is_empty(),
        "no fixture has these elements: {missing:?}"
    );
}
