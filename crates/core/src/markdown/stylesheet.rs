//! What a page's own stylesheets say about display, read in one pass at the top level of its
//! `<style>` elements:
//!
//! - the ids they hide: a rule `#name { display: none }`, for an id no other rule shows (one
//!   inside a media query, one with a class or state that a script can switch on, or one nested
//!   in its rule);
//! - the classes they show as blocks: a rule `.name { display: block }` (or `flex`, `grid`,
//!   `list-item`, `table`, `flow-root`), for a class no other rule displays otherwise.
//!
//! Nothing else of CSS is evaluated.

use std::collections::{HashMap, HashSet};

use super::css;

/// The most blocks open at once in a style sheet that is read on: real ones nest about ten deep,
/// and each open block takes memory.
const MAX_OPEN_BLOCKS: usize = 10_000;

/// What the stylesheets say.
#[derive(Default)]
pub(super) struct Sheets {
    /// The ids hidden.
    pub(super) hidden_ids: HashSet<String>,
    /// The classes shown as blocks.
    pub(super) block_classes: HashSet<String>,
}

/// Reads the stylesheets `sheets`, in document order.
pub(super) fn read<'a>(sheets: impl IntoIterator<Item = &'a str>) -> Sheets {
    let mut rules = Rules::default();
    for sheet in sheets {
        rules.read(sheet);
    }
    let hidden_ids = rules
        .hidden
        .into_iter()
        .filter(|(id, hidden)| *hidden && !rules.shown.contains(id))
        .map(|(id, _)| id)
        .collect();
    let block_classes = rules
        .blocks
        .into_iter()
        .filter(|(class, block)| *block && !rules.not_blocks.contains(class))
        .map(|(class, _)| class)
        .collect();
    Sheets {
        hidden_ids,
        block_classes,
    }
}

#[derive(Default)]
struct Rules {
    /// The ids of top-level rules of one plain `#id` selector that set `display`, and whether
    /// the last of them sets it to `none`.
    hidden: HashMap<String, bool>,
    /// The ids some other rule names with a `display` that shows them.
    shown: HashSet<String>,
    /// The classes of top-level rules of one plain `.class` selector that set `display`, and
    /// whether the last of them shows a block.
    blocks: HashMap<String, bool>,
    /// The classes some other rule names with a `display` that is not a block.
    not_blocks: HashSet<String>,
}

/// A block being read, as places in the style sheet, so that a rule that does not matter costs
/// no copy.
struct Block<'a> {
    /// The selector list or at-rule before it, as written.
    prelude: &'a str,
    /// Where its declarations go on after its `{` or the last block nested in it.
    start: usize,
    /// Its declarations before that.
    before: String,
    /// The place among the open blocks of the innermost style rule around the blocks in this
    /// one: this one, or the one around it when this is an at-rule.
    style_rule: Option<usize>,
    /// Whether the rules nested in it have noted its ids as shown, and its classes as not
    /// blocks: once is enough for all of them.
    ids_noted: bool,
    classes_noted: bool,
}

impl Rules {
    fn read(&mut self, css: &str) {
        let bytes = css.as_bytes();
        let mut open: Vec<Block<'_>> = Vec::new();
        // Where the text since the last `{`, `}` or `;` starts.
        let (mut at, mut text) = (0, 0);
        while let Some(offset) = bytes
            .get(at..)
            .and_then(|rest| rest.iter().position(|&byte| starts_syntax(byte)))
        {
            at += offset;
            if let Some((_, end)) = css::piece(css, at) {
                at = end;
                continue;
            }
            match bytes.get(at) {
                Some(b'{') => {
                    if open.len() == MAX_OPEN_BLOCKS {
                        return;
                    }
                    if let Some(block) = open.last_mut() {
                        block
                            .before
                            .push_str(css.get(block.start..text).unwrap_or_default());
                    }
                    let prelude = css.get(text..at).unwrap_or_default();
                    let style_rule = if is_at_rule(prelude, open.is_empty()) {
                        open.last().and_then(|block| block.style_rule)
                    } else {
                        Some(open.len())
                    };
                    open.push(Block {
                        prelude,
                        start: at + 1,
                        before: String::new(),
                        style_rule,
                        ids_noted: false,
                        classes_noted: false,
                    });
                }
                Some(b'}') => {
                    if let Some(mut block) = open.pop() {
                        let last = css.get(block.start..at).unwrap_or_default();
                        if block.before.is_empty() {
                            self.rule(block.prelude, last, &mut open);
                        } else {
                            block.before.push_str(last);
                            self.rule(block.prelude, &block.before, &mut open);
                        }
                    }
                    if let Some(block) = open.last_mut() {
                        block.start = at + 1;
                    }
                }
                Some(b';') => {}
                _ => {
                    at += 1;
                    continue;
                }
            }
            at += 1;
            text = at;
        }
    }

    /// Notes what a finished rule says about ids and classes. `open` holds the at-rules and rules
    /// around it: the style rule it is nested in, if any, is one that a nested rule or at-rule
    /// that displays otherwise may apply to.
    fn rule(&mut self, prelude: &str, declarations: &str, open: &mut [Block<'_>]) {
        let Some(display) = last_display(declarations) else {
            return;
        };
        let hides = display == "none";
        let shows_block = matches!(
            display.split_whitespace().next(),
            Some("block" | "flex" | "grid" | "list-item" | "table" | "flow-root")
        );
        let top_level = open.is_empty();
        let around = open.last().and_then(|block| block.style_rule);
        if let Some(parent) = around.and_then(|place| open.get_mut(place)) {
            if !hides && !std::mem::replace(&mut parent.ids_noted, true) {
                let selector = css::without_comments(parent.prelude);
                self.shown
                    .extend(names_in(selector.trim(), '#').map(str::to_owned));
            }
            if !shows_block && !std::mem::replace(&mut parent.classes_noted, true) {
                let selector = css::without_comments(parent.prelude);
                self.not_blocks
                    .extend(names_in(selector.trim(), '.').map(str::to_owned));
            }
        }
        let text = css::without_comments(prelude);
        let prelude = trimmed(&text, top_level);
        if prelude.starts_with('@') {
            return;
        }
        for selector in selectors(prelude) {
            let selector = selector.trim();
            match plain_id(selector) {
                Some(id) if top_level => {
                    self.hidden.insert(id.to_owned(), hides);
                }
                _ if !hides => self
                    .shown
                    .extend(names_in(selector, '#').map(str::to_owned)),
                _ => {}
            }
            match plain_class(selector) {
                Some(class) if top_level => {
                    self.blocks.insert(class.to_owned(), shows_block);
                }
                _ if !shows_block => self
                    .not_blocks
                    .extend(names_in(selector, '.').map(str::to_owned)),
                _ => {}
            }
        }
    }
}

/// The value of the last `display` declaration, lowercase, without `!important`.
fn last_display(declarations: &str) -> Option<String> {
    super::css::last_value(declarations, "display")
}

/// Whether CSS may read more than plain text from this byte: the start of a comment, a string,
/// an escape or a `url(`, or the start or end of a block or a declaration.
fn starts_syntax(byte: u8) -> bool {
    matches!(
        byte,
        b'/' | b'"' | b'\'' | b'\\' | b'u' | b'U' | b'{' | b'}' | b';'
    )
}

/// Whether a character may be part of an id or a class name in a selector (without escapes).
fn name_char(c: char) -> bool {
    css::name_char(c)
}

/// The selectors of a selector list: it is split at each `,` outside strings, parentheses and
/// brackets (`[data-x="a, b"]`, `:is(#a, #b)`).
fn selectors(list: &str) -> Vec<&str> {
    let mut selectors = Vec::new();
    let (mut depth, mut quote, mut escaped, mut start) = (0u32, None, false, 0);
    for (index, c) in list.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match (c, quote) {
            ('\\', _) => escaped = true,
            (_, Some(open)) => {
                if c == open {
                    quote = None;
                }
            }
            ('"' | '\'', None) => quote = Some(c),
            ('(' | '[', None) => depth += 1,
            (')' | ']', None) => depth = depth.saturating_sub(1),
            (',', None) if depth == 0 => {
                selectors.push(list.get(start..index).unwrap_or_default());
                start = index + 1;
            }
            _ => {}
        }
    }
    selectors.push(list.get(start..).unwrap_or_default());
    selectors
}

/// The name of a selector that is one `prefix` and a name, and nothing else.
fn plain_name(selector: &str, prefix: char) -> Option<&str> {
    let name = selector.strip_prefix(prefix)?;
    let valid = name.chars().all(name_char) && !name.starts_with(|c: char| c.is_ascii_digit());
    (valid && !name.is_empty()).then_some(name)
}

/// The id of a selector that is one `#id` and nothing else.
fn plain_id(selector: &str) -> Option<&str> {
    plain_name(selector, '#')
}

/// The class of a selector that is one `.class` and nothing else.
fn plain_class(selector: &str) -> Option<&str> {
    plain_name(selector, '.')
}

/// The ids (`prefix` `#`) or classes (`.`) a selector names anywhere in it.
fn names_in(selector: &str, prefix: char) -> impl Iterator<Item = &str> {
    selector.split(prefix).skip(1).filter_map(|rest| {
        let end = rest.find(|c: char| !name_char(c)).unwrap_or(rest.len());
        rest.get(..end).filter(|name| !name.is_empty())
    })
}

/// Whether a prelude, as written, is an at-rule's. Most start with a selector, which one look
/// tells; only one that starts with a comment, or with a comment marker, is read without them.
fn is_at_rule(prelude: &str, top_level: bool) -> bool {
    match prelude.trim_start().as_bytes().first() {
        Some(b'@') => true,
        Some(b'/' | b'<' | b'-') => {
            trimmed(&css::without_comments(prelude), top_level).starts_with('@')
        }
        _ => false,
    }
}

/// A prelude without the white space around it and, at the top level, without comment markers.
fn trimmed(prelude: &str, top_level: bool) -> &str {
    if top_level {
        without_comment_markers(prelude)
    } else {
        prelude.trim()
    }
}

/// A top-level prelude without the `<!--` and `-->` before it, which CSS ignores at the top
/// level of a style sheet: old pages wrap their whole style sheet in them.
fn without_comment_markers(prelude: &str) -> &str {
    let mut rest = prelude.trim();
    while let Some(after) = rest
        .strip_prefix("<!--")
        .or_else(|| rest.strip_prefix("-->"))
    {
        rest = after.trim_start();
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::{MAX_OPEN_BLOCKS, read};

    fn hidden(css: &str) -> Vec<String> {
        let mut ids: Vec<String> = read([css]).hidden_ids.into_iter().collect();
        ids.sort();
        ids
    }

    fn blocks(css: &str) -> Vec<String> {
        let mut classes: Vec<String> = read([css]).block_classes.into_iter().collect();
        classes.sort();
        classes
    }

    #[test]
    fn a_semicolon_in_a_string_or_function_does_not_end_a_declaration() {
        assert_eq!(hidden("#a{display:none}"), ["a"]);
        assert!(hidden("#a{content:\"x;display:none;\"}").is_empty());
        assert!(hidden("#a{background:url(x;display:none;)}").is_empty());
        assert_eq!(hidden("#a{content:\"x;y\";display:none}"), ["a"]);
        assert_eq!(
            blocks(".a{content:'x;display:inline';display:block}"),
            ["a"]
        );
    }

    #[test]
    fn a_top_level_class_rule_with_a_block_display_shows_a_block() {
        assert_eq!(
            blocks(".a{color:red;display:block} .b,.c{display:flex}"),
            ["a", "b", "c"]
        );
        assert_eq!(blocks(".a{display:LIST-ITEM !important}"), ["a"]);
        assert!(blocks(".a{display:inline-block} .b{display:contents}").is_empty());
    }

    #[test]
    fn every_rule_nested_in_a_rule_counts_for_its_names() {
        // The first nested rule says nothing about the id, the second shows it.
        let css = "#a{display:none} .b{display:block} #a.b{c{display:none} @x{d{display:inline}}}";
        assert!(hidden(css).is_empty() && blocks(css).is_empty());
        let css = "#a{display:none} .b{display:block} #a.b{c{display:flex} d{display:none}}";
        assert!(hidden(css).is_empty() && blocks(css).is_empty());
        assert_eq!(hidden("#a{display:none} #a{c{display:none}}"), ["a"]);
        // The space around a selector, a no-break space too, is no part of its last name.
        assert!(hidden("#a{display:none} #a\u{a0}{c{display:flex}}").is_empty());
        assert!(blocks(".b{display:block} .b\u{a0}{c{display:none}}").is_empty());
    }

    #[test]
    fn a_style_sheet_is_read_until_too_many_blocks_are_open() {
        let nested = |blocks: usize| {
            let (open, close) = ("@x{".repeat(blocks), "}".repeat(blocks));
            hidden(&format!(
                "#a{{display:none}} {open}{close} #a{{display:block}} #b{{display:none}}"
            ))
        };
        assert_eq!(nested(MAX_OPEN_BLOCKS), ["b"]);
        assert_eq!(nested(MAX_OPEN_BLOCKS + 1), ["a"]);
    }

    #[test]
    fn an_at_rule_is_known_behind_comments_and_comment_markers() {
        for at_rule in ["@x", " /**/ @x", "<!-- @x", "<!--/*c*/--> /*c*/@x"] {
            let css = format!("#a{{display:none}} {at_rule}{{display:block}}");
            assert_eq!(hidden(&css), ["a"], "{at_rule}");
            // Not the rule around the nested one.
            let css = format!("#b{{display:none}} {at_rule}#b{{c{{display:block}}}}");
            assert_eq!(hidden(&css), ["b"], "{at_rule}");
        }
        // Markers count only at the top level: here one starts a selector.
        assert!(hidden("#b{display:none} a{<!--@x #b{c{display:block}}}").is_empty());
    }

    #[test]
    fn a_class_another_rule_displays_otherwise_is_not_a_block() {
        assert!(blocks(".a{display:block} .a{display:inline}").is_empty());
        assert!(blocks(".a{display:block} @media (min-width:40em){.a{display:inline}}").is_empty());
        assert!(blocks(".a{display:block} .open .a{display:none}").is_empty());
        assert_eq!(blocks(".a{display:block} .a:hover{display:flex}"), ["a"]);
        assert!(blocks("div .a{display:block} @media print{.b{display:block}}").is_empty());
    }

    #[test]
    fn a_top_level_id_rule_with_display_none_hides() {
        assert_eq!(hidden("#panel { color: red; display: none }"), ["panel"]);
        assert_eq!(hidden("#a, #b{display:NONE !important}"), ["a", "b"]);
    }

    #[test]
    fn the_last_rule_for_an_id_wins() {
        assert!(hidden("#a{display:none} #a{display:block}").is_empty());
        assert_eq!(hidden("#a{display:block} #a{display:none}"), ["a"]);
    }

    #[test]
    fn an_id_another_rule_shows_is_not_hidden() {
        assert!(hidden("#a{display:none} @media (min-width:40em){#a{display:block}}").is_empty());
        assert!(hidden("#a{display:none} #a.open{display:flex}").is_empty());
        assert!(hidden("#a{display:none} body.ready #a{display:block}").is_empty());
    }

    #[test]
    fn rules_that_are_not_a_plain_top_level_id_hide_nothing() {
        assert!(hidden("@media print { #a { display: none } }").is_empty());
        assert!(hidden(".a { display: none } #b .c { display: none }").is_empty());
        assert!(hidden("#a:hover { display: none } #1a { display: none }").is_empty());
        assert!(hidden("#a { visibility: hidden }").is_empty());
    }

    #[test]
    fn comments_strings_and_broken_css_are_read_safely() {
        assert_eq!(
            hidden("/* #b { display: none } */ #a { content: '}'; display: none }"),
            ["a"]
        );
        assert!(hidden("}}} #a { display: none").is_empty());
        assert!(hidden(&"{".repeat(100_000)).is_empty());
        assert!(hidden("#a { display: none } /* open").contains(&"a".to_owned()));
    }

    #[test]
    fn a_comment_separates_what_is_around_it() {
        assert!(hidden("#a { dis/**/play: none }").is_empty());
        assert!(hidden("#a { display: n/**/one }").is_empty());
        assert!(hidden("#/*x*/a { display: none }").is_empty());
        assert!(hidden("#a/**/b { display: none }").is_empty());
        assert!(blocks(".b { dis/**/play: block }").is_empty());
        assert_eq!(hidden("#a { display:/* x */none }"), ["a"]);
    }

    #[test]
    fn a_selector_list_is_split_at_commas_outside_strings_and_brackets() {
        assert!(hidden("[data-x=\", #a, \"] { display: none }").is_empty());
        assert!(blocks("[data-x=\", .b, \"] { display: block }").is_empty());
        assert!(hidden(":is(#a, #b) { display: none }").is_empty());
        assert_eq!(hidden("#a , #b { display: none }"), ["a", "b"]);
    }

    #[test]
    fn an_unquoted_url_in_a_rule_is_read_whole() {
        assert_eq!(
            hidden("#a { background: url(https://ex.com/a}b); display: none }"),
            ["a"]
        );
        assert_eq!(
            hidden("#a { background: url(/*b); display: none } #c { display: none }"),
            ["a", "c"]
        );
        assert_eq!(
            blocks(".b { background: url(https://ex.com/a/*b); display: block }"),
            ["b"]
        );
    }

    #[test]
    fn a_rule_nested_in_an_id_rule_that_shows_it_keeps_it_shown() {
        assert!(hidden("#a { display: none; &.open { display: block } }").is_empty());
        assert!(
            hidden("#a { display: none; @media (min-width: 40em) { display: flex } }").is_empty()
        );
        assert_eq!(hidden("#a { display: none; &.open { color: red } }"), ["a"]);
        assert!(blocks(".b { display: block; &.x { display: inline } }").is_empty());
    }

    #[test]
    fn comment_markers_around_the_style_sheet_are_ignored() {
        assert_eq!(hidden("<!-- #a { display: none } -->"), ["a"]);
        assert_eq!(hidden("--> <!--\n#a { display: none }"), ["a"]);
    }
}
