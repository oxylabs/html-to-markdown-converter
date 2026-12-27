//! Images and media: where an image's source comes from, tracking pixels, the source of video,
//! audio and embedded content, and the accessible name of SVG graphics.

use crate::dom::{Dom, Element, NodeId, NodeKind};
use crate::urls::{Destination, Resolver};

/// The lazy-loading attributes that hold an image's source, in the order they are tried.
const LAZY_SOURCES: [&str; 4] = ["data-src", "data-lazy-src", "data-original", "data-url"];

/// File names of images that only stand in until the real one loads.
const PLACEHOLDERS: [&str; 5] = [
    "blank.gif",
    "spacer.gif",
    "pixel.gif",
    "grey.gif",
    "trans_1x1.gif",
];

/// The source chosen for an image, and what was passed over.
#[derive(Debug, Default)]
pub(super) struct Source {
    /// The URL, and whether it is relative and unresolved.
    pub(super) url: Option<(String, bool)>,
    /// A `data:` URL was passed over.
    pub(super) data_uri: bool,
    /// A URL with a scheme images may not have was passed over.
    pub(super) unsafe_url: bool,
}

impl Source {
    /// Takes `value` as the source if it is a usable URL and not a placeholder.
    fn try_value(&mut self, resolver: &Resolver, value: &str) -> bool {
        if self.url.is_some() {
            return true;
        }
        self.url = self.usable(resolver, value);
        self.url.is_some()
    }

    fn usable(&mut self, resolver: &Resolver, value: &str) -> Option<(String, bool)> {
        if is_data_url(value) {
            self.data_uri = true;
            return None;
        }
        if is_placeholder(value) {
            return None;
        }
        match resolver.source(value) {
            Destination::Url(url) => Some((url, false)),
            Destination::Unresolved(url) => Some((url, true)),
            Destination::Unsafe => {
                self.unsafe_url = true;
                None
            }
            Destination::Invalid => None,
        }
    }

    /// Takes the best usable candidate of a `srcset`: the widest, or with no widths the
    /// densest; the first of equals.
    fn try_srcset(&mut self, resolver: &Resolver, srcset: &str) -> bool {
        if self.url.is_some() {
            return true;
        }
        let mut best: Option<((String, bool), Descriptor)> = None;
        for (value, descriptor) in candidates(srcset) {
            let better = best
                .as_ref()
                .is_none_or(|(_, best)| descriptor.better_than(best));
            if better && let Some(url) = self.usable(resolver, value) {
                best = Some((url, descriptor));
            }
        }
        self.url = best.map(|(url, _)| url);
        self.url.is_some()
    }
}

/// The source of the `<img>` element `id`: its `src`, its lazy-loading attributes, its
/// `srcset` and `data-srcset`, the first `<source>` of a `<picture>` around it, and the `src`
/// of an `<img>` in a `<noscript>` next to it, in that order.
pub(super) fn image_source(
    dom: &Dom,
    id: NodeId,
    element: &Element,
    resolver: &Resolver,
) -> Source {
    let mut source = Source::default();
    let found = element
        .attr("src")
        .is_some_and(|src| source.try_value(resolver, src))
        || LAZY_SOURCES.iter().any(|name| {
            element
                .attr(name)
                .is_some_and(|value| source.try_value(resolver, value))
        })
        || ["srcset", "data-srcset"].iter().any(|name| {
            element
                .attr(name)
                .is_some_and(|srcset| source.try_srcset(resolver, srcset))
        })
        || picture_source(dom, id).is_some_and(|srcset| source.try_srcset(resolver, srcset))
        || noscript_sources(dom, id).any(|src| source.try_value(resolver, src));
    if found {
        // What was passed over on the way does not matter once a source is found.
        source.data_uri = false;
        source.unsafe_url = false;
    }
    source
}

/// The `srcset` (or `data-srcset`) of the first `<source>` in the `<picture>` around `id`.
fn picture_source(dom: &Dom, id: NodeId) -> Option<&str> {
    let parent = dom.node(id).parent?;
    if !is_html(dom, parent, "picture") {
        return None;
    }
    let mut child = dom.node(parent).first_child;
    while let Some(c) = child {
        if is_html(dom, c, "source") {
            let source = dom.element(c)?;
            return source.attr("srcset").or_else(|| source.attr("data-srcset"));
        }
        child = dom.node(c).next_sibling;
    }
    None
}

/// The `src` of each `<img>` in the `<noscript>` elements just before and just after `id`,
/// with only whitespace and comments between.
fn noscript_sources(dom: &Dom, id: NodeId) -> impl Iterator<Item = &str> {
    let neighbor = |step: fn(&Dom, NodeId) -> Option<NodeId>| {
        let mut at = step(dom, id);
        while let Some(node) = at {
            match &dom.node(node).kind {
                NodeKind::Text(text) if text.chars().all(char::is_whitespace) => {}
                NodeKind::Comment(_) => {}
                _ => break,
            }
            at = step(dom, node);
        }
        at.filter(|&node| is_html(dom, node, "noscript"))
    };
    let before = neighbor(|dom, node| dom.node(node).prev_sibling);
    let after = neighbor(|dom, node| dom.node(node).next_sibling);
    before.into_iter().chain(after).flat_map(move |noscript| {
        let mut next = dom.next_in(noscript, noscript, true);
        std::iter::from_fn(move || {
            while let Some(node) = next {
                next = dom.next_in(noscript, node, true);
                if is_html(dom, node, "img")
                    && let Some(src) = dom.element(node).and_then(|img| img.attr("src"))
                {
                    return Some(src);
                }
            }
            None
        })
    })
}

fn is_html(dom: &Dom, id: NodeId, name: &str) -> bool {
    dom.element(id)
        .and_then(Element::html_name)
        .is_some_and(|local| &**local == name)
}

fn is_data_url(value: &str) -> bool {
    let value = value.trim_start_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    value
        .get(..5)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"))
}

/// Whether the file a URL names is a known placeholder image.
fn is_placeholder(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or_default();
    let name = path.trim_end().rsplit('/').next().unwrap_or_default();
    let name = name.to_ascii_lowercase();
    let stem = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(stem, _)| stem);
    PLACEHOLDERS.contains(&name.as_str()) || stem.ends_with("placeholder")
}

/// The descriptor of a `srcset` candidate.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Descriptor {
    width: Option<u64>,
    density: f64,
}

impl Descriptor {
    /// A candidate with a width beats one without; widths compare, then densities.
    fn better_than(&self, other: &Descriptor) -> bool {
        match (self.width, other.width) {
            (Some(width), Some(other)) => width > other,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => self.density > other.density,
        }
    }
}

/// The candidates of a `srcset`, as the HTML Standard splits them: a URL is a run of
/// characters other than whitespace (so it may hold commas), and its descriptors run to the
/// next comma outside parentheses. A candidate with descriptors that do not parse is skipped.
fn candidates(srcset: &str) -> impl Iterator<Item = (&str, Descriptor)> {
    let is_space = |ch: char| matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ');
    let mut rest = srcset;
    std::iter::from_fn(move || {
        loop {
            rest = rest.trim_start_matches(|ch: char| is_space(ch) || ch == ',');
            if rest.is_empty() {
                return None;
            }
            let end = rest.find(is_space).unwrap_or(rest.len());
            let (url, after) = rest.split_at_checked(end).unwrap_or((rest, ""));
            let descriptors;
            if url.ends_with(',') {
                descriptors = "";
                rest = after;
            } else {
                let mut depth = 0usize;
                let stop = after
                    .char_indices()
                    .find(|&(_, ch)| {
                        match ch {
                            '(' => depth += 1,
                            ')' => depth = depth.saturating_sub(1),
                            ',' if depth == 0 => return true,
                            _ => {}
                        }
                        false
                    })
                    .map_or(after.len(), |(at, _)| at);
                let (found, remaining) = after.split_at_checked(stop).unwrap_or((after, ""));
                descriptors = found;
                rest = remaining;
            }
            let url = url.trim_end_matches(',');
            if let Some(descriptor) = parse_descriptors(descriptors) {
                return Some((url, descriptor));
            }
        }
    })
}

/// A width (`640w`) or a density (`2x`, `1.5x`); none is a density of 1. `h` descriptors are
/// ignored. `None` when they do not parse, there are two of a kind, or there is both a width
/// and a density.
fn parse_descriptors(text: &str) -> Option<Descriptor> {
    let (mut width, mut density) = (None, None);
    for token in text.split_ascii_whitespace() {
        if let Some(number) = token.strip_suffix('w') {
            let parsed = number
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| number.parse::<u64>().ok())
                .flatten()?;
            if width.replace(parsed).is_some() {
                return None;
            }
        } else if let Some(number) = token.strip_suffix('x') {
            let parsed = number
                .parse::<f64>()
                .ok()
                .filter(|d| d.is_finite() && *d >= 0.0)?;
            if density.replace(parsed).is_some() {
                return None;
            }
        } else if !token.ends_with('h') {
            return None;
        }
    }
    if width.is_some() && density.is_some() {
        return None;
    }
    Some(Descriptor {
        width,
        density: density.unwrap_or(1.0),
    })
}

/// Whether an element's `width` and `height` attributes are both at most 1: a tracking pixel,
/// or a frame that shows nothing.
pub(super) fn is_tracking_pixel(element: &Element) -> bool {
    let at_most_one = |name: &str| {
        element.attr(name).is_some_and(|value| {
            let digits: String = value
                .trim_start_matches(['\t', '\n', '\u{c}', '\r', ' '])
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let significant = digits.trim_start_matches('0');
            !digits.is_empty() && (significant.is_empty() || significant == "1")
        })
    };
    at_most_one("width") && at_most_one("height")
}

/// The source of `<video>`, `<audio>`, `<iframe>`, `<embed>` or `<object>`: `data` for an
/// object, else `src`, else for video and audio the `src` of their first `<source>`.
pub(super) fn media_source<'a>(dom: &'a Dom, id: NodeId, element: &'a Element) -> Option<&'a str> {
    let name = element.html_name()?;
    if &**name == "object" {
        return element.attr("data");
    }
    if let Some(src) = element.attr("src") {
        return Some(src);
    }
    if !matches!(&**name, "video" | "audio") {
        return None;
    }
    let mut child = dom.node(id).first_child;
    while let Some(c) = child {
        if is_html(dom, c, "source") {
            return dom.element(c).and_then(|source| source.attr("src"));
        }
        child = dom.node(c).next_sibling;
    }
    None
}

/// The accessible name of an `<svg>`: its `aria-label`, or the text of its `<title>` child;
/// none when it is `aria-hidden="true"`.
pub(super) fn svg_name(dom: &Dom, id: NodeId, element: &Element) -> Option<String> {
    if element
        .attr("aria-hidden")
        .is_some_and(|hidden| hidden.trim().eq_ignore_ascii_case("true"))
    {
        return None;
    }
    if let Some(label) = element
        .attr("aria-label")
        .filter(|label| !label.trim().is_empty())
    {
        return Some(label.to_owned());
    }
    let mut child = dom.node(id).first_child;
    while let Some(c) = child {
        if dom
            .element(c)
            .is_some_and(|title| title.html_name().is_none() && &*title.local == "title")
        {
            return Some(dom.text_without_code(c));
        }
        child = dom.node(c).next_sibling;
    }
    None
}

/// An attribute's text on one line, as alt text is shown: runs of whitespace become one space,
/// the ends are trimmed, and control characters are dropped.
pub(super) fn one_line(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut space = false;
    for ch in value.chars() {
        if matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ') {
            space = !text.is_empty();
        } else if !ch.is_ascii_control() {
            if space {
                text.push(' ');
                space = false;
            }
            text.push(ch);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(srcset: &str) -> Vec<(&str, Option<u64>, f64)> {
        candidates(srcset)
            .map(|(url, d)| (url, d.width, d.density))
            .collect()
    }

    #[test]
    fn srcset_candidates_split_as_the_html_standard_says() {
        assert_eq!(
            urls("a.jpg 1x, b.jpg 2x"),
            [("a.jpg", None, 1.0), ("b.jpg", None, 2.0)]
        );
        assert_eq!(
            urls("https://c/w_1,h_2/p.jpg 100w,q.jpg 200w"),
            [
                ("https://c/w_1,h_2/p.jpg", Some(100), 1.0),
                ("q.jpg", Some(200), 1.0)
            ]
        );
        assert_eq!(urls("a.jpg,b.jpg"), [("a.jpg,b.jpg", None, 1.0)]);
        assert_eq!(
            urls("a.jpg, b.jpg"),
            [("a.jpg", None, 1.0), ("b.jpg", None, 1.0)]
        );
        assert_eq!(
            urls("a.jpg 2q, b.jpg 1w 2x, c.jpg 3w"),
            [("c.jpg", Some(3), 1.0)]
        );
        assert_eq!(urls(" , ,"), []);
        assert_eq!(urls("a.jpg 100w 50h"), [("a.jpg", Some(100), 1.0)]);
    }

    #[test]
    fn placeholders_are_known_file_names() {
        for placeholder in [
            "/img/blank.gif",
            "SPACER.GIF?x=1",
            "https://s/grey-placeholder.png",
        ] {
            assert!(is_placeholder(placeholder), "{placeholder}");
        }
        for image in ["/photo.jpg", "/placeholders/real.jpg", "blank.gif.jpg"] {
            assert!(!is_placeholder(image), "{image}");
        }
    }

    #[test]
    fn alt_text_is_one_line() {
        assert_eq!(one_line("  a\n\tb  c \u{1}d \u{1} e "), "a b c d e");
    }
}
