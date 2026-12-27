//! Lists, definition lists and blockquotes while they are built: a stack of open containers
//! that finished blocks go into.

use super::render::{Count, Output};
use super::{Block, Cell, Definitions, List, ListItem, Row, Section, Table};

/// How deeply lists, definition lists and blockquotes nest. Deeper ones are flattened into the
/// deepest.
pub(super) const MAX_NESTING: usize = 32;

/// CommonMark's largest list item number.
const MAX_NUMBER: i64 = 999_999_999;

/// An open container.
enum Frame {
    List(OpenList),
    Item(OpenItem),
    /// A definition list: its blocks so far, and whether the last one is a group that terms and
    /// definitions still join.
    Definitions {
        blocks: Vec<Block>,
        open: bool,
    },
    /// A definition: its blocks so far.
    Definition(Vec<Block>),
    /// A blockquote: its blocks so far.
    Quote(Vec<Block>),
    /// A data table: the blocks to write before it (its caption, text the parser moved out of
    /// it), and its rows so far.
    Table {
        html: bool,
        before: Vec<Block>,
        rows: Vec<Row>,
    },
}

struct OpenList {
    ordered: bool,
    reversed: bool,
    start: Option<i64>,
    /// Made for `<li>` elements outside any list.
    implied: bool,
    items: Vec<OpenItem>,
}

#[derive(Default)]
struct OpenItem {
    /// The `value` attribute.
    value: Option<i64>,
    task: Option<bool>,
    blocks: Vec<Block>,
    /// Opened again to hold a list that stood directly in its list.
    reopened: bool,
}

/// The document's Markdown so far, and the containers still open.
#[derive(Default)]
pub(super) struct Containers {
    /// Top-level blocks are written as soon as they are finished.
    root: Output,
    frames: Vec<Frame>,
}

impl Containers {
    /// Adds a finished block to the innermost container. In a list, outside any item, it joins
    /// the last item, or starts one; in a definition list, outside terms and definitions, it
    /// stands on its own.
    pub(super) fn push(&mut self, block: Block) {
        match self.frames.last_mut() {
            None => self.root.push(&block),
            Some(Frame::Item(item)) => item.blocks.push(block),
            Some(Frame::Definition(blocks) | Frame::Quote(blocks)) => blocks.push(block),
            Some(Frame::List(list)) => match list.items.last_mut() {
                Some(item) => item.blocks.push(block),
                None => list.items.push(OpenItem {
                    blocks: vec![block],
                    ..OpenItem::default()
                }),
            },
            Some(Frame::Definitions { blocks, open }) => {
                blocks.push(block);
                *open = false;
            }
            Some(Frame::Table { before, .. }) => before.push(block),
        }
    }

    /// Opens a data table; `html` when it is to be written as cleaned HTML.
    pub(super) fn open_table(&mut self, html: bool) {
        self.frames.push(Frame::Table {
            html,
            before: Vec::new(),
            rows: Vec::new(),
        });
    }

    pub(super) fn in_table(&self) -> bool {
        matches!(self.frames.last(), Some(Frame::Table { .. }))
    }

    /// Starts a row of the open table.
    pub(super) fn open_row(&mut self, section: Section, group: usize) {
        if let Some(Frame::Table { rows, .. }) = self.frames.last_mut() {
            rows.push(Row {
                section,
                group,
                cells: Vec::new(),
            });
        }
    }

    /// Adds a cell to the last row of the open table.
    pub(super) fn push_cell(&mut self, cell: Cell) {
        if let Some(Frame::Table { rows, .. }) = self.frames.last_mut() {
            match rows.last_mut() {
                Some(row) => row.cells.push(cell),
                None => rows.push(Row {
                    section: Section::Body,
                    group: usize::MAX,
                    cells: vec![cell],
                }),
            }
        }
    }

    /// Closes the open table: its blocks before it, then the table, unless it has no content.
    /// Returns whether it was kept as cleaned HTML.
    pub(super) fn close_table(&mut self) -> bool {
        let Some((before, table)) = self.finish_table() else {
            return false;
        };
        before.into_iter().for_each(|block| self.push(block));
        let Some(table) = table else {
            return false;
        };
        let html = table.html;
        self.push(Block::Table(table));
        html
    }

    /// Closes the open table, to be written inside a cell of the table around it: the text of
    /// its blocks before it (a caption), and the table, unless it has no content. The caption
    /// goes in the table's `<caption>`, or stays as text when there is no table.
    pub(super) fn take_table(&mut self) -> (Vec<super::Inline>, Option<Table>) {
        let Some((before, table)) = self.finish_table() else {
            return (Vec::new(), None);
        };
        let mut caption = Vec::new();
        for block in &before {
            block_text(block, &mut caption);
        }
        match table {
            Some(mut table) => {
                table.caption = caption;
                (Vec::new(), Some(table))
            }
            None => (caption, None),
        }
    }

    /// Makes the open table cleaned HTML: it holds a table.
    pub(super) fn require_html(&mut self) {
        if let Some(Frame::Table { html, .. }) = self.frames.last_mut() {
            *html = true;
        }
    }

    /// Pops the open table: its blocks before it, and the table, head rows first and foot rows
    /// last, or `None` when it has no content.
    fn finish_table(&mut self) -> Option<(Vec<Block>, Option<Table>)> {
        if !self.in_table() {
            return None;
        }
        let Some(Frame::Table {
            html,
            before,
            mut rows,
        }) = self.frames.pop()
        else {
            return None;
        };
        rows.retain(|row| !row.cells.is_empty());
        resolve_rowspan_zero(&mut rows);
        if !rows
            .iter()
            .any(|row| row.cells.iter().any(|cell| !cell.content.is_empty()))
        {
            return Some((before, None));
        }
        split_empty_spans(&mut rows);
        // Merged cells only show in HTML; so does a table whose rows a pipe table would pad
        // with far more empty cells than it has.
        let html =
            html || rows.iter().any(|row| {
                row.cells
                    .iter()
                    .any(|cell| cell.colspan != 1 || cell.rowspan != 1)
            }) || needs_much_padding(&rows);
        rows.sort_by_key(|row| row.section);
        Some((
            before,
            Some(Table {
                html,
                caption: Vec::new(),
                rows,
            }),
        ))
    }

    /// How many lists, definition lists and blockquotes are open.
    pub(super) fn nesting(&self) -> usize {
        self.frames
            .iter()
            .filter(|frame| {
                matches!(
                    frame,
                    Frame::List(_) | Frame::Definitions { .. } | Frame::Quote(_)
                )
            })
            .count()
    }

    pub(super) fn open_quote(&mut self) {
        self.frames.push(Frame::Quote(Vec::new()));
    }

    /// Closes the innermost blockquote; an empty one is dropped.
    pub(super) fn close_quote(&mut self) {
        if !matches!(self.frames.last(), Some(Frame::Quote(_))) {
            return;
        }
        if let Some(Frame::Quote(blocks)) = self.frames.pop()
            && !blocks.is_empty()
        {
            self.push(Block::Quote(blocks));
        }
    }

    pub(super) fn in_list(&self) -> bool {
        matches!(self.frames.last(), Some(Frame::List(_)))
    }

    pub(super) fn in_implied_list(&self) -> bool {
        matches!(self.frames.last(), Some(Frame::List(list)) if list.implied)
    }

    pub(super) fn in_definitions(&self) -> bool {
        matches!(self.frames.last(), Some(Frame::Definitions { .. }))
    }

    /// Opens a list. One that stands directly in a list nests under its last item, or else
    /// under a new one.
    pub(super) fn open_list(&mut self, ordered: bool, reversed: bool, start: Option<i64>) {
        if let Some(Frame::List(list)) = self.frames.last_mut() {
            let mut item = list.items.pop().unwrap_or_default();
            item.reopened = true;
            self.frames.push(Frame::Item(item));
        }
        self.frames.push(Frame::List(OpenList {
            ordered,
            reversed,
            start,
            implied: false,
            items: Vec::new(),
        }));
    }

    /// Closes the innermost list. Returns whether it had a number CommonMark cannot write, which
    /// made it unordered.
    pub(super) fn close_list(&mut self) -> bool {
        if !self.in_list() {
            return false;
        }
        let Some(Frame::List(list)) = self.frames.pop() else {
            return false;
        };
        let (block, out_of_range) = finish_list(list);
        if let Some(block) = block {
            self.push(block);
        }
        if matches!(self.frames.last(), Some(Frame::Item(item)) if item.reopened) {
            self.close_item();
        }
        out_of_range
    }

    /// Opens a list item, in an implied unordered list when no list is open.
    pub(super) fn open_item(&mut self, value: Option<i64>, task: Option<bool>) {
        if !self.in_list() {
            self.frames.push(Frame::List(OpenList {
                ordered: false,
                reversed: false,
                start: None,
                implied: true,
                items: Vec::new(),
            }));
        }
        self.frames.push(Frame::Item(OpenItem {
            value,
            task,
            ..OpenItem::default()
        }));
    }

    pub(super) fn close_item(&mut self) {
        if !matches!(self.frames.last(), Some(Frame::Item(_))) {
            return;
        }
        if let Some(Frame::Item(item)) = self.frames.pop() {
            match self.frames.last_mut() {
                Some(Frame::List(list)) => list.items.push(item),
                _ => item.blocks.into_iter().for_each(|block| self.push(block)),
            }
        }
    }

    pub(super) fn open_definitions(&mut self) {
        self.frames.push(Frame::Definitions {
            blocks: Vec::new(),
            open: false,
        });
    }

    /// Closes the innermost definition list; its blocks join the container around it.
    pub(super) fn close_definitions(&mut self) {
        if !self.in_definitions() {
            return;
        }
        if let Some(Frame::Definitions { blocks, .. }) = self.frames.pop() {
            blocks.into_iter().for_each(|block| self.push(block));
        }
    }

    /// Adds a term to the open definition list: to the group being built, unless it already
    /// has definitions.
    pub(super) fn push_term(&mut self, term: Vec<super::Inline>) {
        if let Some(Frame::Definitions { blocks, open }) = self.frames.last_mut() {
            match blocks.last_mut() {
                Some(Block::Definitions(group)) if *open && group.definitions.is_empty() => {
                    group.terms.push(term);
                }
                _ => {
                    blocks.push(Block::Definitions(Definitions {
                        terms: vec![term],
                        definitions: Vec::new(),
                    }));
                    *open = true;
                }
            }
        }
    }

    pub(super) fn open_definition(&mut self) {
        self.frames.push(Frame::Definition(Vec::new()));
    }

    /// Closes a definition; an empty one is dropped.
    pub(super) fn close_definition(&mut self) {
        if !matches!(self.frames.last(), Some(Frame::Definition(_))) {
            return;
        }
        let Some(Frame::Definition(definition)) = self.frames.pop() else {
            return;
        };
        if definition.is_empty() {
            return;
        }
        if let Some(Frame::Definitions { blocks, open }) = self.frames.last_mut() {
            match blocks.last_mut() {
                Some(Block::Definitions(group)) if *open => group.definitions.push(definition),
                _ => {
                    blocks.push(Block::Definitions(Definitions {
                        terms: Vec::new(),
                        definitions: vec![definition],
                    }));
                    *open = true;
                }
            }
        }
    }

    /// Containers whose finished top-level blocks go to `root`.
    pub(super) fn new(root: Output) -> Containers {
        Containers {
            root,
            frames: Vec::new(),
        }
    }

    /// Closes every open container and returns the Markdown, its token count (`llm` mode), and
    /// how many ordered lists were written unordered because a number was out of range.
    pub(super) fn finish(mut self) -> (String, Option<Count>, u64) {
        let mut out_of_range = 0;
        while let Some(frame) = self.frames.last() {
            match frame {
                Frame::List(_) => out_of_range += u64::from(self.close_list()),
                Frame::Item(_) => self.close_item(),
                Frame::Definitions { .. } => self.close_definitions(),
                Frame::Definition(_) => self.close_definition(),
                Frame::Quote(_) => self.close_quote(),
                Frame::Table { .. } => {
                    self.close_table();
                }
            }
        }
        let (markdown, count) = self.root.finish();
        (markdown, count, out_of_range)
    }
}

/// The finished list, or none when it has no items left; and whether a number was out of
/// CommonMark's range, which makes it unordered.
fn finish_list(list: OpenList) -> (Option<Block>, bool) {
    let items: Vec<OpenItem> = list
        .items
        .into_iter()
        .filter(|item| !item.blocks.is_empty())
        .collect();
    if items.is_empty() {
        return (None, false);
    }
    let mut numbers = Vec::with_capacity(items.len());
    if list.ordered {
        let count = i64::try_from(items.len()).unwrap_or(i64::MAX);
        let step = if list.reversed { -1 } else { 1 };
        let mut next = list.start.unwrap_or(if list.reversed { count } else { 1 });
        for item in &items {
            if let Some(value) = item.value {
                next = value;
            }
            numbers.push(next);
            next = next.saturating_add(step);
        }
    }
    let out_of_range = numbers
        .iter()
        .any(|number| !(0..=MAX_NUMBER).contains(number));
    let ordered = list.ordered && !out_of_range;
    // One block, or a paragraph and the list nested under it, keep a list tight. The nested
    // list then follows the paragraph's last line, and only a bullet list or one that starts at
    // 1 can interrupt a paragraph in CommonMark.
    let loose = items.iter().any(|item| match item.blocks.as_slice() {
        [_] => false,
        [Block::Paragraph(_), Block::List(nested)] => nested
            .items
            .first()
            .is_some_and(|first| first.number.is_some_and(|n| n != 1)),
        _ => true,
    });

    let items = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| ListItem {
            number: numbers
                .get(index)
                .filter(|_| ordered)
                .and_then(|&number| u64::try_from(number).ok()),
            task: item.task,
            blocks: item.blocks,
        })
        .collect();
    (Some(Block::List(List { loose, items })), out_of_range)
}

/// The most empty cells a pipe table may add to make its rows as wide as the widest. Above
/// this, and above the table's own cell count, the table is written as HTML. It is far above
/// the most measured on real pages.
const MAX_PADDING: u64 = 10_000;

/// Whether a pipe table of these rows would add more than [`MAX_PADDING`] empty cells, and
/// more than its own cells: a table with one wide row and many short ones would make output
/// that grows as the product of the two.
fn needs_much_padding(rows: &[Row]) -> bool {
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let width = count(rows.iter().map(|row| row.cells.len()).max().unwrap_or(0));
    let cells = rows
        .iter()
        .map(|row| count(row.cells.len()))
        .fold(0u64, u64::saturating_add);
    let padding = width
        .saturating_mul(count(rows.len()))
        .saturating_sub(cells);
    padding > MAX_PADDING && padding > cells
}

/// Splits each empty one-row cell that spans columns into that many empty cells, unless that
/// would add more than three times the table's cells plus 64, so spans cannot multiply the
/// table's size. Then drops rows of empty cells that no span crosses: spacing with no data,
/// which would otherwise keep the table HTML or stretch it.
fn split_empty_spans(rows: &mut Vec<Row>) {
    let cells: usize = rows.iter().map(|row| row.cells.len()).sum();
    let added: usize = rows
        .iter()
        .flat_map(|row| &row.cells)
        .filter(|cell| cell.content.is_empty() && cell.rowspan == 1)
        .map(|cell| {
            usize::try_from(cell.colspan)
                .unwrap_or(usize::MAX)
                .saturating_sub(1)
        })
        .fold(0, usize::saturating_add);
    if added <= cells.saturating_mul(3).saturating_add(64) {
        for row in rows.iter_mut() {
            if !row
                .cells
                .iter()
                .any(|cell| cell.content.is_empty() && cell.rowspan == 1 && cell.colspan > 1)
            {
                continue;
            }
            let mut split = Vec::with_capacity(row.cells.len());
            for cell in row.cells.drain(..) {
                if cell.content.is_empty() && cell.rowspan == 1 && cell.colspan > 1 {
                    for _ in 0..cell.colspan {
                        split.push(Cell {
                            colspan: 1,
                            content: Vec::new(),
                            ..cell
                        });
                    }
                } else {
                    split.push(cell);
                }
            }
            row.cells = split;
        }
    }
    // An empty row goes, unless a cell above spans into it or one of its cells spans rows:
    // either way the cells around it would move.
    let mut reach = 0usize;
    let mut index = 0usize;
    rows.retain(|row| {
        let covered = reach > index;
        for cell in &row.cells {
            let end = match cell.rowspan {
                0 => usize::MAX,
                span => index.saturating_add(usize::try_from(span).unwrap_or(usize::MAX)),
            };
            reach = reach.max(end);
        }
        index += 1;
        covered
            || row.cells.iter().any(|cell| cell.rowspan != 1)
            || row.cells.iter().any(|cell| !cell.content.is_empty())
    });
}

/// Turns `rowspan="0"` into the number of rows from the cell's row to the end of its row group,
/// before the rows of all groups are written together.
fn resolve_rowspan_zero(rows: &mut [Row]) {
    let mut left = 0u32;
    let mut next_group = None;
    for row in rows.iter_mut().rev() {
        left = if next_group == Some(row.group) {
            left.saturating_add(1)
        } else {
            1
        };
        next_group = Some(row.group);
        for cell in &mut row.cells {
            if cell.rowspan == 0 {
                cell.rowspan = left;
            }
        }
    }
}

/// Appends a block's text to `out` as one line of inline content, its lines and blocks
/// separated by line breaks: a caption written in a table's `<caption>`.
fn block_text(block: &Block, out: &mut Vec<super::Inline>) {
    let line = |items: &[super::Inline], out: &mut Vec<super::Inline>| {
        if !items.is_empty() {
            if !out.is_empty() {
                out.push(super::Inline::HardBreak);
            }
            out.extend(items.iter().cloned());
        }
    };
    let mut stack = vec![block];
    while let Some(block) = stack.pop() {
        match block {
            Block::Paragraph(items) | Block::Heading(_, items) => line(items, out),
            // Code of more lines keeps them in a `<pre>`, as in a cell.
            Block::Code(info, code) => {
                let code = code.trim_end();
                let item = if code.contains('\n') {
                    super::Inline::Html(super::table::pre_html(code, info.as_deref(), &[], None))
                } else {
                    super::Inline::Code(code.to_owned(), Default::default())
                };
                line(&[item], out);
            }
            Block::Quote(blocks) => stack.extend(blocks.iter().rev()),
            Block::List(list) => {
                stack.extend(
                    list.items
                        .iter()
                        .rev()
                        .flat_map(|item| item.blocks.iter().rev()),
                );
            }
            Block::Definitions(definitions) => {
                for term in &definitions.terms {
                    line(term, out);
                }
                stack.extend(definitions.definitions.iter().flatten().rev());
            }
            Block::Table(table) => line(&[super::Inline::Html(super::table::html(table))], out),
            Block::ThematicBreak => {}
        }
    }
}

/// An integer as browsers read `start` and `value`: leading whitespace, an optional sign and
/// digits; anything after them is ignored. Too large a number saturates.
pub(super) fn parse_integer(value: &str) -> Option<i64> {
    let value = value.trim_start_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    let (negative, digits) = match value.as_bytes().first() {
        Some(b'-') => (true, value.get(1..)?),
        Some(b'+') => (false, value.get(1..)?),
        _ => (false, value),
    };
    let digits = digits
        .get(..digits.bytes().take_while(u8::is_ascii_digit).count())
        .filter(|digits| !digits.is_empty())?;
    let number = digits.parse::<i64>().unwrap_or(i64::MAX);
    Some(if negative { -number } else { number })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_are_read_as_browsers_read_them() {
        assert_eq!(parse_integer(" +5x"), Some(5));
        assert_eq!(parse_integer("-3"), Some(-3));
        assert_eq!(parse_integer("abc"), None);
        assert_eq!(parse_integer("-"), None);
        assert_eq!(parse_integer("99999999999999999999"), Some(i64::MAX));
    }
}
