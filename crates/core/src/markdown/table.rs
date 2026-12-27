//! Data tables: pipe tables, and for tables with merged cells, tables inside or code of several
//! lines in a cell, cleaned HTML.

use std::fmt::Write as _;
use std::ops::Range;

use super::link::percent_encode;
use super::{Inline, Style};

/// The part of a table a row is in. Rows are written head first and foot last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Section {
    Head,
    Body,
    Foot,
}

/// How a column is aligned (`full` mode only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Align {
    #[default]
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub(crate) header: bool,
    pub(crate) colspan: u32,
    pub(crate) rowspan: u32,
    pub(crate) align: Align,
    /// One line of inline content; hard breaks stand for `<br>`. In an HTML table, a code block of
    /// more lines stands on lines of its own, as a `<pre>`.
    pub(crate) content: Vec<Inline>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) section: Section,
    /// The row group it is in (a `<thead>`, `<tbody>` or `<tfoot>`, or the table), by node
    /// index: `rowspan="0"` spans to the end of that group.
    pub(crate) group: usize,
    pub(crate) cells: Vec<Cell>,
}

/// A data table, its rows in the order they are written. At least one cell has content.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Table {
    /// It has merged cells, tables inside, code of several lines in a cell or rows of very
    /// different lengths, and is written as cleaned HTML.
    pub(crate) html: bool,
    /// The caption of a table written inside another's cell, in its `<caption>`; others have
    /// theirs written before them.
    pub(crate) caption: Vec<Inline>,
    pub(crate) rows: Vec<Row>,
}

impl Table {
    /// Whether the first row is the header: it is in the head, or its cells are `<th>`, but for
    /// empty ones (the corner above row headers).
    pub(crate) fn has_header(&self) -> bool {
        self.rows.first().is_some_and(|row| {
            row.section == Section::Head
                || (row.cells.iter().any(|cell| cell.header)
                    && row
                        .cells
                        .iter()
                        .all(|cell| cell.header || cell.content.is_empty()))
        })
    }
}

/// The delimiter of a pipe-table column.
pub(super) fn delimiter(align: Align) -> &'static str {
    match align {
        Align::None => "---",
        Align::Left => ":---",
        Align::Center => ":---:",
        Align::Right => "---:",
    }
}

/// Writes cleaned HTML: `<table>`, `<thead>`, `<tbody>`, `<tr>`, `<th>` and `<td>`, `colspan`
/// and `rowspan` above 1, one row per line and no blank line, so a renderer reads it as one HTML
/// block. Foot rows go last in the body.
pub(super) fn push_html(out: &mut String, table: &Table) {
    push_html_rows(out, table, table.rows.len());
}

/// [`push_html`] with only the first `rows` rows as they are written, head rows first: a table
/// cut to fit the token budget. In a cut table a cell spans no row past the last one kept.
pub(crate) fn push_html_rows(out: &mut String, table: &Table, rows: usize) {
    let cut = rows < table.rows.len();
    out.push_str("<table>");
    if !table.caption.is_empty() {
        out.push_str("\n<caption>");
        push_html_inline(out, &table.caption);
        out.push_str("</caption>");
    }
    let (head, body): (Vec<&Row>, Vec<&Row>) = table
        .rows
        .iter()
        .partition(|row| row.section == Section::Head);
    let mut left = rows;
    for (rows, tag) in [(head, "thead"), (body, "tbody")] {
        let rows = rows.get(..left.min(rows.len())).unwrap_or_default();
        left -= rows.len();
        if rows.is_empty() {
            continue;
        }
        let _ = write!(out, "\n<{tag}>");
        for (index, row) in rows.iter().enumerate() {
            let rows_from_here = u32::try_from(rows.len() - index).unwrap_or(u32::MAX);
            out.push_str("\n<tr>");
            for cell in &row.cells {
                let tag = if cell.header { "th" } else { "td" };
                out.push('<');
                out.push_str(tag);
                if cell.colspan > 1 {
                    let _ = write!(out, " colspan=\"{}\"", cell.colspan);
                }
                // `rowspan="0"` is already the number of rows left in its group: the table's
                // close replaced it.
                let rowspan = if cut {
                    cell.rowspan.min(rows_from_here)
                } else {
                    cell.rowspan
                };
                if rowspan > 1 {
                    let _ = write!(out, " rowspan=\"{rowspan}\"");
                }
                out.push('>');
                push_html_inline(out, &cell.content);
                let _ = write!(out, "</{tag}>");
            }
            out.push_str("</tr>");
        }
        let _ = write!(out, "\n</{tag}>");
    }
    out.push_str("\n</table>");
}

/// A table as cleaned HTML, to be written inside a cell of another table.
pub(crate) fn html(table: &Table) -> String {
    let mut out = String::new();
    push_html(&mut out, table);
    out
}

/// A code block in a cell of an HTML table: `<pre><code>`, its language as a class
/// `language-X`, its links (by where their text is in `code`) as `<a href>`, and in a link when
/// one is around it. A blank line would end the HTML block the table is in, so the newline
/// before each line of nothing but spaces and tabs is written `&#10;`.
pub(crate) fn pre_html(
    code: &str,
    info: Option<&str>,
    links: &[(Range<usize>, String)],
    around: Option<&str>,
) -> String {
    let mut out = String::new();
    let open_link = |out: &mut String, destination: &str| {
        out.push_str("<a href=\"");
        push_escaped(out, &percent_encode(destination), true);
        out.push_str("\">");
    };
    if let Some(destination) = around {
        open_link(&mut out, destination);
    }
    out.push_str("<pre><code");
    if let Some(info) = info {
        out.push_str(" class=\"language-");
        push_escaped(&mut out, info, true);
        out.push('"');
    }
    out.push('>');
    let mut links = links
        .iter()
        .filter(|(range, _)| range.start < code.len())
        .peekable();
    // Where the open link's text ends.
    let mut open: Option<usize> = None;
    for (at, ch) in code.char_indices() {
        if open == Some(at) {
            out.push_str("</a>");
            open = None;
        }
        if open.is_none()
            && let Some((range, destination)) = links.next_if(|(range, _)| range.start == at)
        {
            open_link(&mut out, destination);
            open = Some(range.end);
        }
        if ch == '\n' {
            let next = code.get(at + 1..).unwrap_or_default();
            let line = next.split('\n').next().unwrap_or_default();
            let blank = line.chars().all(|ch| matches!(ch, ' ' | '\t'));
            out.push_str(if blank { "&#10;" } else { "\n" });
        } else {
            push_escaped(&mut out, ch.encode_utf8(&mut [0; 4]), false);
        }
    }
    if open.is_some() {
        out.push_str("</a>");
    }
    out.push_str("</code></pre>");
    if around.is_some() {
        out.push_str("</a>");
    }
    out
}

/// Writes inline content as HTML: escaped text, `<code>`, `<a href>`, `<img>`, `<br>`, and
/// `<strong>`, `<em>`, `<del>`, `<sub>` and `<sup>` around each piece that has the style.
fn push_html_inline(out: &mut String, items: &[Inline]) {
    for item in items {
        let styles = item.styles();
        let tags: Vec<&str> = Style::ALL
            .into_iter()
            .filter(|&style| styles.contains(style))
            .map(|style| match style {
                Style::Strong => "strong",
                Style::Emphasis => "em",
                Style::Strikethrough => "del",
                Style::Subscript => "sub",
                Style::Superscript => "sup",
            })
            .collect();
        for tag in &tags {
            let _ = write!(out, "<{tag}>");
        }
        match item {
            Inline::Text(text, _) => push_escaped(out, text, false),
            Inline::Code(code, _) => {
                out.push_str("<code>");
                push_escaped(out, code, false);
                out.push_str("</code>");
            }
            Inline::Link(link, _) => {
                out.push_str("<a href=\"");
                push_escaped(out, &percent_encode(&link.destination), true);
                out.push_str("\">");
                push_html_inline(out, &link.content);
                out.push_str("</a>");
            }
            Inline::Image(image, _) => {
                out.push_str("<img src=\"");
                push_escaped(out, &percent_encode(&image.source), true);
                out.push_str("\" alt=\"");
                push_escaped(out, &image.alt, true);
                out.push_str("\">");
            }
            Inline::HardBreak => out.push_str("<br>"),
            Inline::Html(html) => out.push_str(html),
        }
        for tag in tags.iter().rev() {
            let _ = write!(out, "</{tag}>");
        }
    }
}

/// Writes text with `&`, `<` and `>` as character references, and `"` too in an attribute.
fn push_escaped(out: &mut String, text: &str, attribute: bool) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}
