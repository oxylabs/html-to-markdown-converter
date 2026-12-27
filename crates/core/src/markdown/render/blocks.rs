//! Blocks as Markdown: paragraphs, headings, quotes, lists, definition lists, code blocks and
//! tables.

use crate::markdown::emphasis::{self, Token};
use crate::markdown::table::{self, Table};
use crate::markdown::{Block, Definitions, Inline, List, Styles};

use super::inline::{Edges, Segment, push_inlines, push_segments, push_token};

/// The most columns that list markers and quote marks may indent a line. A level that would
/// indent further adds no indentation, so a crafted page cannot make every line hundreds of
/// columns wide; the real test pages indent at most 49.
const MAX_INDENT: usize = 64;

/// A list item's content or a quote, by where it is in the text written without prefixes.
struct Level {
    /// Where its content starts: after a list item's marker.
    start: usize,
    end: usize,
    quote: bool,
    /// How many columns it indents the lines after its first: 0 when it would indent past
    /// [`MAX_INDENT`].
    indent: usize,
}

/// The levels of a top-level block, recorded while its text is written without the prefixes
/// they give its lines. The prefixes are then put in in one pass, rather than each level
/// copying its content into its parent's with its own prefix.
#[derive(Default)]
struct Layout {
    levels: Vec<Level>,
    /// The levels open, with how many columns they indent together.
    open: Vec<(usize, usize)>,
}

impl Layout {
    /// Opens a level whose content starts at `start`, indenting by `width` columns.
    fn open(&mut self, start: usize, quote: bool, width: usize) -> usize {
        let outer = self.open.last().map_or(0, |&(_, indent)| indent);
        let indent = if outer + width <= MAX_INDENT {
            width
        } else {
            0
        };
        self.levels.push(Level {
            start,
            end: start,
            quote,
            indent,
        });
        let index = self.levels.len() - 1;
        self.open.push((index, outer + indent));
        index
    }

    fn close(&mut self, index: usize, end: usize) {
        if let Some(level) = self.levels.get_mut(index) {
            level.end = end;
        }
        self.open.pop();
    }

    /// Writes `text` to `out` with the prefixes of the levels: the lines after a level's first
    /// get its indentation, or its quote mark; the first line of a list item gets a space after
    /// the marker, and that of a quote its quote mark, when the line has content. A level's
    /// prefix sees the line as the levels inside it left it, as when each level prefixes its
    /// content: a quote mark makes an empty line one with content.
    fn apply(&self, text: &str, base: usize, out: &mut String) {
        let levels = &self.levels;
        let at = |level: &Level| level.start.saturating_sub(base);
        let end_of = |level: &Level| level.end.saturating_sub(base);
        let mut next = 0;
        let mut stack: Vec<&Level> = Vec::new();
        let mut line_start = 0;
        let mut mark_after: Vec<bool> = Vec::new();
        let mut prefixes: Vec<(bool, usize, bool)> = Vec::new();
        loop {
            let line_end = text
                .get(line_start..)
                .and_then(|rest| rest.find('\n'))
                .map_or(text.len(), |offset| line_start + offset);
            while stack.last().is_some_and(|level| end_of(level) < line_start) {
                stack.pop();
            }
            // The levels that start on this line, and for each whether a quote mark follows
            // it on the line.
            let starting = levels
                .get(next..)
                .unwrap_or_default()
                .iter()
                .take_while(|level| at(level) <= line_end)
                .count();
            let starting_levels = levels.get(next..next + starting).unwrap_or_default();
            mark_after.clear();
            mark_after.resize(starting, false);
            let mut seen = false;
            for (index, level) in starting_levels.iter().enumerate().rev() {
                if let Some(slot) = mark_after.get_mut(index) {
                    *slot = seen;
                }
                seen |= level.quote && level.indent > 0;
            }
            let line = text.get(line_start..line_end).unwrap_or_default();
            if !stack.is_empty() {
                let mut filled = !line.is_empty() || seen;
                prefixes.clear();
                for level in stack.iter().rev() {
                    prefixes.push((level.quote, level.indent, filled));
                    filled |= level.quote && level.indent > 0;
                }
                for &(quote, indent, filled) in prefixes.iter().rev() {
                    match (quote, indent, filled) {
                        (_, 0, _) => {}
                        (true, _, true) => out.push_str("> "),
                        (true, _, false) => out.push('>'),
                        (false, indent, true) => out.extend(std::iter::repeat_n(' ', indent)),
                        (false, _, false) => {}
                    }
                }
            }
            let mut copied = line_start;
            for (index, level) in starting_levels.iter().enumerate() {
                let start = at(level).min(line_end);
                out.push_str(text.get(copied..start).unwrap_or_default());
                copied = start;
                let rest_filled = start < line_end || mark_after.get(index) == Some(&true);
                match (level.quote, level.indent) {
                    (true, 0) => {}
                    (true, _) => out.push_str(if rest_filled { "> " } else { ">" }),
                    (false, _) if rest_filled => out.push(' '),
                    (false, _) => {}
                }
                while stack.last().is_some_and(|open| end_of(open) < start) {
                    stack.pop();
                }
                stack.push(level);
            }
            next += starting;
            out.push_str(text.get(copied..line_end).unwrap_or_default());
            if line_end >= text.len() {
                break;
            }
            out.push('\n');
            line_start = line_end + 1;
        }
    }
}

/// Writes blocks separated by `separator`, with no newline after the last.
fn push_blocks(out: &mut String, blocks: &[Block], separator: &str, layout: &mut Layout) {
    let mut previous: Option<(bool, char)> = None;
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            out.push_str(separator);
        }
        previous = write_block(out, block, previous, layout);
    }
}

/// Writes one top-level block. A list right after a list of the same kind (`previous`) takes
/// the other marker, so that renderers do not join the two; returns the block's kind and marker
/// when it is a list.
pub(super) fn push_block(
    out: &mut String,
    block: &Block,
    previous: Option<(bool, char)>,
) -> Option<(bool, char)> {
    let start = out.len();
    let mut layout = Layout::default();
    let list = write_block(out, block, previous, &mut layout);
    if !layout.levels.is_empty() {
        let text = out.split_off(start);
        out.reserve(text.len());
        layout.apply(&text, start, out);
    }
    list
}

/// Writes one block without the prefixes of its levels, which `layout` records.
fn write_block(
    out: &mut String,
    block: &Block,
    previous: Option<(bool, char)>,
    layout: &mut Layout,
) -> Option<(bool, char)> {
    let mut list = None;
    match block {
        Block::Paragraph(items) => {
            push_inlines(out, items, false);
        }
        Block::Heading(level, items) => {
            for _ in 0..*level {
                out.push('#');
            }
            out.push(' ');
            push_inlines(out, items, true);
        }
        Block::ThematicBreak => out.push_str("---"),
        Block::List(items) => {
            let ordered = items.ordered();
            let marker = match (ordered, previous) {
                (false, Some((false, '-'))) => '*',
                (false, _) => '-',
                (true, Some((true, '.'))) => ')',
                (true, _) => '.',
            };
            push_list(out, items, marker, layout);
            list = Some((ordered, marker));
        }
        Block::Definitions(group) => push_definitions(out, group, layout),
        Block::Code(info, code) => {
            push_code_block(out, info.as_deref(), code);
        }
        Block::Table(data) if data.html => {
            table::push_html(out, data);
        }
        Block::Table(data) => {
            push_pipe_table(out, data);
        }
        Block::Quote(blocks) => {
            let level = layout.open(out.len(), true, 2);
            push_blocks(out, blocks, "\n\n", layout);
            layout.close(level, out.len());
        }
    }
    list
}

/// Writes a pipe table: a header row (empty when the table has none), a delimiter row, then
/// the other rows, every row as wide as the widest.
fn push_pipe_table(out: &mut String, table: &Table) {
    let columns = table
        .rows
        .iter()
        .map(|row| row.cells.len())
        .max()
        .unwrap_or(0);
    let (header, body) = match table.rows.split_first() {
        Some((first, rest)) if table.has_header() => (Some(first), rest),
        _ => (None, table.rows.as_slice()),
    };
    let push_row = |out: &mut String, cells: &[table::Cell]| {
        out.push('|');
        for column in 0..columns {
            out.push(' ');
            if let Some(cell) = cells.get(column) {
                push_cell(out, &cell.content);
            }
            out.push_str(" |");
        }
    };
    push_row(out, header.map_or(&[][..], |row| row.cells.as_slice()));
    out.push_str("\n|");
    // Alignment comes from the header, or else the first row.
    let aligned = header.or(table.rows.first());
    for column in 0..columns {
        let align = aligned
            .and_then(|row| row.cells.get(column))
            .map(|cell| cell.align)
            .unwrap_or_default();
        out.push(' ');
        out.push_str(table::delimiter(align));
        out.push_str(" |");
    }
    for row in body {
        out.push('\n');
        push_row(out, &row.cells);
    }
}

/// Whether code in these items has a backslash right before a `|`.
pub(super) fn has_escaped_pipe(items: &[Inline]) -> bool {
    items
        .iter()
        .any(|item| matches!(item, Inline::Code(code, _) if code.contains("\\|")))
}

/// Writes a cell's content on one line, hard breaks as `<br>`. Every `|` gets a backslash, in
/// code spans and destinations too: table parsers split cells before inline parsing, then drop
/// the backslash. They take `\\|` for an escaped backslash and a cell boundary, so code with a
/// backslash before a `|` is written as escaped text in `<code>` tags.
fn push_cell(out: &mut String, items: &[Inline]) {
    let code_as_html = has_escaped_pipe(items);
    let mut line: Vec<Segment<'_>> = Vec::with_capacity(items.len());
    let mut add = |token: Token| {
        if let Token::Item(index) = token
            && let Some(Inline::HardBreak) = items.get(index)
        {
            line.push(Segment::Mark("<br>"));
        } else {
            push_token(&mut line, items, token, code_as_html);
        }
    };
    // Most cells have no styles, and need no layout.
    if items.iter().all(|item| item.styles() == Styles::default()) {
        (0..items.len()).map(Token::Item).for_each(&mut add);
    } else {
        emphasis::layout(items, [Some(' '), Some(' ')], true)
            .into_iter()
            .for_each(&mut add);
    }
    let edges = Edges {
        before: Some(' '),
        after: Some(' '),
        line_start: None,
        paragraph_start: false,
        heading: false,
        in_link: false,
        in_cell: true,
    };
    let start = out.len();
    push_segments(out, &line, &edges);
    if out.get(start..).is_some_and(|cell| cell.contains('|')) {
        let cell = out.split_off(start);
        out.push_str(&cell.replace('|', "\\|"));
    }
}

/// Writes a fenced code block. The fence is a run of backticks longer than any in the code, and
/// at least three; the code ends with a newline.
fn push_code_block(out: &mut String, info: Option<&str>, code: &str) {
    let longest = code.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let fence = longest.max(2) + 1;
    out.extend(std::iter::repeat_n('`', fence));
    out.push_str(info.unwrap_or_default());
    out.push('\n');
    out.push_str(code);
    out.extend(std::iter::repeat_n('`', fence));
}

/// Writes a list. Each item's first line starts with its marker, and its other lines are
/// indented by the marker's width; blank lines stay empty.
fn push_list(out: &mut String, list: &List, marker: char, layout: &mut Layout) {
    let separator = if list.loose { "\n\n" } else { "\n" };
    for (index, item) in list.items.iter().enumerate() {
        if index > 0 {
            out.push_str(separator);
        }
        let marker_start = out.len();
        if let Some(number) = item.number {
            out.push_str(&number.to_string());
        }
        out.push(marker);
        let width = out.len() - marker_start + 1;
        let content = out.len();
        let level = layout.open(content, false, width);
        if let (Some(done), Some(Block::Paragraph(_))) = (item.task, item.blocks.first()) {
            out.push_str(if done { "[x] " } else { "[ ] " });
        }
        push_blocks(out, &item.blocks, separator, layout);
        // A thematic break that starts a bullet item would be read as a break with the bullet.
        if marker == '-' && matches!(item.blocks.first(), Some(Block::ThematicBreak)) {
            out.replace_range(content..content + 3, "***");
        }
        layout.close(level, out.len());
    }
}

/// Writes a definition group: each term on a line, then each definition, its first paragraph
/// on a line after `: ` and its other blocks as blocks of their own.
fn push_definitions(out: &mut String, group: &Definitions, layout: &mut Layout) {
    let mut separator = "";
    for term in &group.terms {
        out.push_str(separator);
        push_inlines(out, term, false);
        separator = "\n";
    }
    for definition in &group.definitions {
        out.push_str(separator);
        let rest = match definition.split_first() {
            Some((Block::Paragraph(items), rest)) => {
                out.push_str(": ");
                push_inlines(out, items, false);
                rest
            }
            _ => {
                out.push(':');
                definition.as_slice()
            }
        };
        separator = "\n";
        if !rest.is_empty() {
            out.push_str("\n\n");
            push_blocks(out, rest, "\n\n", layout);
            // What follows must not continue the last block.
            separator = "\n\n";
        }
    }
}
