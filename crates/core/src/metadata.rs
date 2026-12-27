//! What the page says about itself: title, description, language, canonical URL, Open Graph
//! and JSON-LD.
//!
//! Read from the whole document, hidden parts included, so both modes return the same metadata.

use std::collections::BTreeMap;

use serde::de::IgnoredAny;
use serde_json::Value;

use crate::detect::separates;
use crate::dom::{Dom, Element, NodeId, NodeKind};
use crate::result::Metadata;
use crate::urls::{Destination, Resolver};

/// The metadata, and how many JSON-LD blocks were not valid JSON.
pub(crate) struct Extracted {
    pub(crate) metadata: Metadata,
    /// The text of the first `<title>` element that has text.
    pub(crate) document_title: Option<String>,
    pub(crate) json_ld_invalid: u64,
}

/// The prefixes of the properties kept as Open Graph.
const OPEN_GRAPH_PREFIXES: [&str; 6] = ["og:", "article:", "book:", "profile:", "music:", "video:"];

/// Wrappers that pages put around JSON-LD: comments and CDATA sections.
const WRAPPER_STARTS: [&str; 4] = ["/*<![CDATA[*/", "//<![CDATA[", "<![CDATA[", "<!--"];
const WRAPPER_ENDS: [&str; 4] = ["/*]]>*/", "//]]>", "]]>", "-->"];

/// What the walk collects, before precedence is applied.
#[derive(Default)]
struct Found {
    title: Option<String>,
    description: Option<String>,
    twitter_title: Option<String>,
    twitter_description: Option<String>,
    content_language: Option<String>,
    canonical_url: Option<String>,
    heading: Option<String>,
    open_graph: BTreeMap<String, Vec<String>>,
    json_ld: Vec<String>,
    json_ld_invalid: u64,
}

/// Reads the metadata. `resolver` resolves against the document's base URL, `page` is the `url`
/// option.
pub(crate) fn extract(dom: &Dom, resolver: &Resolver, page: Option<&str>) -> Extracted {
    let mut found = Found::default();
    // The first `<h1>` with text, collected while the walk is inside it: `heading_end` is the
    // node after its subtree.
    let mut heading_end: Option<Option<NodeId>> = None;
    let mut heading_text = String::new();
    // Where the blocks open inside the heading end: a space goes there too.
    let mut block_ends: Vec<Option<NodeId>> = Vec::new();
    let mut next = Some(NodeId::DOCUMENT);
    while let Some(id) = next {
        let node = dom.node(id);
        match &node.kind {
            NodeKind::Text(text) if heading_end.is_some() => {
                heading_text.push_str(text);
            }
            // A line break or a block inside the heading separates its words, as the heading
            // itself shows them.
            NodeKind::Element(element)
                if heading_end.is_some() && element.html_name().is_some_and(separates) =>
            {
                heading_text.push(' ');
                block_ends.push(dom.next_in(NodeId::DOCUMENT, id, false));
            }
            NodeKind::Element(element) => match element.html_name().map(|name| &**name) {
                Some("title") if found.title.is_none() => {
                    found.title = non_empty(clean_text(&child_text(dom, id)));
                }
                Some("meta") => read_meta(element, &mut found),
                Some("link") if found.canonical_url.is_none() => {
                    found.canonical_url = canonical(element, resolver);
                }
                Some("script") if is_json_ld(element) => {
                    read_json_ld(&child_text(dom, id), &mut found);
                }
                Some("h1") if found.heading.is_none() && heading_end.is_none() => {
                    heading_end = Some(dom.next_in(NodeId::DOCUMENT, id, false));
                }
                _ => {}
            },
            _ => {}
        }
        // The text of scripts and styles, and the raw text of elements that never show it, is
        // not the page's; what the walk reads is in their start tags or read there.
        let descend = match &node.kind {
            NodeKind::Document => true,
            NodeKind::Element(element) => !holds_code_or_raw_text(element),
            _ => false,
        };
        next = dom.next_in(NodeId::DOCUMENT, id, descend);
        while block_ends.last() == Some(&next) {
            block_ends.pop();
            heading_text.push(' ');
        }
        if heading_end == Some(next) {
            heading_end = None;
            block_ends.clear();
            found.heading = non_empty(clean_text(&heading_text));
            heading_text.clear();
        }
    }
    let description = found
        .description
        .or_else(|| first_value(&found.open_graph, "og:description"))
        .or(found.twitter_description)
        .or_else(|| json_ld_description(&found.json_ld))
        .map(decode_leftover_references);
    let document_title = found.title.clone();
    let title = found
        .title
        .or_else(|| first_value(&found.open_graph, "og:title"))
        .or(found.twitter_title)
        .or(found.heading)
        .map(decode_leftover_references);
    Extracted {
        metadata: Metadata {
            title,
            description,
            language: language(dom).or(found.content_language),
            canonical_url: found.canonical_url,
            url: page.map(str::to_owned),
            open_graph: found.open_graph,
            json_ld: found.json_ld,
        },
        document_title,
        json_ld_invalid: found.json_ld_invalid,
    }
}

/// Whether the element's content is script or style source, in any namespace, or raw text that
/// is never shown (`<iframe>`, `<noembed>` and `<noframes>`): not text of the page.
fn holds_code_or_raw_text(element: &Element) -> bool {
    element.is_script_or_style()
        || element
            .html_name()
            .is_some_and(|name| matches!(&**name, "iframe" | "noembed" | "noframes"))
}

/// The text of `id`'s text children: the whole content of a `<title>` or `<script>`.
fn child_text(dom: &Dom, id: NodeId) -> String {
    let mut text = String::new();
    for child in dom.ids_of_children(id) {
        if let NodeKind::Text(part) = &dom.node(child).kind {
            text.push_str(part);
        }
    }
    text
}

/// One `<meta>`: a description, a Twitter card fallback, a content language or an Open Graph
/// property. `name` and `property` are matched ignoring ASCII case.
fn read_meta(element: &Element, found: &mut Found) {
    let Some(content) = element.attr("content") else {
        return;
    };
    let key = |attribute: &str| {
        element
            .attr(attribute)
            .map(|value| trim(value).to_ascii_lowercase())
    };
    let (name, property) = (key("name"), key("property"));
    if name.as_deref() == Some("description") && found.description.is_none() {
        found.description = non_empty(clean_text(content));
    }
    for key in [&property, &name].into_iter().flatten() {
        match key.as_str() {
            "twitter:title" if found.twitter_title.is_none() => {
                found.twitter_title = non_empty(clean_text(content));
            }
            "twitter:description" if found.twitter_description.is_none() => {
                found.twitter_description = non_empty(clean_text(content));
            }
            _ => {}
        }
    }
    // Some sites write Open Graph with `name=`; `property=` wins when both name a property.
    let open_graph = [property, name].into_iter().flatten().find(|key| {
        OPEN_GRAPH_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
    });
    if let Some(key) = open_graph {
        let value = trim(&without_controls(content)).to_owned();
        if !value.is_empty() {
            found.open_graph.entry(key).or_default().push(value);
        }
    }
    if found.content_language.is_none()
        && element
            .attr("http-equiv")
            .is_some_and(|value| trim(value).eq_ignore_ascii_case("content-language"))
    {
        found.content_language = non_empty(trim(&without_controls(content)).to_owned());
    }
}

/// The resolved `href` of a `<link rel="canonical">`.
fn canonical(element: &Element, resolver: &Resolver) -> Option<String> {
    let canonical = element.attr("rel").is_some_and(|rel| {
        rel.split_ascii_whitespace()
            .any(|token| token.eq_ignore_ascii_case("canonical"))
    });
    if !canonical {
        return None;
    }
    match resolver.source(element.attr("href")?) {
        Destination::Url(url) | Destination::Unresolved(url) => Some(url),
        Destination::Unsafe | Destination::Invalid => None,
    }
}

/// Whether a `<script>` holds JSON-LD: its type, ignoring ASCII case and parameters, is
/// `application/ld+json`.
fn is_json_ld(element: &Element) -> bool {
    element.attr("type").is_some_and(|kind| {
        let essence = kind.split(';').next().unwrap_or_default();
        trim(essence).eq_ignore_ascii_case("application/ld+json")
    })
}

/// Keeps a JSON-LD block as compact JSON, or counts it as invalid. A block that is not JSON is
/// tried again without one wrapping comment or CDATA section. An empty block is skipped.
fn read_json_ld(text: &str, found: &mut Found) {
    let text = trim(text);
    if text.is_empty() {
        return;
    }
    let json = Some(text)
        .filter(|text| is_json(text))
        .or_else(|| unwrap(text).filter(|text| is_json(text)))
        .and_then(compact);
    match json {
        Some(json) => found.json_ld.push(json),
        None => found.json_ld_invalid = found.json_ld_invalid.saturating_add(1),
    }
}

/// The deepest JSON nesting kept: far deeper than real pages nest (at most 11 measured). A
/// deeper block is counted as invalid, so the result stays JSON that every language package
/// can read.
const MAX_JSON_DEPTH: usize = 64;

fn is_json(text: &str) -> bool {
    serde_json::from_str::<IgnoredAny>(text).is_ok()
}

/// `text` without one wrapper start, one wrapper end, or both.
fn unwrap(text: &str) -> Option<&str> {
    let start = WRAPPER_STARTS
        .iter()
        .find_map(|start| text.strip_prefix(start));
    let rest = start.unwrap_or(text);
    let end = WRAPPER_ENDS.iter().find_map(|end| rest.strip_suffix(end));
    if start.is_none() && end.is_none() {
        return None;
    }
    Some(trim(end.unwrap_or(rest)))
}

/// Valid JSON without the whitespace between tokens, its strings written as JavaScript's
/// `JSON.stringify` writes them (so every language gives the same bytes), or `None` when it
/// nests deeper than [`MAX_JSON_DEPTH`]. Keys keep their order and numbers their spelling,
/// which re-serializing would not promise.
fn compact(json: &str) -> Option<String> {
    let mut out = String::with_capacity(json.len());
    let (mut in_string, mut depth) = (false, 0usize);
    let mut chars = json.chars();
    while let Some(ch) = chars.next() {
        if in_string {
            match ch {
                '\\' => unescape(&mut chars, &mut out),
                '"' => {
                    in_string = false;
                    out.push(ch);
                }
                _ => out.push(ch),
            }
        } else if !matches!(ch, ' ' | '\t' | '\n' | '\r') {
            match ch {
                '"' => in_string = true,
                '[' | '{' => depth += 1,
                ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            if depth > MAX_JSON_DEPTH {
                return None;
            }
            out.push(ch);
        }
    }
    Some(out)
}

/// Writes the escape after a backslash in its shortest form: the character itself, unless it
/// is a quote, a backslash or a control character. A lone surrogate, which is no character,
/// becomes U+FFFD, as it does in a character reference, so every JSON reader takes the block.
/// The JSON is valid, so the escape is.
fn unescape(chars: &mut std::str::Chars<'_>, out: &mut String) {
    let unit = |chars: &mut std::str::Chars<'_>| {
        let hex: String = chars.by_ref().take(4).collect();
        u32::from_str_radix(&hex, 16).ok()
    };
    let ch = match chars.next() {
        Some('u') => {
            let Some(first) = unit(chars) else {
                return;
            };
            let code = if (0xD800..0xDC00).contains(&first) {
                // A high surrogate: the next escape may be its low half.
                let mut ahead = chars.clone();
                match (ahead.next(), ahead.next(), unit(&mut ahead)) {
                    (Some('\\'), Some('u'), Some(second)) if (0xDC00..0xE000).contains(&second) => {
                        *chars = ahead;
                        0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                    }
                    _ => first,
                }
            } else {
                first
            };
            char::from_u32(code).unwrap_or('\u{fffd}')
        }
        Some('b') => '\u{8}',
        Some('f') => '\u{c}',
        Some('n') => '\n',
        Some('r') => '\r',
        Some('t') => '\t',
        Some(other) => other,
        None => return,
    };
    match ch {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{8}' => out.push_str("\\b"),
        '\u{c}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        ch if u32::from(ch) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(ch))),
        ch => out.push(ch),
    }
}

/// The `description` of the first JSON-LD object that has a string one: a block's top-level
/// object, the objects of a top-level list, or those of an `@graph`.
fn json_ld_description(blocks: &[String]) -> Option<String> {
    fn of(value: &Value) -> Option<String> {
        let object = value.as_object()?;
        if let Some(Value::String(description)) = object.get("description")
            && let Some(description) = non_empty(clean_text(description))
        {
            return Some(description);
        }
        object.get("@graph")?.as_array()?.iter().find_map(|item| {
            let description = item.as_object()?.get("description")?.as_str()?;
            non_empty(clean_text(description))
        })
    }
    blocks.iter().find_map(|block| {
        let value: Value = serde_json::from_str(block).ok()?;
        match &value {
            Value::Array(items) => items.iter().find_map(of),
            _ => of(&value),
        }
    })
}

/// How many times references are decoded again: a value encoded three times needs two.
const REFERENCE_LEVELS: usize = 3;
/// How many bytes after a `&` are searched for the closing `;`: more than the longest entity
/// name (31 bytes) and its `;`.
const REFERENCE_BYTES: usize = 34;

/// `text` with the character references a site that encodes its title or description twice
/// leaves in it (`&amp;`, `&quot;`, `&#39;`) decoded, up to [`REFERENCE_LEVELS`] times, and
/// then cleaned as every value is. Only whole references ending in `;` count: `AT&T` and
/// `&amp` stay as they are. Text without one is returned unchanged.
fn decode_leftover_references(text: String) -> String {
    let mut decoded = None;
    for _ in 0..REFERENCE_LEVELS {
        match decode_references(decoded.as_deref().unwrap_or(&text)) {
            Some(again) => decoded = Some(again),
            None => break,
        }
    }
    match decoded.map(|decoded| clean_text(&decoded)) {
        Some(cleaned) if !cleaned.is_empty() => cleaned,
        _ => text,
    }
}

/// Each form `text` takes as [`decode_leftover_references`] decodes it, level by level: for a
/// secret that must be found again in a title or description.
#[cfg(feature = "fetch")]
pub(crate) fn decoded_forms(text: &str) -> Vec<String> {
    let mut forms = Vec::new();
    let mut at = text.to_owned();
    for _ in 0..REFERENCE_LEVELS {
        let Some(decoded) = decode_references(&at) else {
            break;
        };
        forms.push(clean_text(&decoded));
        forms.push(decoded.clone());
        at = decoded;
    }
    forms.retain(|form| !form.is_empty());
    forms
}

/// `text` with its character references decoded once, or `None` when it has none.
fn decode_references(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut copied = 0;
    let mut changed = false;
    for (start, _) in text.match_indices('&') {
        if start < copied {
            continue;
        }
        let rest = text.get(start + 1..).unwrap_or_default();
        let bytes = rest.as_bytes();
        let Some(end) = bytes
            .iter()
            .take(REFERENCE_BYTES)
            .position(|&b| b == b';' || b == b'&')
            .filter(|&end| bytes.get(end) == Some(&b';'))
        else {
            continue;
        };
        let Some(decoded) = reference(rest.get(..=end).unwrap_or_default()) else {
            continue;
        };
        out.push_str(text.get(copied..start).unwrap_or_default());
        out.push_str(&decoded);
        copied = start + 1 + end + 1;
        changed = true;
    }
    changed.then(|| {
        out.push_str(text.get(copied..).unwrap_or_default());
        out
    })
}

/// The text of one reference, given without its `&` and with its `;`: `amp;`, `#39;`, `#x2705;`.
fn reference(name: &str) -> Option<String> {
    let body = name.strip_suffix(';')?;
    if let Some(number) = body.strip_prefix('#') {
        let (digits, radix) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (number, 10),
        };
        if digits.is_empty() || digits.len() > 7 || !digits.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        let code = u32::from_str_radix(digits, radix).ok()?;
        let ch = match code {
            0x80..=0x9f => html5ever::data::C1_REPLACEMENTS
                .get((code - 0x80) as usize)
                .copied()
                .flatten()
                .or_else(|| char::from_u32(code)),
            0 => None,
            _ => char::from_u32(code),
        };
        return Some(ch.unwrap_or('\u{fffd}').to_string());
    }
    let &(first, second) = html5ever::data::NAMED_ENTITIES.get(name)?;
    let mut out: String = char::from_u32(first).into_iter().collect();
    out.extend(char::from_u32(second).filter(|_| second != 0));
    Some(out)
}

/// The `lang` of the root `<html>` element.
fn language(dom: &Dom) -> Option<String> {
    let root = dom
        .ids_of_children(NodeId::DOCUMENT)
        .find_map(|id| dom.element(id))?;
    let lang = root.attr("lang")?;
    non_empty(trim(&without_controls(lang)).to_owned())
}

fn first_value(open_graph: &BTreeMap<String, Vec<String>>, key: &str) -> Option<String> {
    open_graph
        .get(key)?
        .iter()
        .find_map(|value| non_empty(clean_text(value)))
}

/// Text with ASCII whitespace collapsed to single spaces and trimmed, and no other control
/// characters.
fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_ascii_whitespace() {
            space = !out.is_empty();
        } else if !ch.is_ascii_control() {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(ch);
        }
    }
    out
}

fn without_controls(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_ascii_control() || ch.is_ascii_whitespace())
        .collect()
}

fn trim(text: &str) -> &str {
    text.trim_matches(|ch: char| ch.is_ascii_whitespace())
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mode, Options, convert};

    #[test]
    fn a_title_from_the_heading_keeps_the_spaces_its_breaks_and_blocks_make() {
        let title = |html: &str| {
            convert(html, &Options::new().with_mode(Mode::Full))
                .ok()
                .and_then(|result| result.metadata().title().map(str::to_owned))
        };
        assert_eq!(
            title("<h1>Annual report<br>2026</h1>").as_deref(),
            Some("Annual report 2026")
        );
        assert_eq!(title("<h1>a<div>b</div>c</h1>").as_deref(), Some("a b c"));
        assert_eq!(title("<h1>a<b>b</b>c</h1>").as_deref(), Some("abc"));
    }

    #[test]
    fn compact_keeps_strings_and_escapes() {
        assert_eq!(
            compact("{ \"a b\" : [ 1 ,\n 2.50 ], \"q\": \"say \\\"hi  there\\\" \\\\\" }")
                .as_deref(),
            Some("{\"a b\":[1,2.50],\"q\":\"say \\\"hi  there\\\" \\\\\"}")
        );
        let nested = |depth| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(compact(&nested(MAX_JSON_DEPTH)).is_some());
        assert!(compact(&nested(MAX_JSON_DEPTH + 1)).is_none());
    }

    #[test]
    fn a_lone_surrogate_in_json_ld_does_not_lose_its_description() {
        let html = r#"<script type=application/ld+json>{"name": "A \ud800 B", "description": "Kept."}</script><p>x</p>"#;
        let conversion = convert(html, &Options::new()).unwrap();
        assert_eq!(conversion.metadata().description(), Some("Kept."));
        let block = conversion.metadata().json_ld().first().unwrap();
        assert!(serde_json::from_str::<Value>(block).is_ok(), "{block}");
    }

    #[test]
    fn json_ld_strings_are_written_as_javascript_writes_them() {
        let raw = r#"{ "a": "x\/y \u0026 \u00e9 \ud83d\ude00 \u0001 \n \u0022 \\ \ud800 \udc00x", "n": 1.50 }"#;
        assert_eq!(
            compact(raw).as_deref(),
            Some(
                "{\"a\":\"x/y & \u{e9} \u{1f600} \\u0001 \\n \\\" \\\\ \u{fffd} \u{fffd}x\",\"n\":1.50}"
            )
        );
    }

    /// A site that encodes its title or description twice leaves character references in the
    /// value; they are decoded once more. Text that only looks like one stays as it is.
    #[test]
    fn character_references_left_by_double_encoding_are_decoded() {
        let metadata = |html: &str| {
            convert(html, &Options::new())
                .map(|conversion| conversion.metadata().clone())
                .ok()
        };
        let page = "<title>News &amp;amp; Video</title><meta name=description content=\"Fish &amp;amp; chips &amp;quot;fresh&amp;quot; &amp;#39;daily&amp;#039; &amp;#x2705; &amp;amp;amp;\"><p>x</p>";
        let found = metadata(page);
        assert_eq!(
            found.as_ref().and_then(Metadata::title),
            Some("News & Video")
        );
        assert_eq!(
            found.as_ref().and_then(Metadata::description),
            Some("Fish & chips \"fresh\" 'daily' \u{2705} &")
        );
        let json_ld = "<script type=application/ld+json>{\"description\": \"Un &quot;icona&quot; &apos;vera&apos;\"}</script><p>x</p>";
        assert_eq!(
            metadata(json_ld).as_ref().and_then(Metadata::description),
            Some("Un \"icona\" 'vera'")
        );
        // No semicolon, an unknown name, a bare ampersand, a NUL and a surrogate.
        let plain = "<meta name=description content=\"AT&amp;T &amp;unknown; &amp;amp &amp; R&amp;D &amp;#0; &amp;#xD800; &amp;#99999999;\"><p>x</p>";
        assert_eq!(
            metadata(plain).as_ref().and_then(Metadata::description),
            Some("AT&T &unknown; &amp & R&D \u{fffd} \u{fffd} &#99999999;")
        );
        // A decoded line break or control character is cleaned like any other.
        let breaks = "<title>One&amp;#10;two &amp;#1;three</title><p>x</p>";
        assert_eq!(
            metadata(breaks).as_ref().and_then(Metadata::title),
            Some("One two three")
        );
    }

    #[test]
    fn unwrap_strips_one_wrapper() {
        assert_eq!(unwrap("<!-- {} -->"), Some("{}"));
        assert_eq!(unwrap("/*<![CDATA[*/{}/*]]>*/"), Some("{}"));
        assert_eq!(unwrap("<![CDATA[{}"), Some("{}"));
        assert_eq!(unwrap("{}"), None);
    }

    #[test]
    fn both_modes_return_the_same_metadata() {
        let html = "<title>T</title><nav><h1>Menu</h1></nav><dialog><meta name=description \
                    content=D></dialog><script type=application/ld+json>{\"a\":1}</script><p>x";
        let llm = convert(html, &Options::new().with_mode(Mode::Llm));
        let full = convert(html, &Options::new().with_mode(Mode::Full));
        let (Ok(llm), Ok(full)) = (llm, full) else {
            panic!("conversion failed");
        };
        assert_eq!(llm.metadata(), full.metadata());
        assert_eq!(full.metadata().description(), Some("D"));
    }

    #[test]
    fn json_ld_nested_deeper_than_64_levels_is_invalid() {
        let block = |depth: usize| {
            format!(
                "<script type=application/ld+json>{}{}</script>",
                "[".repeat(depth),
                "]".repeat(depth)
            )
        };
        let Ok(kept) = convert(&block(64), &Options::new().with_mode(Mode::Full)) else {
            panic!("conversion failed");
        };
        assert_eq!(kept.metadata().json_ld().len(), 1);
        let Ok(deep) = convert(&block(65), &Options::new().with_mode(Mode::Full)) else {
            panic!("conversion failed");
        };
        assert!(deep.metadata().json_ld().is_empty());
        assert_eq!(
            deep.warnings().first().map(|w| w.code()),
            Some(crate::WarningCode::JsonLdInvalid)
        );
    }

    #[test]
    fn deeply_nested_json_ld_is_invalid_not_a_crash() {
        let html = format!(
            "<script type=application/ld+json>{}{}</script>",
            "[".repeat(100_000),
            "]".repeat(100_000)
        );
        let Ok(conversion) = convert(&html, &Options::new().with_mode(Mode::Full)) else {
            panic!("conversion failed");
        };
        assert!(conversion.metadata().json_ld().is_empty());
        assert_eq!(
            conversion.warnings().first().map(|w| w.code()),
            Some(crate::WarningCode::JsonLdInvalid)
        );
    }
}
