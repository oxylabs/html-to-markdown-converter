//! The Markdown of `full` mode, read back by a CommonMark renderer (`comrak`, with only the
//! pipe-table and strikethrough extensions), on generated documents of paragraphs, headings,
//! lists, definition lists, code blocks, quotes, tables, inline elements, links, images and media.
//!
//! The renderer must show exactly the document's text (alt text for images, a colon before each
//! definition) and no formatting the HTML lacks: strong emphasis, emphasis and strikethrough only
//! where the HTML has them, and likewise code, subscripts, superscripts, headings and lists (each
//! character in the list it is in, no two lists joined), and links and images with the URLs and
//! titles the HTML gives them.
//!
//! `PROPTEST_CASES` sets the number of cases (default 256).

use comrak::arena_tree::NodeEdge;
use comrak::nodes::{ListType, NodeValue};
use comrak::{Arena, parse_document};
use html_to_markdown_converter::{Mode, Options, convert};
use proptest::prelude::*;

/// Pieces of text: Markdown syntax and near misses, letters, digits, whitespace and Unicode.
#[rustfmt::skip]
const PIECES: &[&str] = &[
    "\\", "`", "``", "```", "*", "**", "***", "_", "__", "~", "~~", "~~~", "[", "]", "[x]", "![",
    "](", "(", ")", "<", ">", "</", "<!", "<?", "<a", "<b>", "<http://ex.com>", "&", "&amp;",
    "&copy;", "&#169;", "&#x41;", "&#12345678;", "&#", "#", "##", "# ", "- ", "-", "--", "---",
    "+ ", "+", "= ", "=", "===", "1. ", "1.", "2) ", "123456789. ", "1234567890. ", ".", ") ",
    "|", "!", "\"", "'", "$", ":", ";", "/", "@", "a", "b", "x", "Z", "0", "7", "41", " ", "  ",
    "\t", "\n", "é", "日本", "😀", "\u{a0}", "\u{200b}", "\u{2028}", "\u{3000}", "\u{85}",
    "\u{feff}", "\u{ad}", "a_b", "x*y",
];

/// The page's URL, the base of the links.
const PAGE: &str = "https://ex.com/a/page";

/// An `href` attribute as written in HTML, and the URL its link must have; `None` where the link
/// becomes text.
type Href = (&'static str, Option<&'static str>);

/// A `title` attribute as written in HTML, and the title its link must have.
type Title = (&'static str, &'static str);

/// Link `href` attributes and their URLs.
#[rustfmt::skip]
const HREFS: &[Href] = &[
    ("https://ex.com/x", Some("https://ex.com/x")),
    ("/y?q=1&amp;r=2", Some("https://ex.com/y?q=1&r=2")),
    ("../z_(1)", Some("https://ex.com/z_(1)")),
    ("w)x", Some("https://ex.com/a/w)x")),
    ("((((v))))", Some("https://ex.com/a/((((v))))")),
    ("#frag", Some("#frag")),
    ("mailto:a@ex.com", Some("mailto:a@ex.com")),
    ("https://ex.com/a\\*b", Some("https://ex.com/a/*b")),
    ("mailto:a\\*b@ex.com", Some("mailto:a\\*b@ex.com")),
    ("a b", Some("https://ex.com/a/a%20b")),
    ("https://ex.com/&amp;copy;", Some("https://ex.com/&copy;")),
    ("https://ex.com/&lt;&gt;", Some("https://ex.com/%3C%3E")),
    ("\u{fc}", Some("https://ex.com/a/%C3%BC")),
    ("tel:+1 2", Some("tel:+1%202")),
    ("https://ex.com/a|b", Some("https://ex.com/a|b")),
    ("javascript:x()", None),
];

/// Link `title` attributes and their titles.
const TITLES: &[Title] = &[
    ("t", "t"),
    ("a &quot;b&quot; \\ c\\", "a \"b\" \\ c\\"),
    ("x&#10;y", "x y"),
    ("&amp;copy; (p) *q*", "&copy; (p) *q*"),
];

/// Links whose text is their URL or address.
const AUTOLINKS: &[Href] = &[
    ("https://ex.com/p?q=1", Some("https://ex.com/p?q=1")),
    ("mailto:u@ex.com", Some("mailto:u@ex.com")),
];

/// What an autolink's text is: its URL, or the address of a `mailto:` URL.
fn shows(href: Href) -> &'static str {
    href.0.strip_prefix("mailto:").unwrap_or(href.0)
}

/// Image `src` attributes and the URL each image must have; `None` where the image becomes its
/// alt text.
#[rustfmt::skip]
const SOURCES: &[Href] = &[
    ("/i.png", Some("https://ex.com/i.png")),
    ("a b(.png", Some("https://ex.com/a/a%20b(.png")),
    ("https://ex.com/x\\y.png", Some("https://ex.com/x/y.png")),
    ("data:image/png;base64,AA", None),
    ("javascript:x", None),
    ("/blank.gif", None),
];

/// Media elements as HTML, and the text and URL each becomes.
#[rustfmt::skip]
const MEDIA: &[(&str, &str, &str)] = &[
    (r#"<iframe src="https://ex.com/v" title="T &amp; *t*"></iframe>"#, "T & *t*", "https://ex.com/v"),
    (r#"<video src="/m.mp4">fallback</video>"#, "https://ex.com/m.mp4", "https://ex.com/m.mp4"),
];

/// Inline content: text, an element around more content, a link (an `href`, maybe a title, and
/// its content), a link whose text is its URL, an image (a source, alt text, maybe a title), a
/// media element, a line break, a word-break opportunity.
#[derive(Clone, Debug)]
enum Node {
    Text(String),
    Element(&'static str, Vec<Node>),
    Link(Href, Option<Title>, Vec<Node>),
    Autolink(Href),
    Image(Href, String, Option<Title>),
    Media((&'static str, &'static str, &'static str)),
    LineBreak,
    WordBreak,
}

#[derive(Clone, Debug)]
enum Block {
    Paragraph(Vec<Node>),
    Heading(u8, Vec<Node>),
    Rule,
    List(List),
    Definitions(Vec<Group>),
    /// A code block: its language and its content.
    Code(Language, Vec<CodePiece>),
    Quote(Vec<Block>),
    /// A table: whether its first row is `<th>` cells, and its rows of cells.
    Table(bool, Vec<Vec<Vec<Node>>>),
    /// Content that is never shown: `hidden`, or `display: none`.
    Hidden(bool, Vec<Node>),
    /// A `<details>`: its summary and a paragraph.
    Details(Vec<Node>, Vec<Node>),
}

/// A `language-X` class value, and the info string it must give.
type Language = (&'static str, Option<&'static str>);

#[rustfmt::skip]
const LANGUAGES: &[Language] = &[("rust", Some("rust")), ("c++", Some("c++")), ("text", None)];

/// A code block as a renderer reads it: its info string and its code.
type CodeBlock = (String, String);

/// Content of a code block: text, highlighted text, a line break.
#[derive(Clone, Debug)]
enum CodePiece {
    Text(String),
    Span(String),
    Break,
}

/// A group of a definition list: its terms and its definitions.
type Group = (Vec<Vec<Node>>, Vec<Vec<Node>>);

/// A list: ordered or not, its `start`, and its items, each with content and maybe a nested
/// list.
#[derive(Clone, Debug)]
struct List {
    ordered: bool,
    start: Option<u8>,
    items: Vec<(Vec<Node>, Option<Box<List>>)>,
}

/// The inline elements the documents use: styles, code, quotations and transparent ones.
const ELEMENTS: &[&str] = &[
    "b", "strong", "i", "em", "s", "del", "code", "sub", "sup", "q", "span", "u",
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..8).prop_map(|pieces| pieces.concat())
}

fn nodes() -> impl Strategy<Value = Vec<Node>> {
    let leaf = prop_oneof![
        6 => text().prop_map(Node::Text),
        2 => Just(Node::LineBreak),
        1 => Just(Node::WordBreak),
        1 => prop::sample::select(AUTOLINKS).prop_map(Node::Autolink),
        1 => (
            prop::sample::select(SOURCES),
            // A renderer drops U+FEFF at the very start, which alt text can be.
            text().prop_map(|alt| alt.replace('\u{feff}', "")),
            prop::option::of(prop::sample::select(TITLES)),
        )
            .prop_map(|(src, alt, title)| Node::Image(src, alt, title)),
        1 => prop::sample::select(MEDIA).prop_map(Node::Media),
    ];
    let node = leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            3 => (
                prop::sample::select(ELEMENTS),
                prop::collection::vec(inner.clone(), 0..4),
            )
                .prop_map(|(name, children)| Node::Element(name, children)),
            1 => (
                prop::sample::select(HREFS),
                prop::option::of(prop::sample::select(TITLES)),
                prop::collection::vec(inner, 0..4),
            )
                .prop_map(|(href, title, children)| Node::Link(href, title, children)),
        ]
    });
    prop::collection::vec(node, 0..6)
}

fn list() -> impl Strategy<Value = List> {
    let make = |(ordered, start, items)| List {
        ordered,
        start,
        items,
    };
    let items = prop::collection::vec(nodes().prop_map(|nodes| (nodes, None)), 1..4);
    let leaf = (any::<bool>(), prop::option::of(0u8..5), items).prop_map(make);
    leaf.prop_recursive(2, 12, 3, move |inner| {
        let item = (nodes(), prop::option::of(inner.prop_map(Box::new)));
        (
            any::<bool>(),
            prop::option::of(0u8..5),
            prop::collection::vec(item, 1..4),
        )
            .prop_map(make)
    })
}

fn code() -> impl Strategy<Value = Vec<CodePiece>> {
    let piece = prop_oneof![
        3 => text().prop_map(CodePiece::Text),
        1 => text().prop_map(CodePiece::Span),
        1 => Just(CodePiece::Break),
    ];
    prop::collection::vec(piece, 0..5)
}

fn document() -> impl Strategy<Value = Vec<Block>> {
    blocks(true)
}

/// Documents of the blocks whose rendered HTML is the same kind of element again: no
/// definition lists, details or hidden content.
fn simple_document() -> impl Strategy<Value = Vec<Block>> {
    blocks(false)
}

fn blocks(all: bool) -> impl Strategy<Value = Vec<Block>> {
    let others = if all { 1 } else { 0 };
    let group = (
        prop::collection::vec(nodes(), 0..3),
        prop::collection::vec(nodes(), 0..3),
    );
    let block = prop_oneof![
        7 => nodes().prop_map(Block::Paragraph),
        2 => (1u8..=6, nodes()).prop_map(|(level, nodes)| Block::Heading(level, nodes)),
        1 => Just(Block::Rule),
        3 => list().prop_map(Block::List),
        others => prop::collection::vec(group, 1..3).prop_map(Block::Definitions),
        2 => (prop::sample::select(LANGUAGES), code()).prop_map(|(language, code)| Block::Code(language, code)),
        others => (any::<bool>(), nodes()).prop_map(|(attribute, nodes)| Block::Hidden(attribute, nodes)),
        others => (nodes(), nodes()).prop_map(|(summary, body)| Block::Details(summary, body)),
        // The first row has at least two cells, so the table is never a layout table.
        2 => (
            any::<bool>(),
            prop::collection::vec(nodes(), 2..4),
            prop::collection::vec(prop::collection::vec(nodes(), 1..4), 0..3),
        )
            .prop_map(|(header, first, rest)| {
                Block::Table(header, std::iter::once(first).chain(rest).collect())
            }),
    ];
    let block = block.prop_recursive(2, 16, 3, |inner| {
        prop::collection::vec(inner, 1..3).prop_map(Block::Quote)
    });
    prop::collection::vec(block, 1..6)
}

/// How a character is shown: its styles; whether it is code, a subscript, a superscript or
/// part of a heading; and the link it is in, by its URL and title.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shown {
    strong: bool,
    emphasis: bool,
    strike: bool,
    code: bool,
    sub: bool,
    sup: bool,
    heading: bool,
    link: Option<(&'static str, &'static str)>,
    image: Option<(&'static str, &'static str)>,
    /// The innermost list, by its place in document order, and whether it is ordered.
    list: Option<(u32, bool)>,
    code_block: bool,
    /// How many quotes it is in.
    quote: u8,
    /// The table cell it is in: the table, by its place in document order, the row (the header
    /// row first) and the column.
    cell: Option<(u32, u32, u32)>,
}

/// The URLs and titles the documents use, to name the ones the renderer reads back. `|` and
/// `\\`, which renderers percent-encode in the HTML they write, count as themselves.
fn known(value: &str) -> &'static str {
    let decoded = value.replace("%7C", "|").replace("%5C", "\\");
    let value = decoded.as_str();
    HREFS
        .iter()
        .filter_map(|&(_, url)| url)
        .chain(TITLES.iter().map(|&(_, title)| title))
        .chain(AUTOLINKS.iter().filter_map(|&(_, url)| url))
        .chain(SOURCES.iter().filter_map(|&(_, url)| url))
        .chain(MEDIA.iter().map(|&(_, _, url)| url))
        .find(|&known| known == value)
        .unwrap_or("(unknown)")
}

/// A document as HTML, its characters as a browser shows them (a break as a space), and its code
/// blocks (info string and code) as a renderer must read them.
#[derive(Default)]
struct Expected {
    html: String,
    text: Vec<(char, Shown)>,
    code_blocks: Vec<CodeBlock>,
    lists: u32,
    tables: u32,
}

fn html_and_text(blocks: &[Block]) -> Expected {
    let mut expected = Expected::default();
    write_blocks(blocks, Shown::default(), &mut expected);
    expected
}

/// Writes blocks; `base` is how their content is shown (in which quote).
fn write_blocks(blocks: &[Block], base: Shown, e: &mut Expected) {
    for block in blocks {
        match block {
            Block::List(list) => write_list(list, base, e),
            Block::Definitions(groups) => {
                e.html.push_str("<dl>");
                for (terms, definitions) in groups {
                    for term in terms {
                        e.html.push_str("<dt>");
                        let strong = Shown {
                            strong: true,
                            ..base
                        };
                        write(term, strong, false, &mut e.html, &mut e.text);
                        e.html.push_str("</dt>");
                        e.text.push((' ', base));
                    }
                    for definition in definitions {
                        e.html.push_str("<dd>");
                        // A definition with something to show starts with a colon.
                        let mut shows = Vec::new();
                        write(definition, base, false, &mut e.html, &mut shows);
                        let before = visible(&e.text).len();
                        if !started(&e.text) {
                            // The converter drops U+FEFF until the document has content, and
                            // the colon is not content.
                            let content = shows
                                .iter()
                                .position(|&(ch, _)| ch != '\u{feff}' && !ch.is_ascii_whitespace())
                                .unwrap_or(shows.len());
                            let mut at = 0;
                            shows.retain(|&(ch, _)| {
                                at += 1;
                                at > content || ch != '\u{feff}'
                            });
                        }
                        let after = visible(&[e.text.as_slice(), &shows].concat()).len();
                        if after > before || has_image(definition) {
                            e.text.push((':', base));
                        }
                        e.text.extend(shows);
                        e.html.push_str("</dd>");
                        e.text.push((' ', base));
                    }
                }
                e.html.push_str("</dl>");
            }
            Block::Rule => {
                e.html.push_str("<hr>");
                e.text.push((STARTED, base));
            }
            Block::Paragraph(nodes) => {
                e.html.push_str("<p>");
                write(nodes, base, false, &mut e.html, &mut e.text);
                e.html.push_str("</p>");
            }
            Block::Heading(level, nodes) => {
                e.html.push_str(&format!("<h{level}>"));
                let shown = Shown {
                    heading: true,
                    ..base
                };
                write(nodes, shown, false, &mut e.html, &mut e.text);
                e.html.push_str(&format!("</h{level}>"));
            }
            Block::Code(language, pieces) => write_code(language, pieces, base, e),
            Block::Table(header, rows) => write_table(*header, rows, base, e),
            Block::Hidden(attribute, nodes) => {
                e.html.push_str(if *attribute {
                    "<div hidden>"
                } else {
                    "<div style=\"display: none\">"
                });
                write(nodes, base, false, &mut e.html, &mut Vec::new());
                e.html.push_str("</div>");
            }
            Block::Details(summary, body) => {
                e.html.push_str("<details><summary>");
                let strong = Shown {
                    strong: true,
                    ..base
                };
                write(summary, strong, false, &mut e.html, &mut e.text);
                e.html.push_str("</summary><p>");
                e.text.push((' ', base));
                write(body, base, false, &mut e.html, &mut e.text);
                e.html.push_str("</p></details>");
            }
            Block::Quote(blocks) => {
                e.html.push_str("<blockquote>");
                let inner = Shown {
                    quote: base.quote + 1,
                    ..base
                };
                write_blocks(blocks, inner, e);
                e.html.push_str("</blockquote>");
            }
        }
        e.text.push((' ', base));
    }
}

/// Writes a code block: its HTML, its characters, and the code a renderer must read, which the
/// HTML parser starts after a first newline and the converter ends with one.
fn write_code(language: &Language, pieces: &[CodePiece], base: Shown, e: &mut Expected) {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    e.html
        .push_str(&format!("<pre><code class=\"language-{}\">", language.0));
    let mut code = String::new();
    for piece in pieces {
        match piece {
            CodePiece::Text(text) => {
                e.html.push_str(&escape(text));
                code.push_str(text);
            }
            CodePiece::Span(text) => {
                e.html
                    .push_str(&format!("<span class=\"k\">{}</span>", escape(text)));
                code.push_str(text);
            }
            CodePiece::Break => {
                e.html.push_str("<br>");
                code.push('\n');
            }
        }
    }
    e.html.push_str("</code></pre>");
    let code = code.replace("\r\n", "\n").replace('\r', "\n");
    // The parser drops a newline right after <pre>, but here <code> comes first.
    if code.trim().is_empty() {
        return;
    }
    let shown = Shown {
        code_block: true,
        ..base
    };
    e.text.push((STARTED, shown));
    e.text.extend(code.chars().map(|ch| (ch, shown)));
    let mut code = code;
    if !code.ends_with('\n') {
        code.push('\n');
    }
    e.code_blocks
        .push((language.1.unwrap_or_default().to_owned(), code));
}

/// Writes a data table (at least two columns, inline content only). Without a header row, an
/// empty one comes first.
fn write_table(header: bool, rows: &[Vec<Vec<Node>>], base: Shown, e: &mut Expected) {
    e.tables += 1;
    e.html.push_str("<table>");
    // Rows that show nothing are left out, a header among them; the rows after move up.
    let mut header_shown = header;
    let mut shown_rows = 0u32;
    for (r, row) in rows.iter().enumerate() {
        e.html.push_str("<tr>");
        let text_before = e.text.len();
        for (c, cell) in row.iter().enumerate() {
            let tag = if header && r == 0 { "th" } else { "td" };
            e.html.push_str(&format!("<{tag}>"));
            let row_index = shown_rows + u32::from(!header_shown);
            let shown = Shown {
                cell: Some((e.tables, row_index, u32::try_from(c).unwrap_or(0))),
                ..base
            };
            write(cell, shown, false, &mut e.html, &mut e.text);
            e.text.push((' ', base));
            e.html.push_str(&format!("</{tag}>"));
        }
        e.html.push_str("</tr>");
        let shows = e
            .text
            .get(text_before..)
            .is_some_and(|added| added.iter().any(|(ch, _)| !ch.is_ascii_whitespace()));
        if shows {
            shown_rows += 1;
        } else if r == 0 {
            header_shown = false;
        }
    }
    e.html.push_str("</table>");
}

/// Writes a list as HTML and its characters as shown.
fn write_list(list: &List, base: Shown, e: &mut Expected) {
    e.lists += 1;
    let shown = Shown {
        list: Some((e.lists, list.ordered)),
        ..base
    };
    match (list.ordered, list.start) {
        (true, Some(start)) => e.html.push_str(&format!("<ol start=\"{start}\">")),
        (true, None) => e.html.push_str("<ol>"),
        (false, _) => e.html.push_str("<ul>"),
    }
    for (nodes, nested) in &list.items {
        e.html.push_str("<li>");
        write(nodes, shown, false, &mut e.html, &mut e.text);
        e.text.push((' ', shown));
        if let Some(nested) = nested {
            write_list(nested, base, e);
        }
        e.html.push_str("</li>");
    }
    e.html
        .push_str(if list.ordered { "</ol>" } else { "</ul>" });
}

/// Whether nodes hold an image with a source, which shows even with no alt text. In code, an
/// image is its alt text.
fn has_image(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Image((_, url), ..) => url.is_some(),
        Node::Element(name, children) => *name != "code" && has_image(children),
        Node::Link(_, _, children) => has_image(children),
        _ => false,
    })
}

/// The characters with each list and table renumbered in the order its characters first
/// appear, so that those the renderer never sees (with nothing to show) do not count.
fn renumber_lists(text: &[(char, Shown)]) -> Vec<(char, Shown)> {
    let rank = |seen: &mut Vec<u32>, id: u32| {
        let at = match seen.iter().position(|&s| s == id) {
            Some(at) => at,
            None => {
                seen.push(id);
                seen.len() - 1
            }
        };
        u32::try_from(at).unwrap_or(u32::MAX)
    };
    let (mut lists, mut tables) = (Vec::new(), Vec::new());
    text.iter()
        .map(|&(ch, mut shown)| {
            if let Some((list, ordered)) = shown.list {
                shown.list = Some((rank(&mut lists, list), ordered));
            }
            if let Some((table, row, column)) = shown.cell {
                shown.cell = Some((rank(&mut tables, table), row, column));
            }
            (ch, shown)
        })
        .collect()
}

/// Writes nodes as HTML and their characters as shown; `in_a` says they are inside an `<a>`.
fn write(
    nodes: &[Node],
    shown: Shown,
    in_a: bool,
    html: &mut String,
    text: &mut Vec<(char, Shown)>,
) {
    for node in nodes {
        match node {
            // A link inside a link, or a fragment link in a heading (which is dropped when it
            // shows only symbols), is written as a span.
            Node::Link(href, _, children) if in_a || (shown.heading && href.0.starts_with('#')) => {
                write(
                    &[Node::Element("span", children.clone())],
                    shown,
                    in_a,
                    html,
                    text,
                );
            }
            Node::Link(href, title, children) => {
                let (attr, url) = *href;
                let title = *title;
                html.push_str(&format!("<a href=\"{attr}\""));
                if let Some((attr, _)) = title {
                    html.push_str(&format!(" title=\"{attr}\""));
                }
                html.push('>');
                let inner = Shown {
                    link: url.map(|url| (url, title.map_or("", |(_, title)| title))),
                    ..shown
                };
                write(children, inner, true, html, text);
                html.push_str("</a>");
            }
            Node::Autolink(href) if in_a => {
                write(
                    &[Node::Text(shows(*href).to_owned())],
                    shown,
                    in_a,
                    html,
                    text,
                );
            }
            Node::Autolink(href) => {
                let shows = shows(*href);
                html.push_str(&format!("<a href=\"{}\">{shows}</a>", href.0));
                let inner = Shown {
                    link: href.1.map(|url| (url, "")),
                    ..shown
                };
                text.extend(shows.chars().map(|ch| (ch, inner)));
            }
            Node::Image((src, url), alt, title) => {
                let escape = |value: &str| {
                    value
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('"', "&quot;")
                };
                html.push_str(&format!("<img src=\"{src}\" alt=\"{}\"", escape(alt)));
                if let Some((attr, _)) = title {
                    html.push_str(&format!(" title=\"{attr}\""));
                }
                html.push('>');
                // In code, and without a usable source, an image is its alt text.
                let inner = match url {
                    Some(url) if !shown.code => {
                        text.push((STARTED, shown));
                        Shown {
                            image: Some((url, title.map_or("", |(_, title)| title))),
                            ..shown
                        }
                    }
                    _ => shown,
                };
                text.extend(alt.chars().map(|ch| (ch, inner)));
            }
            Node::Media((media, name, url)) => {
                html.push_str(media);
                // Media is dropped in code, and is text in a link.
                if !shown.code {
                    let inner = Shown {
                        link: shown.link.or(Some((url, ""))),
                        ..shown
                    };
                    text.extend(name.chars().map(|ch| (ch, inner)));
                }
            }
            Node::Text(piece) => {
                html.push_str(
                    &piece
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;"),
                );
                text.extend(piece.chars().map(|ch| (ch, shown)));
            }
            Node::LineBreak => {
                html.push_str("<br>");
                text.push((' ', shown));
            }
            Node::WordBreak => html.push_str("<wbr>"),
            Node::Element(name, children) => {
                // Inside code, every element is plain text.
                let mut inner = shown;
                if !shown.code {
                    match *name {
                        "b" | "strong" => inner.strong = true,
                        "i" | "em" => inner.emphasis = true,
                        "s" | "del" => inner.strike = true,
                        "sub" => inner.sub = true,
                        "sup" => inner.sup = true,
                        _ => {}
                    }
                }
                inner.code |= *name == "code";
                html.push_str(&format!("<{name}>"));
                if *name == "q" {
                    text.push(('"', inner));
                }
                write(children, inner, in_a, html, text);
                if *name == "q" {
                    text.push(('"', inner));
                }
                html.push_str(&format!("</{name}>"));
            }
        }
    }
}

/// Marks where content without characters (a thematic break, an image) starts the document; it
/// is not shown. The text never has NUL, which becomes U+FFFD.
const STARTED: char = '\u{0}';

/// The characters that are not whitespace, from the first one that is not U+FEFF: the converter
/// drops U+FEFF until the document has content, as a renderer would drop one at the very start.
fn visible(text: &[(char, Shown)]) -> Vec<(char, Shown)> {
    let is_space = |ch: char| matches!(ch, '\t' | '\n' | '\u{c}' | '\r' | ' ');
    text.iter()
        .copied()
        .skip_while(|&(ch, _)| ch == '\u{feff}' || is_space(ch))
        .filter(|&(ch, _)| !is_space(ch) && ch != STARTED)
        .collect()
}

/// Whether the document has content: U+FEFF is kept from here on.
fn started(text: &[(char, Shown)]) -> bool {
    text.iter()
        .any(|&(ch, _)| ch == STARTED || (ch != '\u{feff}' && !ch.is_ascii_whitespace()))
}

/// What a CommonMark renderer shows for `markdown`: its characters, and the nodes that these
/// documents never call for.
fn read_back(markdown: &str) -> (Vec<(char, Shown)>, Vec<String>, Vec<CodeBlock>) {
    let arena = Arena::new();
    let mut options = comrak::Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    let root = parse_document(&arena, markdown, &options);
    let (mut text, mut unexpected) = (Vec::new(), Vec::new());
    let mut shown = Shown::default();
    let (mut lists, mut open) = (0, Vec::new());
    let mut code_blocks = Vec::new();
    let (mut tables, mut row, mut column) = (0u32, 0u32, 0u32);
    for edge in root.traverse() {
        let (node, entering) = match edge {
            NodeEdge::Start(node) => (node, true),
            NodeEdge::End(node) => (node, false),
        };
        match &node.data().value {
            NodeValue::Text(piece) if entering => text.extend(piece.chars().map(|ch| (ch, shown))),
            NodeValue::Code(code) if entering => {
                let code_shown = Shown {
                    code: true,
                    ..shown
                };
                text.extend(code.literal.chars().map(|ch| (ch, code_shown)));
            }
            NodeValue::Link(link) => {
                shown.link = entering.then(|| (known(&link.url), known(&link.title)));
                if link.title.is_empty() {
                    shown.link = shown.link.map(|(url, _)| (url, ""));
                }
            }
            NodeValue::Image(image) => {
                if entering {
                    text.push((STARTED, shown));
                }
                shown.image = entering.then(|| (known(&image.url), known(&image.title)));
                if image.title.is_empty() {
                    shown.image = shown.image.map(|(url, _)| (url, ""));
                }
            }
            NodeValue::Strong => shown.strong = entering,
            NodeValue::Emph => shown.emphasis = entering,
            NodeValue::Strikethrough => shown.strike = entering,
            NodeValue::Heading(_) => shown.heading = entering,
            NodeValue::HtmlInline(tag) if entering => match tag.as_str() {
                "<sub>" => shown.sub = true,
                "</sub>" => shown.sub = false,
                "<sup>" => shown.sup = true,
                "</sup>" => shown.sup = false,
                "<code>" => shown.code = true,
                "</code>" => shown.code = false,
                "<br>" => text.push((' ', shown)),
                other => unexpected.push(format!("HtmlInline({other:?})")),
            },
            NodeValue::List(list) => {
                if entering {
                    lists += 1;
                    open.push((lists, list.list_type == ListType::Ordered));
                } else {
                    open.pop();
                }
                shown.list = open.last().copied();
            }
            NodeValue::ThematicBreak => text.push((STARTED, shown)),
            NodeValue::Table(_) if entering => {
                tables += 1;
                row = 0;
            }
            NodeValue::TableRow(_) if !entering => {
                row += 1;
                column = 0;
            }
            NodeValue::TableCell => {
                shown.cell = entering.then_some((tables, row, column));
                if !entering {
                    column += 1;
                    text.push((' ', shown));
                }
            }
            NodeValue::BlockQuote => {
                shown.quote = if entering {
                    shown.quote + 1
                } else {
                    shown.quote - 1
                };
            }
            NodeValue::CodeBlock(block) if entering => {
                let code_shown = Shown {
                    code_block: true,
                    ..shown
                };
                text.push((STARTED, code_shown));
                text.extend(block.literal.chars().map(|ch| (ch, code_shown)));
                code_blocks.push((block.info.clone(), block.literal.clone()));
                if !block.fenced {
                    unexpected.push("an indented code block".to_owned());
                }
            }
            NodeValue::Paragraph | NodeValue::LineBreak | NodeValue::SoftBreak => {
                text.push((' ', shown));
            }
            NodeValue::Document
            | NodeValue::Table(_)
            | NodeValue::TableRow(_)
            | NodeValue::CodeBlock(_)
            | NodeValue::Item(_)
            | NodeValue::Text(_)
            | NodeValue::Code(_)
            | NodeValue::HtmlInline(_) => {}
            other if entering => unexpected.push(format!("{other:?}")),
            _ => {}
        }
    }
    (text, unexpected, code_blocks)
}

fn markdown(blocks: &[Block]) -> Result<String, TestCaseError> {
    let html = html_and_text(blocks).html;
    convert(&html, &Options::new().with_mode(Mode::Full).with_url(PAGE))
        .map(|conversion| conversion.into_markdown())
        .map_err(|err| TestCaseError::fail(err.to_string()))
}

/// The HTML a renderer makes of the converter's Markdown, with raw HTML kept.
fn render_html(markdown: &str) -> String {
    let mut options = comrak::Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.render.r#unsafe = true;
    comrak::markdown_to_html(markdown, &options)
}

proptest! {
    /// Converting the HTML a renderer makes of the Markdown gives Markdown that it shows the
    /// same way: every character with the same links, lists, cells and formatting (which may only
    /// be dropped), and the same code blocks. The Markdown itself may differ: the renderer
    /// percent-encodes `|` and `\\` in URLs, which the converter writes as they are, and spans may
    /// nest in another order or start on either side of a line break.
    #[test]
    fn the_rendered_markdown_converts_back_the_same(blocks in simple_document()) {
        let markdown = markdown(&blocks)?;
        let again = convert(&render_html(&markdown), &Options::new().with_mode(Mode::Full).with_url(PAGE))
            .map(|conversion| conversion.into_markdown())
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let (first, _, first_code) = read_back(&markdown);
        let (second, _, second_code) = read_back(&again);
        prop_assert_eq!(&second_code, &first_code, "Markdown: {:?} then {:?}", markdown, again);
        let shown = |text: &[(char, Shown)]| renumber_lists(&visible(text));
        let (first, second) = (shown(&first), shown(&second));
        prop_assert_eq!(first.len(), second.len(), "Markdown: {:?} then {:?}", markdown, again);
        for (&(ch, before), &(other, after)) in first.iter().zip(&second) {
            // As in `the_renderer_finds_no_formatting_the_html_lacks`, the emphasis check may drop
            // formatting it cannot prove safe where the renderer put other characters around it,
            // never add it.
            let plain = |shown: Shown| Shown { strong: false, emphasis: false, strike: false, ..shown };
            let fits = ch == other
                && (before.strong || !after.strong)
                && (before.emphasis || !after.emphasis)
                && (before.strike || !after.strike)
                && plain(before) == plain(after);
            prop_assert!(fits, "{:?} {:?} then {:?}, in Markdown {:?} then {:?}", ch, before, after, markdown, again);
        }
    }

    #[test]
    fn the_renderer_shows_the_text(blocks in document()) {
        let text = html_and_text(&blocks).text;
        let markdown = markdown(&blocks)?;
        let (shown, _, _) = read_back(&markdown);
        let chars = |text: &[(char, Shown)]| visible(text).into_iter().map(|(ch, _)| ch).collect::<String>();
        prop_assert_eq!(chars(&shown), chars(&text), "Markdown: {:?}", markdown);
    }

    #[test]
    fn the_renderer_finds_no_formatting_the_html_lacks(blocks in document()) {
        finds_no_formatting_the_html_lacks(&blocks)?;
    }
}

/// The renderer reads the Markdown with no formatting, code block or other node that the HTML
/// does not have.
fn finds_no_formatting_the_html_lacks(blocks: &[Block]) -> Result<(), TestCaseError> {
    let Expected {
        text, code_blocks, ..
    } = html_and_text(blocks);
    let markdown = markdown(blocks)?;
    let (shown, unexpected, read_code_blocks) = read_back(&markdown);
    prop_assert!(
        unexpected.is_empty(),
        "{:?} in Markdown {:?}",
        unexpected,
        markdown
    );
    // Code blocks keep their code exactly, whitespace included, and their info string.
    prop_assert_eq!(&read_code_blocks, &code_blocks, "Markdown: {:?}", markdown);
    let (meant, shown) = (
        renumber_lists(&visible(&text)),
        renumber_lists(&visible(&shown)),
    );
    prop_assert_eq!(meant.len(), shown.len(), "Markdown: {:?}", markdown);
    for (&(ch, meant), &(_, shown)) in meant.iter().zip(&shown) {
        // Strong emphasis, emphasis and strikethrough may be dropped where they cannot be
        // written, never added; the rest must match.
        let plain = |shown: Shown| Shown {
            strong: false,
            emphasis: false,
            strike: false,
            ..shown
        };
        let fits = (meant.strong || !shown.strong)
            && (meant.emphasis || !shown.emphasis)
            && (meant.strike || !shown.strike)
            && plain(meant) == plain(shown);
        prop_assert!(
            fits,
            "{:?} meant {:?}, shown {:?}, in Markdown {:?}",
            ch,
            meant,
            shown,
            markdown
        );
    }
    Ok(())
}

#[test]
fn a_line_break_in_a_cell_is_punctuation_to_the_emphasis_beside_it() {
    // In a table cell a line break is written `<br>`: the emphasis delimiters after it follow
    // a `>`, not the start of a line.
    let strong = |nodes: Vec<Node>| Node::Element("b", nodes);
    let backslash = || vec![Node::Text("\\".to_owned())];
    let url = "https://ex.com/p?q=1";
    let cell = vec![
        strong(vec![strong(backslash())]),
        Node::Element("i", vec![Node::Autolink((url, Some(url)))]),
        Node::Element("i", vec![Node::LineBreak, strong(backslash())]),
    ];
    let table = Block::Table(false, vec![vec![vec![], vec![]], vec![cell]]);
    finds_no_formatting_the_html_lacks(&[table]).expect("no formatting added");
}
