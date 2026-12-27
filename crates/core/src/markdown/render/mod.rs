//! Renders the Markdown blocks into text, each top-level block as soon as it is finished, within
//! the token budget in `llm` mode.

mod blocks;
mod inline;

use crate::tokens;

use super::table::Section;
use super::{Block, Table};
use blocks::push_block;

/// The document's Markdown, written one top-level block at a time as each is finished, so the
/// blocks already written are not kept. With a token budget it also counts tokens, and stops
/// after the last whole block that fits (inside the first block if it alone is too long; with
/// the first whole items of a list or rows of a table that does not fit).
#[derive(Default)]
pub(crate) struct Output {
    markdown: String,
    /// What goes before the first block: the metadata header, or nothing.
    header: String,
    /// Whether a block was written: the next one comes after a blank line.
    started: bool,
    /// Whether a block was given, written or not: the whole output has content.
    content: bool,
    /// The kind and marker of the last block, when it is a list.
    previous: Option<(bool, char)>,
    count: Option<Count>,
    /// The header was left out to fit the budget (over it alone, or with the whole first block
    /// after it): the output is cut, though the blocks after it are still written as they fit.
    header_dropped: bool,
}

/// Token counting, in thousandths of a token (see `crate::tokens`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Count {
    /// The budget, if any.
    limit: Option<u64>,
    /// What the written Markdown holds so far.
    kept: u64,
    /// What the whole Markdown holds, cut or not.
    total: u64,
    /// The budget cut the Markdown.
    pub(crate) truncated: bool,
}

impl Count {
    /// The token count the whole Markdown would have had.
    pub(crate) fn total_tokens(self) -> u64 {
        tokens::tokens(self.total)
    }
}

impl Output {
    /// An output that starts with `header` (when it has content) and, with `max_tokens`, counts
    /// tokens to keep to that budget.
    pub(crate) fn new(header: String, max_tokens: Option<u64>) -> Output {
        let mut output = Output {
            header,
            ..Output::default()
        };
        if let Some(max) = max_tokens {
            let limit = Some(max.saturating_mul(1000));
            let header_units = tokens::units(&output.header);
            // A header that alone is over the budget goes first, and the output is cut.
            let dropped = limit.is_some_and(|limit| header_units + FINAL_NEWLINE > limit);
            if dropped {
                output.header.clear();
            }
            output.header_dropped = dropped;
            output.count = Some(Count {
                limit,
                kept: if dropped { 0 } else { header_units },
                total: header_units,
                truncated: false,
            });
        }
        output
    }

    /// Writes a finished top-level block if it fits the token budget. From the first block that
    /// does not fit on, nothing more is written; a first block is cut to fit, a later list or
    /// table keeps its first whole items or rows. A table written as HTML is cut only between
    /// rows, first or later.
    pub(crate) fn push(&mut self, block: &Block) {
        // The whole output has a blank line before every block after the first, written or not.
        let earlier = std::mem::replace(&mut self.content, true);
        let Some(count) = &mut self.count else {
            if self.started {
                self.markdown.push_str("\n\n");
            }
            self.started = true;
            self.previous = push_block(&mut self.markdown, block, self.previous);
            return;
        };
        let separator = if self.started { SEPARATOR } else { 0 };
        let mut piece = String::new();
        let previous = push_block(&mut piece, block, self.previous);
        let mut piece_units = tokens::units(&piece);
        count.total += if earlier { SEPARATOR } else { 0 } + piece_units;
        if count.truncated {
            return;
        }
        let room = count
            .limit
            .map(|limit| limit.saturating_sub(count.kept + separator + FINAL_NEWLINE));
        let html_table = match block {
            Block::Table(table) if table.html => Some(table),
            _ => None,
        };
        if let Some(mut room) = room.filter(|&room| piece_units > room) {
            if self.started {
                count.truncated = true;
                // A later block goes whole, but for the items or rows of a list or a table.
                let table = matches!(block, Block::Table(_)) && piece.starts_with('|');
                if let Some(html) = html_table {
                    piece = fit_html_table(html, room);
                } else if table || matches!(block, Block::List(_)) {
                    piece = fit_items(&piece, room, table);
                } else {
                    return;
                }
            } else {
                // The header stays only with the whole first block after it: content comes
                // first, and a larger budget never gives less of it. Without the header, the
                // blocks after a first block that fits are written as they fit.
                if !self.header.is_empty() {
                    count.kept = count.kept.saturating_sub(tokens::units(&self.header));
                    self.header.clear();
                    self.header_dropped = true;
                    room = count.limit.map_or(u64::MAX, |limit| {
                        limit.saturating_sub(count.kept + FINAL_NEWLINE)
                    });
                }
                if piece_units > room {
                    count.truncated = true;
                    let table = matches!(block, Block::Table(_)) && piece.starts_with('|');
                    piece = match html_table {
                        Some(html) => fit_html_table(html, room),
                        // A list keeps its first whole items, or else a cut first item.
                        None if matches!(block, Block::List(_)) => {
                            let items = fit_items(&piece, room, false);
                            if items.is_empty() {
                                fit(&piece, room, false)
                            } else {
                                items
                            }
                        }
                        None => fit(&piece, room, table),
                    };
                }
            }
            if piece.is_empty() {
                return;
            }
            piece_units = tokens::units(&piece);
        }
        if self.started {
            self.markdown.push_str("\n\n");
        }
        count.kept += separator + piece_units;
        self.markdown.push_str(&piece);
        self.started = true;
        self.previous = previous;
    }

    /// The header and the blocks, separated by one blank line. It ends with exactly one `\n`,
    /// or is empty when there is no content (the header alone is no content). Also returns the
    /// token count, when tokens were counted.
    pub(crate) fn finish(self) -> (String, Option<Count>) {
        let Output {
            mut markdown,
            header,
            started,
            content,
            mut count,
            header_dropped,
            ..
        } = self;
        if let Some(count) = &mut count {
            count.truncated |= header_dropped;
        }
        if !started {
            // Nothing written; a budget too small for any of it still says it cut the output,
            // and the whole output, with its final newline, is the size it would have had. With
            // no content at all, the whole output is empty too: nothing was cut.
            let count = count.map(|count| Count {
                truncated: count.truncated && content,
                total: if content {
                    count.total + FINAL_NEWLINE
                } else {
                    0
                },
                ..Count::default()
            });
            return (String::new(), count);
        }
        markdown.push('\n');
        markdown.insert_str(0, &header);
        if let Some(count) = &mut count {
            count.kept += FINAL_NEWLINE;
            count.total += FINAL_NEWLINE;
        }
        (markdown, count)
    }
}

/// The token units of the blank line between blocks, and of the final newline.
const SEPARATOR: u64 = 2 * tokens::SPACE_UNITS;
const FINAL_NEWLINE: u64 = tokens::SPACE_UNITS;

/// The longest start of a rendered block that fits in `room` token units and stays valid
/// Markdown; `table` says that it is a pipe table. A block of several lines is cut after a whole
/// line: a fenced code block is closed again, and a table keeps its header and delimiter rows and
/// a row of data, or goes; a code block or table inside a list item or a quote is kept whole or
/// left out. A block of one line, or the first line when no whole line fits, is cut before a
/// space, or after a Han or kana character or its punctuation, outside links, autolinks, HTML
/// tags and code spans. Emphasis, strikethrough, subscript and superscript the cut leaves open
/// are closed after it, within the room. Empty when nothing fits.
fn fit(piece: &str, room: u64, table: bool) -> String {
    if piece.contains('\n') {
        fit_lines(piece, room, table)
    } else {
        fit_line(piece, room)
    }
}

/// The start of a rendered list or pipe table that fits in `room` token units: its first whole
/// items (a line at the margin starts an item; the lines after it, indented or blank, belong to
/// it), or the header and delimiter rows of a table and its first whole rows. Empty when not
/// one item or row fits.
fn fit_items(piece: &str, room: u64, table: bool) -> String {
    // Where each whole item or row ends, and the units used up to there.
    let mut ends: Vec<(usize, u64)> = Vec::new();
    let (mut used, mut offset) = (0u64, 0usize);
    // The end of the last line with text, and the units used up to it.
    let (mut content_end, mut content_used) = (0usize, 0u64);
    for (index, line) in piece.split('\n').enumerate() {
        let starts = if table {
            index >= 3
        } else {
            index > 0 && line.chars().next().is_some_and(|c| !c.is_whitespace())
        };
        if starts {
            if content_used > room {
                break;
            }
            ends.push((content_end, content_used));
        }
        used += tokens::units(line) + if index > 0 { FINAL_NEWLINE } else { 0 };
        offset += line.len() + 1;
        if !line.trim().is_empty() {
            content_end = offset - 1;
            content_used = used;
        }
    }
    // The units of lines add up to about the whole; check the kept part itself.
    while let Some(&(end, _)) = ends.last() {
        let kept = piece.get(..end).unwrap_or_default();
        if tokens::units(kept) <= room {
            return kept.to_owned();
        }
        ends.pop();
    }
    String::new()
}

/// The start of a table written as HTML that fits in `room` token units: its first whole rows,
/// and the tags closed. Empty when not one row of data fits after the header rows, as a table
/// in Markdown needs one.
fn fit_html_table(table: &Table, room: u64) -> String {
    let written = |rows: usize| {
        let mut out = String::new();
        crate::markdown::table::push_html_rows(&mut out, table, rows);
        out
    };
    // More rows never take fewer units: the most that fit is found by halving.
    let (mut fits, mut over) = (0, table.rows.len() + 1);
    while over - fits > 1 {
        let middle = fits + (over - fits) / 2;
        if tokens::units(&written(middle)) <= room {
            fits = middle;
        } else {
            over = middle;
        }
    }
    // The rows of the head, written first, or else the first rows of header cells.
    let head = table
        .rows
        .iter()
        .filter(|row| row.section == Section::Head)
        .count();
    let header_rows = if head == 0 {
        table
            .rows
            .iter()
            .take_while(|row| {
                row.cells.iter().any(|cell| cell.header)
                    && row
                        .cells
                        .iter()
                        .all(|cell| cell.header || cell.content.is_empty())
            })
            .count()
    } else {
        head
    };
    if fits == 0 || fits <= header_rows {
        String::new()
    } else {
        written(fits)
    }
}

/// The opening fence of a fenced code block: the backticks or tildes that start its first line.
fn opening_fence(piece: &str) -> Option<String> {
    piece
        .lines()
        .next()
        .filter(|line| line.starts_with("```") || line.starts_with("~~~"))
        .map(|line| {
            line.chars()
                .take_while(|&c| c == '`' || c == '~')
                .collect::<String>()
        })
}

/// [`fit`] for a block of several lines: whole lines, the fence closed again, a table with at
/// least its header and delimiter rows and a row of data, a code block or table inside a list
/// item or a quote whole, the marks left open closed, no blank line last; the first line cut
/// between words when no whole line fits and it starts none of those.
fn fit_lines(piece: &str, room: u64, is_table: bool) -> String {
    let fence = opening_fence(piece);
    let closing = fence
        .as_ref()
        .map_or(0, |fence| tokens::units(fence) + FINAL_NEWLINE);
    let lines: Vec<&str> = piece.lines().collect();
    // A code block or a table is all the block, cut by its own rules; other blocks may hold
    // them, kept whole.
    let (points, plain_start) = if fence.is_some() || is_table {
        (vec![true; lines.len()], true)
    } else {
        cut_points(&lines)
    };
    let mut kept = String::new();
    let mut used = closing;
    // Where each kept line after which a cut may fall ends, and the units used up to there.
    let mut ends = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let cost = tokens::units(line) + if index > 0 { FINAL_NEWLINE } else { 0 };
        if used + cost > room {
            break;
        }
        if index > 0 {
            kept.push('\n');
        }
        kept.push_str(line);
        used += cost;
        if points.get(index) == Some(&true) {
            ends.push((kept.len(), used));
        }
    }
    kept.truncate(ends.last().map_or(0, |&(end, _)| end));
    let kept_lines = kept.lines().count();
    if (is_table && kept_lines < 3) || (fence.is_some() && kept_lines < 2) {
        return String::new();
    }
    // Not even the first line fits: it is cut between words, as a one-line block is, unless it
    // starts something that is kept whole.
    if kept.is_empty() {
        if !plain_start {
            return String::new();
        }
        return fit_line(lines.first().copied().unwrap_or_default(), room);
    }
    if let Some(fence) = fence {
        kept.push('\n');
        kept.push_str(&fence);
    } else if !is_table && kept.len() < piece.len() {
        loop {
            // The cut line's hard break has nothing after it: at the end of a block a
            // renderer would show its backslash.
            let backslashes = kept.bytes().rev().take_while(|&b| b == b'\\').count();
            if backslashes % 2 == 1 {
                kept.pop();
            }
            let closers = Open::of(&kept).closers();
            let last_line = kept.rsplit('\n').next().unwrap_or_default();
            let extra = extra_units(last_line, &closers);
            let used = ends.last().map_or(0, |&(_, used)| used);
            if used + extra <= room {
                kept.push_str(&closers);
                break;
            }
            // Not room to close them: one line less, or the first line cut between words.
            ends.pop();
            match ends.last() {
                Some(&(end, _)) => kept.truncate(end),
                None if plain_start => {
                    return fit_line(lines.first().copied().unwrap_or_default(), room);
                }
                None => return String::new(),
            }
        }
    }
    if only_markers(&kept) {
        return String::new();
    }
    kept
}

/// For each line of a block that is neither a code block nor a table, whether a cut may fall
/// after it: not on a blank line, nor inside a code block, a table written as HTML or a pipe
/// table that a list item or a quote holds. Also whether the first line starts none of those.
fn cut_points(lines: &[&str]) -> (Vec<bool>, bool) {
    let mut points = Vec::with_capacity(lines.len());
    // The fence of the code block open: its character and length.
    let mut fence: Option<(char, usize)> = None;
    let mut tables = 0usize;
    let mut plain_start = true;
    for (index, line) in lines.iter().enumerate() {
        if let Some((mark, len)) = fence {
            // A code line is code, whatever it starts with: only its quote marks and indent
            // come before a closing fence.
            let content = line.trim_start_matches([' ', '\t', '>']);
            let run = content.chars().take_while(|&c| c == mark).count();
            if run >= len
                && content
                    .get(run..)
                    .is_some_and(|rest| rest.trim().is_empty())
            {
                fence = None;
            }
        } else {
            let content = inner(line);
            let run = |mark: char| content.chars().take_while(|&c| c == mark).count();
            let opening = ['`', '~']
                .into_iter()
                .map(|mark| (mark, run(mark)))
                .find(|&(_, len)| len >= 3);
            if opening.is_some() {
                fence = opening;
            } else {
                tables += content.matches("<table").count();
                tables = tables.saturating_sub(content.matches("</table>").count());
            }
            let pipe = content.starts_with('|');
            if index == 0 {
                plain_start = fence.is_none() && tables == 0 && !pipe;
            }
        }
        let pipe_goes_on = inner(line).starts_with('|')
            && lines
                .get(index + 1)
                .is_some_and(|next| inner(next).starts_with('|'));
        points.push(fence.is_none() && tables == 0 && !pipe_goes_on && !line.trim().is_empty());
    }
    (points, plain_start)
}

/// A line without the quote marks, list markers and indent before its content.
fn inner(line: &str) -> &str {
    let mut rest = line;
    loop {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        if let Some(after) = trimmed.strip_prefix('>') {
            rest = after;
            continue;
        }
        let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
        let marker = if trimmed.starts_with(['-', '*', '+']) {
            1
        } else if (1..10).contains(&digits)
            && matches!(trimmed.as_bytes().get(digits), Some(b'.' | b')'))
        {
            digits + 1
        } else {
            0
        };
        match trimmed.get(marker..) {
            Some(after) if marker > 0 && after.starts_with(' ') => rest = after,
            _ => return trimmed,
        }
    }
}

/// Whether `line`, the start of a line kept by a cut, reads as a block its text was not: a
/// thematic break (`---`), alone or in a list item or a quote, or an ATX heading whose last
/// word is now a closing sequence (`# Title ##`).
fn makes_other_block(line: &str) -> bool {
    let thematic = |text: &str| {
        let marks: Vec<char> = text.chars().filter(|c| !matches!(c, ' ' | '\t')).collect();
        marks.len() >= 3
            && matches!(marks.first(), Some('-' | '*' | '_'))
            && marks.iter().all(|&c| Some(&c) == marks.first())
    };
    let heading = line.bytes().take_while(|&b| b == b'#').count();
    let closing = (1..=6).contains(&heading)
        && line.as_bytes().get(heading) == Some(&b' ')
        && line
            .trim_end()
            .rsplit_once(' ')
            .is_some_and(|(_, last)| !last.is_empty() && last.bytes().all(|b| b == b'#'));
    thematic(line) || thematic(inner(line)) || closing
}

/// [`fit`] for a block of one line: the words before a space, or the text up to a Han or kana
/// character or its punctuation, outside links and code spans, with the marks left open closed.
fn fit_line(piece: &str, room: u64) -> String {
    // Cut before a space, or after a character of a script written without spaces, where links
    // and code spans are closed. The estimates of the pieces between such cuts add up.
    let mut open = Open::default();
    let (mut used, mut segment_start) = (0u64, 0usize);
    let (mut best, mut best_closers) = (0usize, String::new());
    for (index, c) in piece.char_indices() {
        open.step(piece, index, c);
        let (cut, next) = if c == ' ' {
            (index, index + 1)
        } else if tokens::breaks_after(c) {
            (index + c.len_utf8(), index + c.len_utf8())
        } else {
            continue;
        };
        let segment = piece.get(segment_start..cut).unwrap_or_default();
        used += tokens::units(segment);
        if used > room {
            break;
        }
        if open.closed() {
            let closers = open.closers();
            // Marks closed right after a space would not close; nor may the cut make a block.
            let space_last = c != ' ' && c.is_whitespace() && !closers.is_empty();
            if used + extra_units(segment, &closers) <= room
                && !space_last
                && !makes_other_block(piece.get(..cut).unwrap_or_default())
            {
                best = cut;
                best_closers = closers;
            }
        }
        if c == ' ' {
            used += tokens::SPACE_UNITS;
        }
        segment_start = next;
    }
    let kept = piece.get(..best).unwrap_or_default();
    if only_markers(kept) {
        return String::new();
    }
    let mut kept = kept.to_owned();
    kept.push_str(&best_closers);
    kept
}

/// The units that writing `closers` right after `word` adds.
fn extra_units(word: &str, closers: &str) -> u64 {
    if closers.is_empty() {
        return 0;
    }
    tokens::units(&format!("{word}{closers}")).saturating_sub(tokens::units(word))
}

/// The most marks a start of a line may leave open; the renderer nests each style once.
const MAX_OPEN_MARKS: usize = 16;

/// What a start of a rendered line leaves open, read as the renderer writes it: runs of `*` and
/// `~~` outside code spans, links, autolinks and HTML tags (a link's text closes its own), and
/// `<sub>` and `<sup>`; and whether it ends inside a code span, a link, an autolink or a tag,
/// where no cut may fall. An unescaped `<` with no space, `<` or line break before the next `>`
/// starts an autolink or a tag (text escapes a `<` that would), read whole. Text escapes every
/// `[` and backtick it holds, so an unescaped `[` starts a link's text (or an image's, or a task
/// box) and a run of backticks a code span, which only a run of the same length closes; a link's
/// address follows its text's `]` right away, in parentheses that nest, or in angle brackets,
/// then maybe a title in quotation marks.
#[derive(Default)]
struct Open {
    marks: Vec<Mark>,
    /// Link or image texts open: an image may be inside a link's.
    brackets: u32,
    within: Within,
    /// The character before closed a link's text, so a `(` starts its address.
    after_text: bool,
    /// The character before was a backslash that escapes this one.
    escaped: bool,
    /// The end of the run or tag just read; its other characters are passed over.
    skip_to: usize,
    /// More marks open than the renderer writes: what it read is not closed.
    lost: bool,
    /// Where the last character read starts.
    at: usize,
    /// The end of the autolink or tag last read.
    tag_end: usize,
}

/// Where in a line the reader is, apart from link texts.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Within {
    #[default]
    Text,
    /// A code span, opened by a run of this many backticks.
    Code(usize),
    /// A link's or image's address.
    Address {
        /// Parentheses open in it.
        parens: u32,
        /// Written in angle brackets, not closed yet.
        angle: bool,
        title: Title,
    },
}

/// The title after an address.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Title {
    None,
    /// The space before it was read.
    Before,
    Open,
    Closed,
}

enum Mark {
    /// A run of `*` or `~`: its character, how many are still open, its length, and whether it
    /// could close too.
    Run {
        mark: char,
        open: usize,
        length: usize,
        both: bool,
    },
    Tag(&'static str),
}

/// The length of the autolink or HTML tag that starts `rest` (at its `<`), with its `>`: no
/// space, `<` or line break comes before the `>`.
fn angle_len(rest: &str) -> Option<usize> {
    let inside = rest.strip_prefix('<')?;
    let end = inside.find(['>', ' ', '<', '\n', '\t'])?;
    (end > 0 && inside.as_bytes().get(end) == Some(&b'>')).then_some(end + 2)
}

impl Open {
    /// What all of `text` leaves open.
    fn of(text: &str) -> Open {
        let mut open = Open::default();
        for (index, c) in text.char_indices() {
            open.step(text, index, c);
        }
        open
    }

    /// Whether what was read is outside code spans, links, autolinks and tags, where a cut may
    /// fall.
    fn closed(&self) -> bool {
        self.within == Within::Text && self.brackets == 0 && self.at + 1 >= self.tag_end
    }

    /// Reads the character `c` at `index` of `line`.
    fn step(&mut self, line: &str, index: usize, c: char) {
        self.at = index;
        if index < self.skip_to {
            return;
        }
        let escaped = std::mem::take(&mut self.escaped);
        let after_text = std::mem::take(&mut self.after_text);
        let rest = line.get(index..).unwrap_or_default();
        let run = |of: u8| rest.bytes().take_while(|&b| b == of).count();
        match &mut self.within {
            // No escapes in code: only a run of backticks as long as the opening one closes it.
            Within::Code(len) => {
                if c == '`' {
                    let ticks = run(b'`');
                    self.skip_to = index + ticks;
                    if ticks == *len {
                        self.within = Within::Text;
                    }
                }
                return;
            }
            Within::Address {
                parens,
                angle,
                title,
            } => {
                if escaped {
                    return;
                }
                match (c, *title) {
                    ('\\', _) => self.escaped = true,
                    ('"', Title::Before) => *title = Title::Open,
                    ('"', Title::Open) => *title = Title::Closed,
                    (_, Title::Open) => {}
                    ('>', _) if *angle => *angle = false,
                    (_, _) if *angle => {}
                    (' ', Title::None) => *title = Title::Before,
                    ('(', Title::None) => *parens += 1,
                    (')', _) if *parens > 0 && *title == Title::None => *parens -= 1,
                    (')', _) => self.within = Within::Text,
                    _ => {}
                }
                return;
            }
            Within::Text => {}
        }
        if escaped {
            return;
        }
        if c == '<'
            && let Some(len) = angle_len(rest)
        {
            if self.brackets == 0 {
                for (tag, end) in [("<sub>", "</sub>"), ("<sup>", "</sup>")] {
                    if rest.starts_with(tag) {
                        self.push(Mark::Tag(end));
                    } else if rest.starts_with(end)
                        && matches!(self.marks.last(), Some(Mark::Tag(open)) if *open == end)
                    {
                        self.marks.pop();
                    }
                }
            }
            self.skip_to = index + len;
            self.tag_end = index + len;
            return;
        }
        match c {
            '\\' => {
                self.escaped = true;
                return;
            }
            '`' => {
                let ticks = run(b'`');
                self.skip_to = index + ticks;
                self.within = Within::Code(ticks);
                return;
            }
            '[' => {
                self.brackets += 1;
                return;
            }
            ']' if self.brackets > 0 => {
                self.brackets -= 1;
                self.after_text = true;
                return;
            }
            '(' if after_text => {
                let angle = rest.as_bytes().get(1) == Some(&b'<');
                self.skip_to = index + 1 + usize::from(angle);
                self.within = Within::Address {
                    parens: 0,
                    angle,
                    title: Title::None,
                };
                return;
            }
            _ => {}
        }
        if self.brackets > 0 {
            return;
        }
        match c {
            '*' | '~' => {
                let len = run(c as u8);
                self.skip_to = index + len;
                if c == '~' && len < 2 {
                    return;
                }
                let before = line.get(..index).and_then(|text| text.chars().next_back());
                let after = rest.get(len..).and_then(|text| text.chars().next());
                self.run(c, len, before, after);
            }
            _ => {}
        }
    }

    /// A run of `len` delimiters `c`: it closes what it can when it can close (CommonMark's
    /// flanking rules, and for `*` its rule of 3: when either run could both open and close, two
    /// whose lengths add up to a multiple of 3 match only if both are), and opens otherwise.
    fn run(&mut self, c: char, len: usize, before: Option<char>, after: Option<char>) {
        let space_before = before.is_none_or(char::is_whitespace);
        let space_after = after.is_none_or(char::is_whitespace);
        let punctuation =
            |c: Option<char>| c.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
        let can_open = !space_after && (space_before || punctuation(before) || !punctuation(after));
        let can_close =
            !space_before && (space_after || punctuation(after) || !punctuation(before));
        let top_matches = match self.marks.last() {
            Some(Mark::Run {
                mark, length, both, ..
            }) if *mark == c => {
                let three = c == '*'
                    && (*both || (can_open && can_close))
                    && (length + len).is_multiple_of(3)
                    && !(length.is_multiple_of(3) && len.is_multiple_of(3));
                !three
            }
            _ => false,
        };
        if can_close && top_matches {
            let mut left = len;
            while left > 0 {
                match self.marks.last_mut() {
                    Some(Mark::Run { mark, open, .. }) if *mark == c => {
                        if *open > left {
                            *open -= left;
                            left = 0;
                        } else {
                            left -= *open;
                            self.marks.pop();
                        }
                    }
                    _ => break,
                }
            }
        } else if can_open {
            self.push(Mark::Run {
                mark: c,
                open: len,
                length: len,
                both: can_close,
            });
        }
    }

    fn push(&mut self, mark: Mark) {
        self.marks.push(mark);
        if self.marks.len() > MAX_OPEN_MARKS {
            self.lost = true;
        }
    }

    /// What closes the open marks, innermost first; nothing when what was read is not the
    /// renderer's.
    fn closers(&self) -> String {
        if self.lost {
            return String::new();
        }
        let mut closers = String::new();
        for mark in self.marks.iter().rev() {
            match mark {
                Mark::Run { mark, open, .. } => closers.extend(std::iter::repeat_n(*mark, *open)),
                Mark::Tag(end) => closers.push_str(end),
            }
        }
        closers
    }
}

/// Whether `text` is only block markers (`#`, `-`, `1.`, `>`, a task box `[ ]`) and no content:
/// what a cut right after a block's marker leaves.
fn only_markers(text: &str) -> bool {
    text.split_whitespace().all(|word| {
        let digits = word.trim_end_matches(['.', ')']);
        word.bytes().all(|b| b == b'#')
            || matches!(word, "-" | "+" | "*" | ">" | "[" | "]" | "[x]" | "[X]")
            || (digits.len() + 1 == word.len()
                && !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_cut_falls_inside_a_link_its_address_or_title_or_a_code_span() {
        let lines = [
            "A [![pic](i.png) logo](/x) and more words here",
            "A [tl](/x \"t) a \\\"q\\\" b\") and more words here",
            "A [sp](</a%20b)c>) and more words here",
            "A [code](/a(b(c))d) and more words here",
            "A [with `c] (x` in](/x) and more words here",
            "A ``a ` b`` and more words here",
        ];
        // The spaces where a cut may fall.
        let cuts = |line: &str| {
            let mut cuts = Vec::new();
            let mut open = Open::default();
            for (index, c) in line.char_indices() {
                open.step(line, index, c);
                if c == ' ' && open.closed() {
                    cuts.push(index);
                }
            }
            cuts
        };
        for line in lines {
            let closed = cuts(line);
            let and = line.find(" and").expect("has and");
            assert_eq!(closed.first(), Some(&1), "{line}");
            assert!(closed.contains(&and), "{line}: {closed:?}");
            assert!(
                closed.iter().all(|&at| at == 1 || at >= and),
                "{line}: {closed:?}"
            );
        }
        // Escaped marks, and brackets and parentheses that open nothing, leave every space open.
        let line = "A \\` mark \\[ and ] (( and ) more";
        let spaces = line
            .match_indices(' ')
            .map(|(at, _)| at)
            .collect::<Vec<_>>();
        assert_eq!(cuts(line), spaces);
    }
}
