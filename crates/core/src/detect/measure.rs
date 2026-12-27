//! What the page shows: its visible text, measured in one walk, and its `<noscript>` text.

use html5ever::{LocalName, local_name};

use crate::dom::{Dom, Element, NodeId, NodeKind};

use super::patterns::{Kind, PATTERNS};
use super::{EMPTY_CHARS, SHORT_CHARS};

/// How many bytes of `<noscript>` text are kept for the patterns.
const NOSCRIPT_CHARS: usize = 2_000;

/// The most bytes of kept text: the text of a short page, at up to four bytes a character.
const SHORT_TEXT_BYTES: usize = 8_000;

/// Elements whose content is never visible text.
pub(crate) fn is_raw(name: &LocalName) -> bool {
    matches!(
        *name,
        local_name!("script")
            | local_name!("style")
            | local_name!("noscript")
            | local_name!("noembed")
            | local_name!("noframes")
            | local_name!("iframe")
            | local_name!("template")
            | local_name!("head")
            | local_name!("title")
    )
}

/// Elements that separate words: blocks, cells, line breaks.
pub(crate) fn separates(name: &LocalName) -> bool {
    matches!(
        *name,
        local_name!("address")
            | local_name!("article")
            | local_name!("aside")
            | local_name!("blockquote")
            | local_name!("body")
            | local_name!("br")
            | local_name!("button")
            | local_name!("center")
            | local_name!("dd")
            | local_name!("div")
            | local_name!("dl")
            | local_name!("dt")
            | local_name!("figcaption")
            | local_name!("figure")
            | local_name!("footer")
            | local_name!("form")
            | local_name!("h1")
            | local_name!("h2")
            | local_name!("h3")
            | local_name!("h4")
            | local_name!("h5")
            | local_name!("h6")
            | local_name!("header")
            | local_name!("hr")
            | local_name!("li")
            | local_name!("main")
            | local_name!("nav")
            | local_name!("ol")
            | local_name!("p")
            | local_name!("pre")
            | local_name!("section")
            | local_name!("table")
            | local_name!("td")
            | local_name!("th")
            | local_name!("tr")
            | local_name!("ul")
    )
}

/// What the page shows, measured in one walk of the tree.
#[derive(Default)]
pub(super) struct Measure {
    /// Unicode scalar values of the visible text, whitespace collapsed.
    pub(super) chars: u64,
    /// The visible text in ASCII lower case, whitespace collapsed, kept while the page is
    /// short.
    pub(super) text: String,
    /// The `<noscript>` text in ASCII lower case, up to [`NOSCRIPT_CHARS`] bytes.
    pub(super) noscript: String,
    /// Whether whitespace is pending between visible words.
    space: bool,
    /// The shell patterns whose element has almost no visible text inside.
    pub(super) shells: Vec<usize>,
    /// Each `<noscript>` and the characters of its text.
    pub(super) noscripts: Vec<(NodeId, u64)>,
    /// The visible links (`<a href>`).
    pub(super) links: u64,
}

impl Measure {
    /// Adds a text node. While the page is still short, character by character, keeping the
    /// text; after that only counting, in passes the compiler can vectorize.
    fn push_text(&mut self, text: &str) {
        let mut rest = text;
        while self.chars <= SHORT_CHARS {
            let mut chars = rest.chars();
            let Some(ch) = chars.next() else {
                return;
            };
            rest = chars.as_str();
            if is_space(ch) {
                self.space = self.chars > 0;
                continue;
            }
            if self.space {
                self.space = false;
                self.chars += 1;
                self.keep(' ');
            }
            self.chars += 1;
            // Pages write the apostrophe of the phrases as a typographic one too.
            self.keep(if ch == '\u{2019}' {
                '\''
            } else {
                ch.to_ascii_lowercase()
            });
        }
        self.count(rest);
    }

    /// Counts text as [`push_text`](Measure::push_text) does, without keeping it.
    fn count(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let Some(first) = bytes.iter().position(|&b| !is_space_byte(b)) else {
            self.space |= !bytes.is_empty() && self.chars > 0;
            return;
        };
        let content = bytes.get(first..).unwrap_or_default();
        // One space for whitespace before the content, if anything came before it.
        let leading = u64::from((self.space || first > 0) && self.chars > 0);
        self.chars += leading + collapsed_chars(content);
        self.space = content.last().is_some_and(|&b| is_space_byte(b));
    }

    fn keep(&mut self, ch: char) {
        if self.chars <= SHORT_CHARS {
            self.text.push(ch);
        }
    }

    /// Adds a frame's fallback text to the kept text, for the patterns, without counting it:
    /// a browser shows the frame's own document, which the fallback text stands in for.
    fn keep_fallback(&mut self, text: &str) {
        for ch in text.chars() {
            if self.chars > SHORT_CHARS || self.text.len() > SHORT_TEXT_BYTES {
                return;
            }
            if is_space(ch) {
                if !self.text.is_empty() && !self.text.ends_with(' ') {
                    self.text.push(' ');
                }
            } else {
                self.text.push(ch.to_ascii_lowercase());
            }
        }
        if !self.text.is_empty() && !self.text.ends_with(' ') {
            self.text.push(' ');
        }
    }
}

/// The characters of text that starts with a character other than whitespace, with each run
/// of whitespace inside counted as one space and a run at the end not counted. Each character
/// other than whitespace counts, and so does each whitespace byte followed by a byte that is not
/// whitespace. Counted in blocks of 255 bytes with 8-bit sums, which the compiler vectorizes.
pub(crate) fn collapsed_chars(content: &[u8]) -> u64 {
    let starts_char = |b: u8| (b as i8) >= -0x40;
    let Some((&last, init)) = content.split_last() else {
        return 0;
    };
    let next = content.get(1..).unwrap_or_default();
    let mut total = u64::from(starts_char(last) && !is_space_byte(last));
    for (block, next_block) in init.chunks(255).zip(next.chunks(255)) {
        let block_total = block.iter().zip(next_block).fold(0u8, |sum, (&b, &after)| {
            let space = is_space_byte(b);
            sum + u8::from((starts_char(b) & !space) | (space & !is_space_byte(after)))
        });
        total += u64::from(block_total);
    }
    total
}

/// HTML's whitespace: ASCII tab, line feed, form feed, carriage return and space.
fn is_space(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ')
}

/// [`is_space`] for a byte, written as comparisons the compiler can vectorize.
fn is_space_byte(b: u8) -> bool {
    (b == b' ') | ((b.wrapping_sub(b'\t') <= 4) & (b != 0x0b))
}

/// Measures the visible text, the `<noscript>` text and the app containers in one walk.
pub(super) fn measure(dom: &Dom) -> Measure {
    let mut measure = Measure::default();
    // Open shell containers: the pattern, the node after the container's subtree, and the
    // character count when it was entered.
    let mut open: Vec<(usize, Option<NodeId>, u64)> = Vec::new();
    let mut next = Some(NodeId::DOCUMENT);
    while let Some(id) = next {
        let node = dom.node(id);
        let mut descend = !node.hidden;
        match &node.kind {
            NodeKind::Text(text) if !node.hidden => measure.push_text(text),
            NodeKind::Element(element) if !node.hidden => {
                let name = element.html_name();
                let noscript = name == Some(&local_name!("noscript"));
                if name == Some(&local_name!("a")) && element.attr("href").is_some() {
                    measure.links += 1;
                }
                if noscript && !node.shown {
                    let chars = noscript_text(dom, id, &mut measure.noscript);
                    measure.noscripts.push((id, chars));
                }
                if name.is_some_and(separates) {
                    measure.space = measure.chars > 0;
                }
                // Style and script source is no text in any namespace: SVG has both elements.
                let raw = name.is_some_and(is_raw) || element.is_script_or_style();
                if raw && !(noscript && node.shown) {
                    descend = false;
                    if name == Some(&local_name!("iframe")) {
                        for child in dom.ids_of_children(id) {
                            if let NodeKind::Text(text) = &dom.node(child).kind {
                                measure.keep_fallback(text);
                            }
                        }
                    }
                } else if let Some(index) = shell(element) {
                    open.push((
                        index,
                        dom.next_in(NodeId::DOCUMENT, id, false),
                        measure.chars,
                    ));
                }
            }
            _ => {}
        }
        next = dom.next_in(NodeId::DOCUMENT, id, descend);
        while let Some(&(index, end, entered)) = open.last() {
            if end != next {
                break;
            }
            open.pop();
            if measure.chars.saturating_sub(entered) < EMPTY_CHARS {
                measure.shells.push(index);
            }
        }
    }
    measure
}

/// The shell pattern an element is a container of, if any.
fn shell(element: &Element) -> Option<usize> {
    let id = element.attr("id").map(str::trim);
    // Most elements have no id; the table is searched only for a candidate.
    let candidate = id.is_some_and(|id| id.len() <= 8) || element.local.len() == 8;
    if !candidate {
        return None;
    }
    let name: &str = &element.local;
    PATTERNS.iter().position(|pattern| match pattern.kind {
        Kind::ShellId => id.is_some_and(|id| id.eq_ignore_ascii_case(pattern.needle)),
        Kind::ShellElement => name.eq_ignore_ascii_case(pattern.needle),
        _ => false,
    })
}

/// Adds the text inside a `<noscript>` (its markup, when the parser kept it as text) to `out`,
/// in ASCII lower case with whitespace collapsed, while `out` is under [`NOSCRIPT_CHARS`]
/// bytes.
/// Returns the characters of the `<noscript>`'s own text, script and style source excluded.
fn noscript_text(dom: &Dom, root: NodeId, out: &mut String) -> u64 {
    let mut own = Measure::default();
    let mut next = Some(root);
    while let Some(id) = next {
        let node = dom.node(id);
        let mut descend = true;
        match &node.kind {
            NodeKind::Text(text) => {
                own.count(text);
                for ch in text.chars() {
                    if out.len() >= NOSCRIPT_CHARS {
                        break;
                    }
                    if is_space(ch) {
                        if !out.is_empty() && !out.ends_with(' ') {
                            out.push(' ');
                        }
                    } else {
                        out.push(ch.to_ascii_lowercase());
                    }
                }
            }
            NodeKind::Element(element) => {
                descend = !element.html_name().is_some_and(|name| {
                    matches!(*name, local_name!("script") | local_name!("style"))
                });
                if element.html_name().is_some_and(separates) {
                    own.space = own.chars > 0;
                }
            }
            _ => {}
        }
        next = dom.next_in(root, id, descend);
    }
    if !out.is_empty() && !out.ends_with(' ') && out.len() < NOSCRIPT_CHARS {
        out.push(' ');
    }
    own.chars
}

#[cfg(test)]
mod tests {
    /// A frame's fallback text is kept up to the byte limit, whatever its characters' widths.
    #[test]
    fn frame_fallback_text_is_kept_up_to_its_byte_limit() {
        let mut measure = super::Measure::default();
        measure.keep_fallback(&format!("a{}", "é".repeat(10_000)));
        assert!(measure.text.len() <= super::SHORT_TEXT_BYTES + 'é'.len_utf8());
        assert!(measure.text.len() >= super::SHORT_TEXT_BYTES);
    }

    /// Counting in passes gives what counting character by character gives, across nodes.
    #[test]
    fn fast_count_matches_char_by_char() {
        let nodes = [
            "",
            " ",
            "a",
            " a",
            "a ",
            "  héllo\n wörld  ",
            "\t",
            "x",
            "日本 語",
            "\u{a0}b",
            " ",
            " c",
            "\u{b}v\u{c}f\r\n",
            "  \u{b}  ",
            &"long  text ".repeat(100),
            "end",
        ];
        for split in 0..nodes.len() {
            let (mut slow, mut fast) = (super::Measure::default(), super::Measure::default());
            for (index, node) in nodes.iter().enumerate() {
                slow.push_text(node);
                if index < split {
                    fast.push_text(node);
                } else {
                    fast.count(node);
                }
            }
            assert_eq!(
                (slow.chars, slow.space),
                (fast.chars, fast.space),
                "split {split}"
            );
        }
        let mut measure = super::Measure::default();
        measure.push_text(&"word ".repeat(1_000));
        assert_eq!(measure.chars, 4_999);
        assert_eq!(measure.text.chars().count(), 2_000);
    }
}
