//! What each element is: the role that decides how it takes part in the conversion.

use crate::dom::{Dom, NodeId, NodeKind};
use crate::markdown::{Style, code, media, visibility};

use super::Builder;

/// How an element takes part in the conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// Produces nothing, together with its content.
    Dropped,
    /// Starts and ends blocks.
    Block,
    /// A heading of this level.
    Heading(u8),
    /// Contributes its content to the current block.
    Inline,
    /// Gives its content a style.
    Style(Style),
    /// A code span: its content is plain text.
    Code,
    /// Puts its content between two marks: quotation marks for `<q>`, parentheses for ruby
    /// text.
    Marked(&'static str, &'static str),
    /// Separates words without ending the block.
    Space,
    /// `<br>`: a hard line break.
    LineBreak,
    /// `<hr>`: a thematic break between blocks.
    ThematicBreak,
    /// `<a>`: a link, if it has a usable `href`.
    Link,
    /// `<img>`: an image, or its alt text.
    Image,
    /// `<video>`, `<audio>`, `<iframe>`, `<embed>`, `<object>`: a link to the source, if it
    /// has an `http(s)` one. Their content is fallback, never shown.
    Media,
    /// `<svg>`: its accessible name, as text.
    Svg,
    /// `<ul>`, `<menu>`, `<dir>`, or (ordered) `<ol>`.
    List(bool),
    /// `<li>`.
    Item,
    /// `<dl>`.
    Definitions,
    /// `<dt>`.
    Term,
    /// `<dd>`.
    Definition,
    /// `<pre>`, `<listing>`, `<xmp>`, `<plaintext>`: a code block.
    Pre,
    /// `<blockquote>`.
    Quote,
    /// `<table>`.
    Table,
    /// `<thead>`, `<tbody>`, `<tfoot>`.
    RowGroup,
    /// `<tr>`.
    Row,
    /// `<td>`, or (a header cell) `<th>`.
    Cell(bool),
    /// `<caption>`.
    Caption,
    /// In a data table's cell: a block, which only starts a new line (`<br>`).
    CellBreak,
    /// In a data table's cell: a list, whose items each start a new line; ordered (true) or not.
    CellList(bool),
    /// In a data table's cell: a list item, a new line starting with `- `, or with its number
    /// in an ordered list.
    CellItem,
    /// In a data table's cell: a cell of a table nested there, after the row's other cells on
    /// the same line, joined by `; `.
    CellJoin,
    /// `<summary>`: a bold paragraph.
    Summary,
    /// `<button>`: its text, but in `llm` mode only in headings.
    Button,
    /// `<textarea>`: `full`: a code block; `llm`: nothing.
    Textarea,
    /// A code block (or in `full` mode a text area) where a line is being written: in a code
    /// span, or in a data table's cell. One of one line is part of the line, as code; one of
    /// more lines keeps them (see `enter_inline_pre`).
    InlinePre,
    /// `<math>`: its TeX, its alternative text, or its text.
    Math,
}

impl Role {
    /// Whether the element starts and ends blocks of its own.
    pub(super) fn is_block(self) -> bool {
        matches!(
            self,
            Role::Block
                | Role::Heading(_)
                | Role::ThematicBreak
                | Role::List(_)
                | Role::Item
                | Role::Definitions
                | Role::Term
                | Role::Definition
                | Role::Pre
                | Role::Quote
                | Role::Table
                | Role::RowGroup
                | Role::Row
                | Role::Caption
                | Role::Summary
                | Role::Textarea
        )
    }
}

pub(super) fn role(dom: &Dom, id: NodeId) -> Role {
    if dom.node(id).hidden {
        return Role::Dropped;
    }
    let Some(element) = dom.element(id) else {
        return Role::Inline;
    };
    // Scripts and styles are code, in SVG and MathML too.
    if element.is_script_or_style() {
        return Role::Dropped;
    }
    let Some(name) = element.html_name() else {
        // SVG graphics show only through their accessible name; math through its TeX or
        // alternative text; the rest of foreign content keeps its text.
        return match &*element.local {
            "svg" => Role::Svg,
            "math" => Role::Math,
            _ => Role::Inline,
        };
    };
    match &**name {
        "noscript" if dom.node(id).shown => Role::Block,
        // Never shown, or shown elsewhere. `<rp>` is dropped because `<rt>` is written between
        // parentheses.
        "noscript" | "noembed" | "noframes" | "template" | "head" | "title" | "select"
        | "datalist" | "option" | "optgroup" | "canvas" | "rp" | "source" | "track" => {
            Role::Dropped
        }
        "h1" => Role::Heading(1),
        "h2" => Role::Heading(2),
        "h3" => Role::Heading(3),
        "h4" => Role::Heading(4),
        "h5" => Role::Heading(5),
        "h6" => Role::Heading(6),
        "html" | "body" | "main" | "article" | "section" | "div" | "header" | "footer" | "nav"
        | "aside" | "search" | "center" | "hgroup" | "form" | "fieldset" | "figure"
        | "figcaption" | "dialog" | "details" | "address" | "p" | "legend" => Role::Block,
        "table" => Role::Table,
        "thead" | "tbody" | "tfoot" => Role::RowGroup,
        "tr" => Role::Row,
        "caption" => Role::Caption,
        "colgroup" | "col" => Role::Dropped,
        "pre" | "listing" | "xmp" | "plaintext" => Role::Pre,
        "blockquote" => Role::Quote,
        // A code viewer's buttons ("Copy") are not content.
        "button" if code::is_by_code(dom, id) => Role::Dropped,
        "button" if dom.node(id).shown => Role::Summary,
        "button" => Role::Button,
        "textarea" => Role::Textarea,
        "summary" => Role::Summary,
        // Controls, graphics and plugin parameters show no text of their own.
        "input" | "map" | "area" | "param" => Role::Dropped,
        "ul" | "menu" | "dir" => Role::List(false),
        "ol" => Role::List(true),
        "li" => Role::Item,
        "dl" => Role::Definitions,
        "dt" => Role::Term,
        "dd" => Role::Definition,
        "strong" | "b" => Role::Style(Style::Strong),
        "em" | "i" | "cite" | "dfn" | "var" => Role::Style(Style::Emphasis),
        "s" | "strike" | "del" => Role::Style(Style::Strikethrough),
        "sub" => Role::Style(Style::Subscript),
        "sup" => Role::Style(Style::Superscript),
        "code" | "kbd" | "samp" | "tt" => Role::Code,
        "q" => Role::Marked("\"", "\""),
        "rt" => Role::Marked("(", ")"),
        "hr" => Role::ThematicBreak,
        "br" => Role::LineBreak,
        // Pygments puts line numbers in a table cell of their own.
        "td" | "th" if code::is_gutter(element) => Role::Dropped,
        "td" => Role::Cell(false),
        "th" => Role::Cell(true),
        "a" => Role::Link,
        "img" => Role::Image,
        // A frame, embed or video of at most 1 by 1 pixels shows nothing: a tracking frame.
        "video" | "iframe" | "embed" | "object" if media::is_tracking_pixel(element) => {
            Role::Dropped
        }
        "video" | "audio" | "iframe" | "embed" | "object" => Role::Media,
        // Everything else keeps its text, unstyled: `<u>`, `<ins>` and `<mark>` among others,
        // and `<wbr>`, which has no content and so adds nothing; a block when its own style
        // shows it as one, as a browser does.
        _ if visibility::displayed_as_block(element) && !in_inline_box(dom, id) => Role::Block,
        // A class rule of the page's style sheets says less: the element's parent may lay its
        // children out in a row (a flex or grid container). So it only stands apart from the
        // text around it, as one word from the next.
        _ if dom.node(id).block => Role::Space,
        _ => Role::Inline,
    }
}

/// The longest text a reference marker has, brackets included: `[12]`, `[note 3]`.
const MARKER_CHARS: usize = 10;

/// The most nodes the reference-marker check reads: a marker is a few nodes (a link, its
/// bracket spans and their text), so a larger subtree is no marker, and nested `<sup>`
/// elements do not each walk the same content again.
const MARKER_NODES: usize = 4 * MARKER_CHARS;

/// Whether the visible text of `root` is one or more bracketed reference markers and nothing
/// else, such as `[2]` or `[2][b]` (footnote and citation marks), each at most
/// [`MARKER_CHARS`] long, with commas or semicolons between them and page references after
/// them; or only such a separator or page reference.
pub(super) fn is_reference_marker(dom: &Dom, root: NodeId) -> bool {
    let mut text = String::new();
    let mut next = dom.next_in(root, root, true);
    let mut nodes = 0;
    while let Some(id) = next {
        nodes += 1;
        if nodes > MARKER_NODES {
            return false;
        }
        if let NodeKind::Text(piece) = &dom.node(id).kind {
            text.push_str(piece);
            if text.len() > 4 * MARKER_CHARS {
                return false;
            }
        }
        let descend = !matches!(role(dom, id), Role::Dropped);
        next = dom.next_in(root, id, descend);
    }
    // Separators between markers, even in a superscript of their own (`[19]`, `,`, `[20]`),
    // and a page reference after one, also on its own (`[262]`, `:91`).
    let text = text.trim();
    if is_page_reference(text) {
        return true;
    }
    let mut rest = text.trim_matches([',', ';']).trim();
    if rest.is_empty() {
        return !text.is_empty();
    }
    while !rest.is_empty() {
        let Some(end) = rest.find(']') else {
            return false;
        };
        let (marker, after) = rest.split_at(end + 1);
        let inside = marker.strip_prefix('[').and_then(|m| m.strip_suffix(']'));
        if inside.is_none_or(|inside| inside.trim().is_empty() || inside.contains('['))
            || marker.chars().count() > MARKER_CHARS
        {
            return false;
        }
        rest = after.trim_start();
        if rest.starts_with(':') {
            let end = rest.find('[').unwrap_or(rest.len());
            let (pages, after) = rest.split_at(end);
            if !is_page_reference(pages.trim()) {
                return false;
            }
            rest = after;
        }
        rest = rest.trim_start_matches([',', ';', ' ']).trim_start();
    }
    true
}

/// Whether `text` is a page reference after a marker: a colon and page numbers (`:91`,
/// `: 115–116`), at most [`MARKER_CHARS`] long.
fn is_page_reference(text: &str) -> bool {
    text.strip_prefix(':').is_some_and(|pages| {
        let pages = pages.trim();
        !pages.is_empty()
            && text.chars().count() <= MARKER_CHARS
            && pages
                .chars()
                .all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, '–' | '-' | ','))
    })
}

/// How many ancestors are looked at for an inline box around an element.
const INLINE_BOX_DEPTH: usize = 8;

/// Whether one of the nearest ancestors is an inline box (`display: inline-block` and the like
/// in its style): the blocks inside it stack within the line, as an accent over a letter does.
fn in_inline_box(dom: &Dom, id: NodeId) -> bool {
    let mut parent = dom.node(id).parent;
    for _ in 0..INLINE_BOX_DEPTH {
        let Some(ancestor) = parent else {
            return false;
        };
        if dom
            .element(ancestor)
            .is_some_and(visibility::displayed_inline_box)
        {
            return true;
        }
        parent = dom.node(ancestor).parent;
    }
    false
}

impl Builder {
    /// The role an element has where it stands, given what is open: a code block, a code span,
    /// a heading or term, a data table's cell, or a layout table. Each branch says what changes.
    pub(super) fn role_here(&self, role: Role) -> Role {
        if self.pre.is_some() {
            // In a code block everything is text. Blocks start new lines; graphics show nothing.
            match role {
                Role::Dropped | Role::Pre | Role::LineBreak => role,
                // A cell's code is HTML, and keeps its links.
                Role::Link if self.pre.as_ref().is_some_and(|pre| pre.links.is_some()) => role,
                Role::Image | Role::Media | Role::Svg => Role::Dropped,
                _ if role.is_block() => Role::Block,
                _ => Role::Inline,
            }
        } else if self.code.is_some() {
            // A code span is one line of text, but for a code block of more lines inside it.
            match role {
                Role::Dropped
                | Role::Code
                | Role::Marked(..)
                | Role::Link
                | Role::Image
                | Role::Svg => role,
                Role::Media => Role::Dropped,
                Role::Inline | Role::Style(_) => Role::Inline,
                // A heading is one line.
                Role::Pre if self.heading.is_none() && !self.term => Role::InlinePre,
                _ => Role::Space,
            }
        } else if self.heading.is_some() || self.term {
            // Headings and terms are one line.
            if role.is_block() || matches!(role, Role::LineBreak | Role::Cell(_)) {
                Role::Space
            } else {
                role
            }
        } else if self.cell.is_some() {
            // A data table's cell is one line; its blocks are separated by `<br>`. A code block of
            // more lines keeps them, and makes the table HTML.
            match role {
                Role::Item => Role::CellItem,
                Role::List(ordered) => Role::CellList(ordered),
                Role::Cell(_) => Role::CellJoin,
                // Written in the cell, or only breaking its line (see `enter_table`).
                Role::Table => Role::Table,
                Role::Pre | Role::Textarea => Role::InlinePre,
                Role::LineBreak if self.styles.link().is_some() => Role::Space,
                _ if role.is_block() || matches!(role, Role::Cell(_)) => Role::CellBreak,
                _ => role,
            }
        } else if !self.in_data_table()
            && matches!(
                role,
                Role::RowGroup | Role::Row | Role::Cell(_) | Role::Caption
            )
        {
            // In a layout table, and outside tables, rows and cells are blocks.
            Role::Block
        } else if role == Role::RowGroup {
            Role::Inline
        } else if role == Role::LineBreak && self.styles.link().is_some() {
            // Link text is one line.
            Role::Space
        } else {
            role
        }
    }
}
