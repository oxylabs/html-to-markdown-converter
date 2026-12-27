//! Code blocks: the language of their info string, line-number gutters, and the buttons that
//! code viewers put next to code.

use crate::dom::{Dom, Element, NodeId};

/// Class tokens of line-number gutters.
const GUTTERS: [&str; 7] = [
    "lineno",
    "linenos",
    "line-number",
    "line-numbers",
    "gutter",
    "hljs-ln-numbers",
    "react-syntax-highlighter-line-number",
];

/// Class tokens that name a highlighter, not a language.
const GENERIC: [&str; 5] = ["highlight", "hljs", "chroma", "notranslate", "sourceCode"];

/// Values that name no language.
const NO_LANGUAGE: [&str; 4] = ["none", "text", "plaintext", "nohighlight"];

/// Prefixes of class tokens that name the language, in the order they are tried.
const PREFIXES: [&str; 4] = ["language-", "lang-", "highlight-source-", "highlight-"];

fn class_tokens(element: &Element) -> impl Iterator<Item = &str> {
    element
        .attr("class")
        .unwrap_or_default()
        .split_ascii_whitespace()
}

fn is_html(dom: &Dom, id: NodeId, name: &str) -> bool {
    dom.element(id)
        .and_then(Element::html_name)
        .is_some_and(|local| &**local == name)
}

/// Whether an element is a line-number gutter.
pub(super) fn is_gutter(element: &Element) -> bool {
    class_tokens(element).any(|token| GUTTERS.contains(&token))
}

/// Whether the element `id` (a button) is inside a code block, or next to one: its parent or
/// grandparent is a `<pre>` or has one as a child, as in code viewers with a "Copy" button.
pub(super) fn is_by_code(dom: &Dom, id: NodeId) -> bool {
    let mut ancestor = dom.node(id).parent;
    for _ in 0..2 {
        let Some(node) = ancestor else {
            return false;
        };
        if is_html(dom, node, "pre") || dom.has_pre_child(node) {
            return true;
        }
        ancestor = dom.node(node).parent;
    }
    false
}

/// The info string of the code block `pre`: the language named on its `<code>` child, on
/// itself, or on its parent and grandparent `<div>`s or `<code>`s (a code element around a code
/// block, as some sites build them), the first found in that order.
pub(super) fn info_string(dom: &Dom, pre: NodeId) -> Option<String> {
    let mut child = dom.node(pre).first_child;
    while let Some(c) = child {
        if is_html(dom, c, "code") {
            if let Some(language) = dom.element(c).and_then(|code| language(code, false)) {
                return Some(language);
            }
            break;
        }
        child = dom.node(c).next_sibling;
    }
    if let Some(language) = dom.element(pre).and_then(|element| language(element, true)) {
        return Some(language);
    }
    let mut ancestor = dom.node(pre).parent;
    for _ in 0..2 {
        let node =
            ancestor.filter(|&node| is_html(dom, node, "div") || is_html(dom, node, "code"))?;
        if let Some(language) = dom.element(node).and_then(|div| language(div, false)) {
            return Some(language);
        }
        ancestor = dom.node(node).parent;
    }
    None
}

/// The language an element names: a class token `language-X`, `lang-X`, `highlight-source-X`
/// beside `highlight`, or `highlight-X` beside `notranslate` (the highlighters' own pairs, so
/// classes such as `highlight-box` on other elements name nothing), `brush: X` in the class,
/// `data-lang` or `data-language`, or on a `<pre>` the bare token `rust` that rustdoc writes.
fn language(element: &Element, is_pre: bool) -> Option<String> {
    let has = |name: &str| class_tokens(element).any(|token| token == name);
    let from_tokens = class_tokens(element)
        .filter(|token| !GENERIC.contains(token))
        .find_map(|token| {
            // The first prefix that matches decides, so `highlight-source-X` without its pair is
            // not read again as `highlight-` with the value `source-X`.
            let prefix = PREFIXES.iter().find(|&&prefix| token.starts_with(prefix))?;
            let paired = match *prefix {
                "highlight-source-" => has("highlight"),
                "highlight-" => has("notranslate"),
                _ => true,
            };
            token
                .strip_prefix(prefix)
                .filter(|value| paired && usable(value))
        });
    let from_brush = || {
        let class = element.attr("class")?;
        let (_, after) = class.split_once("brush:")?;
        let value = after.trim_start().split([';', ' ', '\t', '\n']).next()?;
        usable(value).then_some(value)
    };
    let rustdoc =
        || (is_pre && class_tokens(element).any(|token| token == "rust")).then_some("rust");
    let from_data = || {
        ["data-lang", "data-language"]
            .iter()
            .filter_map(|name| element.attr(name))
            .find(|value| usable(value))
    };
    from_tokens
        .or_else(from_brush)
        .or_else(rustdoc)
        .or_else(from_data)
        .map(str::to_owned)
}

/// Whether a value can be an info string: letters, digits and `_+#.-`, starting with a letter or
/// a digit, and not one that names no language.
fn usable(value: &str) -> bool {
    value
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+#.-".contains(&b))
        && !NO_LANGUAGE
            .iter()
            .any(|none| value.eq_ignore_ascii_case(none))
}
