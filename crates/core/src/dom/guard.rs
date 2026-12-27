//! Keeps tree construction linear on deeply nested input.
//!
//! For many start tags, html5ever's tree builder checks whether an element is "in scope" by
//! walking its stack of open elements, so n nested block elements cost about n²/2 steps. The
//! guard sits between the tokenizer and the tree builder: when a start tag produced an element
//! deeper than the limit, it closes that element at once, so the stack never grows past the
//! limit, and it drops the element's own end tag later. Content below the limit lands in the
//! deepest kept ancestor.
//!
//! The guard also stops building the tree when it holds more nodes, or more attribute text, than
//! an input of its size made on any real test page: some markup makes the tree builder copy many
//! open elements for each later tag, so a small input could otherwise fill the memory.
//!
//! The guard also closes an `<iframe>` inside `<noscript>` (one in HTML content, not SVG or
//! MathML) as soon as it opens. With the scripting flag off, an iframe left open there would
//! make the rest of the document its raw text, so the page would show nothing; a browser, which
//! runs scripts, reads a noscript's
//! content as text up to the first `</noscript>`, and an iframe's own text is never shown. The
//! guard follows that reading of the tokens, not the tree: the tree builder moves an iframe out
//! of a `<noscript>` in `<head>`, where it would still take the rest of the document.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

use html5ever::LocalName;
use html5ever::tokenizer::{Tag, TagKind, Token, TokenSink, TokenSinkResult};
use html5ever::tree_builder::{TreeBuilder, TreeSink as _};

use super::sink::Sink;
use super::{Dom, NodeId};

/// The void elements of HTML, which a start tag opens and closes at once whatever its slash.
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "image", "img",
    "input", "keygen", "link", "meta", "param", "source", "track", "wbr",
];

/// HTML elements never closed early: raw-text and RCDATA elements (their content must stay raw
/// text, or script text could become visible), elements with special end-tag rules, and the
/// internals of tables and selects, whose insertion modes an early end tag would disturb. SVG
/// and MathML elements with these names have none of these rules, so they are closed like any
/// other. A `<noscript>` holds markup, as the scripting flag is off, so it is closed like
/// any other element too.
const NOT_CLOSABLE: &[&str] = &[
    "script",
    "style",
    "textarea",
    "title",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "template",
    "br",
    "p",
    "html",
    "head",
    "body",
    "frameset",
    "frame",
    "table",
    "caption",
    "colgroup",
    "col",
    "tbody",
    "thead",
    "tfoot",
    "tr",
    "td",
    "th",
    "select",
    "option",
    "optgroup",
];

pub(super) struct Guard<'a> {
    builder: TreeBuilder<NodeId, Sink>,
    limit: u32,
    /// End tags still to drop, by name: one for each element closed early. Forgotten once the
    /// tree builder inserts an element at or above the limit: the elements around every one
    /// closed early have closed, so an end tag of an element its author left open would
    /// otherwise take a later, unrelated one with the same name.
    pending_ends: RefCell<HashMap<LocalName, u32>>,
    flattened: Cell<u64>,
    /// The most nodes the tree may have, and the most attribute bytes its elements may have;
    /// past either, the rest of the input is left out.
    node_limit: usize,
    attribute_limit: usize,
    stopped: Cell<bool>,
    /// A `<noscript>` start tag was seen and no `</noscript>` since: a browser running scripts
    /// reads what follows as the noscript's text up to the first end tag, so noscripts do not
    /// nest.
    in_noscript: Cell<bool>,
    /// The tree builder holds an element whose content is raw text (`<title>`, `<script>`,
    /// `<textarea>`...): the next end tag the tokenizer sends is the one that ends it, and is
    /// never dropped, or the tokenizer would leave raw text while the tree builder stays in it.
    in_raw_text: Cell<bool>,
    /// Set by the caller to end the conversion early: every later token is skipped.
    stop: Option<&'a AtomicBool>,
}

impl<'a> Guard<'a> {
    pub(super) fn new(
        builder: TreeBuilder<NodeId, Sink>,
        limit: u32,
        (node_limit, attribute_limit): (usize, usize),
        stop: Option<&'a AtomicBool>,
    ) -> Guard<'a> {
        Guard {
            builder,
            limit,
            pending_ends: RefCell::new(HashMap::new()),
            flattened: Cell::new(0),
            node_limit,
            attribute_limit,
            stopped: Cell::new(false),
            in_noscript: Cell::new(false),
            in_raw_text: Cell::new(false),
            stop,
        }
    }

    /// How many elements were closed early.
    pub(super) fn flattened(&self) -> u64 {
        self.flattened.get()
    }

    /// Whether the tree reached the node or attribute limit, so the rest of the input was left
    /// out.
    pub(super) fn stopped(&self) -> bool {
        self.stopped.get()
    }

    pub(super) fn into_dom(self) -> Dom {
        self.builder.sink.finish()
    }

    /// Whether a self-closing start tag with this name makes an element that is closed at once:
    /// a void element, an `<svg/>` or `<math/>`, or any element in SVG or MathML content. On any
    /// other element in HTML content the slash is ignored, so `<div/>` opens a div that stays
    /// open, and the guard watches it like `<div>`.
    fn closes_at_once(&self, name: &str) -> bool {
        VOID.contains(&name)
            || matches!(name, "svg" | "math")
            || self
                .builder
                .adjusted_current_node_present_but_not_in_html_namespace()
    }

    /// Whether the tree holds more nodes, or its elements more attribute bytes, than allowed.
    fn limits_reached(&self) -> bool {
        let sink = &self.builder.sink;
        sink.nodes() > self.node_limit || sink.attribute_bytes() > self.attribute_limit
    }

    /// Follows the `<noscript>` start and end tags; true for an `<iframe>` start tag inside a
    /// noscript.
    fn track_noscript(&self, tag: &Tag) -> bool {
        match (&tag.kind, &*tag.name) {
            // In SVG or MathML a noscript is an element of that language, which a browser
            // running scripts parses as markup and closes with it; only one in HTML content
            // holds what follows as text until its end tag.
            // Its self-closing slash is ignored, as on any element that is not void.
            (TagKind::StartTag, "noscript")
                if !self
                    .builder
                    .adjusted_current_node_present_but_not_in_html_namespace() =>
            {
                self.in_noscript.set(true);
            }
            (TagKind::EndTag, "noscript") => self.in_noscript.set(false),
            (TagKind::StartTag, "iframe") => return self.in_noscript.get(),
            _ => {}
        }
        false
    }

    /// Hands the tree builder an end tag for the element `name` that has just opened.
    fn close(&self, name: LocalName, line_number: u64) {
        let end = Tag {
            kind: TagKind::EndTag,
            name,
            self_closing: false,
            attrs: Vec::new(),
            had_duplicate_attributes: false,
        };
        let _ = self
            .builder
            .process_token(Token::TagToken(end), line_number);
    }
}

impl TokenSink for Guard<'_> {
    type Handle = NodeId;

    fn process_token(&self, token: Token, line_number: u64) -> TokenSinkResult<NodeId> {
        if crate::stop::requested(self.stop) {
            return TokenSinkResult::Continue;
        }
        if self.stopped.get() || self.limits_reached() {
            self.stopped.set(true);
            // The end of the input still closes what is open.
            if !matches!(token, Token::EOFToken) {
                return TokenSinkResult::Continue;
            }
        }
        let mut start = None;
        let mut iframe_in_noscript = false;
        if let Token::TagToken(tag) = &token {
            iframe_in_noscript = self.track_noscript(tag);
            match tag.kind {
                TagKind::EndTag if self.in_raw_text.replace(false) => {}
                TagKind::EndTag => {
                    if let Some(count) = self.pending_ends.borrow_mut().get_mut(&tag.name)
                        && *count > 0
                    {
                        *count -= 1;
                        return TokenSinkResult::Continue;
                    }
                }
                TagKind::StartTag if !tag.self_closing || !self.closes_at_once(&tag.name) => {
                    start = Some(tag.name.clone());
                }
                TagKind::StartTag => {}
            }
        }
        let inserted_before = self.builder.sink.inserted();
        let result = self.builder.process_token(token, line_number);
        if iframe_in_noscript && matches!(result, TokenSinkResult::RawData(_)) {
            // Close the iframe at once; the tokenizer stays in its data state.
            self.close(LocalName::from("iframe"), line_number);
            return TokenSinkResult::Continue;
        }
        if matches!(result, TokenSinkResult::RawData(_)) {
            self.in_raw_text.set(true);
        }
        let sink = &self.builder.sink;
        if sink.inserted() != inserted_before
            && sink.last_depth() <= self.limit
            && !self.pending_ends.borrow().is_empty()
        {
            // A new map, so the next ones start small.
            *self.pending_ends.borrow_mut() = HashMap::new();
        }
        if let Some(name) = start
            && sink.inserted() != inserted_before
            && sink.last_depth() > self.limit
            && matches!(result, TokenSinkResult::Continue)
            && !(sink.last_is_html() && NOT_CLOSABLE.contains(&&*name))
        {
            self.close(name.clone(), line_number);
            *self.pending_ends.borrow_mut().entry(name).or_insert(0) += 1;
            self.flattened.set(self.flattened.get().saturating_add(1));
        }
        result
    }

    fn end(&self) {
        self.builder.end();
    }

    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.builder
            .adjusted_current_node_present_but_not_in_html_namespace()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Mode, Options, convert};

    fn both(html: &str) -> [String; 2] {
        [Mode::Full, Mode::Llm].map(|mode| {
            convert(html, &Options::new().with_mode(mode))
                .map(|conversion| conversion.markdown().to_owned())
                .unwrap_or_default()
        })
    }

    #[test]
    fn a_cdata_section_is_text_only_in_foreign_content() {
        for markdown in both("<p>a<![CDATA[hidden]]>b</p>") {
            assert_eq!(markdown, "ab\n");
        }
        for markdown in both("<p>a<math><mi><![CDATA[x]]></mi></math>b</p>") {
            assert!(markdown.contains('x'), "{markdown}");
        }
    }

    #[test]
    fn a_noscript_in_foreign_content_does_not_close_a_later_iframe() {
        for html in [
            "<svg><noscript></svg><p>Before.</p><iframe src=/f>fallback text</iframe><p>After.</p>",
            "<math><noscript></math><p>Before.</p><iframe src=/f>fallback text</iframe><p>After.</p>",
        ] {
            for markdown in both(html) {
                assert!(!markdown.contains("fallback text"), "{html}: {markdown}");
                assert!(markdown.contains("After."), "{html}: {markdown}");
            }
        }
    }

    #[test]
    fn an_iframe_left_open_in_a_noscript_still_ends_with_it() {
        let html = "<noscript><iframe src=/f></noscript><p>After.</p>";
        for markdown in both(html) {
            assert!(markdown.contains("After."), "{markdown}");
        }
    }

    #[test]
    fn noscripts_do_not_nest() {
        // A browser running scripts ends a noscript's text at the first `</noscript>`; a later
        // iframe outside it keeps its fallback text out of the page.
        let html = "<noscript><noscript>x</noscript><p>Before.</p><iframe src=/f>fallback text</iframe><p>After.</p>";
        for markdown in both(html) {
            assert!(!markdown.contains("fallback text"), "{markdown}");
            assert!(markdown.contains("After."), "{markdown}");
        }
    }

    #[test]
    fn an_iframe_left_open_deeper_in_a_noscript_still_ends_with_it() {
        for html in [
            "<noscript><div><span><iframe src=/f></noscript><p>After.</p>",
            "<body><noscript><template><iframe src=/f></template></noscript><p>After.</p>",
        ] {
            for markdown in both(html) {
                assert!(markdown.contains("After."), "{html}: {markdown}");
            }
        }
    }

    #[test]
    fn an_unclosed_flattened_element_does_not_take_a_later_end_tag() {
        let html = format!(
            "{}<a href=/deep>deep{}<p><a href=/y>link</a> trailing words</p>",
            "<div>".repeat(30),
            "</div>".repeat(30)
        );
        for mode in [Mode::Full, Mode::Llm] {
            let options = Options::new().with_mode(mode).with_max_depth(20);
            let conversion = convert(&html, &options).expect("converts");
            assert!(
                conversion.markdown().contains("[link](/y) trailing words"),
                "{:?}",
                conversion.markdown()
            );
        }
    }

    #[test]
    fn an_end_tag_that_closes_raw_text_is_never_dropped() {
        // Each closes a foreign element early past the depth limit, so one later end tag of its
        // name is dropped; that end tag must not be the one that ends an HTML element's raw
        // text, or the tokenizer and the tree builder would disagree about what follows.
        let deep = "<svg><g>".repeat(300);
        let shallow = "</g></svg>".repeat(300);
        let cases = [
            (
                4,
                "<svg><g><title>x</g></svg><svg><title><title>a</title><p>after".to_owned(),
            ),
            (
                4,
                "<svg><g><script>x</g></svg><svg><title><script>a</script><p>after".to_owned(),
            ),
            (
                4,
                "<svg><g><style>x</g></svg><svg><title><style>a</style><p>after".to_owned(),
            ),
            (
                4,
                "<svg><g><textarea>x</g></svg><svg><title><textarea>a</textarea><p>after"
                    .to_owned(),
            ),
            (
                512,
                format!("{deep}<title>x{shallow}<svg><title><title>a</title><p>after"),
            ),
        ];
        for (depth, html) in cases {
            for mode in [Mode::Full, Mode::Llm] {
                let options = Options::new().with_mode(mode).with_max_depth(depth);
                let conversion = convert(&html, &options).expect("converts");
                assert!(
                    conversion.markdown().contains("after"),
                    "{depth} {html:.80}: {:?}",
                    conversion.markdown()
                );
            }
        }
    }
}
