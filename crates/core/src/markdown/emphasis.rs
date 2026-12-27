//! Where the delimiters of styled spans go, and whether a CommonMark renderer reads them as
//! meant.
//!
//! Spans open in the order that keeps them nested: of the styles that start together, the one that
//! lasts longer opens first. Emphasis, strong emphasis and strikethrough are written with `*`, `**`
//! and `~~`, and a renderer decides from the characters around each run of `*` or `~` whether it
//! can open or close a span. So the layout is checked by running CommonMark's matching procedure
//! over it. Renderers do not all sort characters alike: CommonMark 0.31.2 counts symbols as
//! punctuation and only the Zs category (with tab, line feed, form feed and carriage return) as
//! whitespace, earlier versions count symbols as text, a renderer can count every Unicode white
//! space character as whitespace, and one with strikethrough, such as comrak, looks past `~` to
//! the character beyond it. The check runs once for each combination. Each pair that the
//! procedure forms must be one of the spans meant, and no `*` or `~` may be left over as text.
//! A span that fails
//! loses its style, and the layout is made again. The text is always kept.

use std::cmp::Reverse;

use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

use super::{Inline, Style, Styles};

/// How many times a block is laid out again before it is written without emphasis and
/// strikethrough.
const ROUNDS: usize = 8;

/// One step of a block's output: an item, or a span opening or closing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    Item(usize),
    /// A span opens: its style, and its index among the block's spans.
    Open(Style, usize),
    Close(Style, usize),
}

/// A styled span: its style and the items it covers.
struct Span {
    style: Style,
    first: usize,
    last: usize,
}

/// The output steps of a block's items, or of a link's text, every span placed so that it comes
/// out as meant. `around` holds the characters just before and after the items: none at the
/// start and end of a line, `[` and `]` around link text. A link is one item, and spans inside
/// its text are laid out apart from those outside, as CommonMark matches them.
///
/// A hard break is written `<br>` when `html_breaks` (in table cells), else a backslash and a
/// new line.
pub(super) fn layout(items: &[Inline], around: [Option<char>; 2], html_breaks: bool) -> Vec<Token> {
    let mut styles = item_styles(items);
    // Most blocks have no styles at all.
    if styles.iter().all(|&styles| styles == Styles::default()) {
        return (0..items.len()).map(Token::Item).collect();
    }
    for _ in 0..ROUNDS {
        let (tokens, spans) = place(&styles);
        let failed = check(items, &tokens, &spans, around, html_breaks);
        if !failed.contains(&true) {
            return tokens;
        }
        for (span, _) in spans.iter().zip(&failed).filter(|&(_, &failed)| failed) {
            let covered = styles.get_mut(span.first..=span.last).unwrap_or_default();
            for item in covered {
                *item = item.without(span.style);
            }
        }
    }
    for item in &mut styles {
        *item = item
            .without(Style::Strong)
            .without(Style::Emphasis)
            .without(Style::Strikethrough);
    }
    place(&styles).0
}

/// The styles of each item. A hard break has the styles on both sides of it.
fn item_styles(items: &[Inline]) -> Vec<Styles> {
    let own = |item: Option<&Inline>| item.map(Inline::styles).unwrap_or_default();
    (0..items.len())
        .map(|i| match items.get(i) {
            Some(Inline::HardBreak) => {
                own(i.checked_sub(1).and_then(|j| items.get(j))).intersection(own(items.get(i + 1)))
            }
            item => own(item),
        })
        .collect()
}

/// Places the spans: where a style changes, the spans that end close (inner ones first, and
/// those inside a span that ends close and open again), and the styles that start open, the
/// one that lasts longer first, ties in the order of [`Style::ALL`].
fn place(styles: &[Styles]) -> (Vec<Token>, Vec<Span>) {
    // For each item and style, how many items from this one on have the style.
    let mut lasts = vec![[0usize; 5]; styles.len()];
    let mut lengths = [0usize; 5];
    for (item, last) in styles.iter().zip(lasts.iter_mut()).rev() {
        for ((style, length), count) in Style::ALL.into_iter().zip(&mut lengths).zip(last) {
            *length = if item.contains(style) { *length + 1 } else { 0 };
            *count = *length;
        }
    }
    let mut tokens = Vec::with_capacity(styles.len());
    let mut spans: Vec<Span> = Vec::new();
    // The open spans, outermost first: index and style.
    let mut open: Vec<(usize, Style)> = Vec::new();
    for (i, (item, last)) in styles.iter().zip(&lasts).enumerate() {
        if let Some(depth) = open.iter().position(|&(_, style)| !item.contains(style)) {
            for (index, style) in open.drain(depth..).rev() {
                if let Some(span) = spans.get_mut(index) {
                    span.last = i.saturating_sub(1);
                }
                tokens.push(Token::Close(style, index));
            }
        }
        let mut starting: Vec<(usize, Style)> = Style::ALL
            .into_iter()
            .zip(last)
            .filter(|&(style, _)| {
                item.contains(style) && !open.iter().any(|&(_, open)| open == style)
            })
            .map(|(style, &length)| (length, style))
            .collect();
        starting.sort_by_key(|&(length, _)| Reverse(length));
        for (_, style) in starting {
            open.push((spans.len(), style));
            tokens.push(Token::Open(style, spans.len()));
            spans.push(Span {
                style,
                first: i,
                last: i,
            });
        }
        tokens.push(Token::Item(i));
    }
    for (index, style) in open.drain(..).rev() {
        if let Some(span) = spans.get_mut(index) {
            span.last = styles.len().saturating_sub(1);
        }
        tokens.push(Token::Close(style, index));
    }
    (tokens, spans)
}

/// The characters that delimit spans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// `*` and `**`: emphasis and strong emphasis.
    Asterisk,
    /// `~~`: strikethrough.
    Tilde,
}

impl Mark {
    /// The mark that writes `style`, and how many of it a delimiter has.
    fn of(style: Style) -> Option<(Mark, usize)> {
        match style {
            Style::Strong => Some((Mark::Asterisk, 2)),
            Style::Emphasis => Some((Mark::Asterisk, 1)),
            Style::Strikethrough => Some((Mark::Tilde, 2)),
            Style::Subscript | Style::Superscript => None,
        }
    }
}

/// What stands next to a run: a character, a delimiter of the other mark, or the start or end
/// of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Neighbor {
    Char(char),
    Mark(Mark),
    Edge,
}

/// A run of one mark and what stands next to it.
struct Run {
    /// The delimiters in it, in order: their span, how many marks each has, and whether it
    /// opens the span.
    delimiters: Vec<(usize, usize, bool)>,
    len: usize,
    before: Neighbor,
    after: Neighbor,
    /// What stands next to it past any `~~` delimiters.
    before_past: Neighbor,
    after_past: Neighbor,
}

impl Run {
    /// What stands before and after a run of `mark` under `reading`.
    fn neighbors(&self, reading: Reading, mark: Mark) -> (Neighbor, Neighbor) {
        if reading.tildes_skipped && mark == Mark::Asterisk {
            (self.before_past, self.after_past)
        } else {
            (self.before, self.after)
        }
    }
}

/// For each span, whether it would not come out as meant.
fn check(
    items: &[Inline],
    tokens: &[Token],
    spans: &[Span],
    around: [Option<char>; 2],
    html_breaks: bool,
) -> Vec<bool> {
    let mut failed = vec![false; spans.len()];
    for mark in [Mark::Asterisk, Mark::Tilde] {
        let runs = runs(items, tokens, mark, around, html_breaks);
        if !runs.is_empty() && !one_sided(&runs, mark) {
            check_runs(&runs, mark, spans, &mut failed);
        }
    }
    failed
}

/// Marks the spans whose runs of `mark` would not come out as meant.
fn check_runs(runs: &[Run], mark: Mark, spans: &[Span], failed: &mut [bool]) {
    // For each span, the run that closes it.
    let mut closed_in = vec![usize::MAX; spans.len()];
    for (index, run) in runs.iter().enumerate() {
        for &(span, _, opens) in &run.delimiters {
            if let Some(closed_in) = closed_in.get_mut(span).filter(|_| !opens) {
                *closed_in = index;
            }
        }
    }
    let blame = |failed: &mut [bool], run: Option<&Run>| {
        for &(span, _, _) in run.map(|run| run.delimiters.as_slice()).unwrap_or_default() {
            if let Some(failed) = failed.get_mut(span) {
                *failed = true;
            }
        }
    };
    for reading in Reading::ALL {
        let matching = simulate(runs, reading, mark);
        // A pair must be a span of the style it makes, opened in its opener and closed in its
        // closer.
        for &(open, close, used) in &matching.pairs {
            let style = match (mark, used) {
                (Mark::Tilde, _) => Style::Strikethrough,
                (Mark::Asterisk, 2) => Style::Strong,
                (Mark::Asterisk, _) => Style::Emphasis,
            };
            let meant = runs.get(open).is_some_and(|run| {
                run.delimiters.iter().any(|&(span, _, opens)| {
                    opens
                        && spans.get(span).is_some_and(|span| span.style == style)
                        && closed_in.get(span) == Some(&close)
                })
            });
            if !meant {
                blame(failed, runs.get(open));
                blame(failed, runs.get(close));
            }
        }
        // The marks that no pair used stay text, which the page does not have.
        for (run, &(front, back)) in runs.iter().zip(&matching.used) {
            let unused = front..run.len.saturating_sub(back);
            let mut offset = 0;
            for &(span, len, _) in &run.delimiters {
                if offset < unused.end
                    && offset + len > unused.start
                    && let Some(failed) = failed.get_mut(span)
                {
                    *failed = true;
                }
                offset += len;
            }
        }
    }
}

/// Whether every run only opens or only closes, and can, under every reading. Then no rule of
/// CommonMark's procedure can pair delimiters other than as nested, and the spans come out as
/// meant without running it.
fn one_sided(runs: &[Run], mark: Mark) -> bool {
    runs.iter().all(|run| one_sided_run(run, mark))
}

/// Whether `run` only opens or only closes, and can, under every reading.
fn one_sided_run(run: &Run, mark: Mark) -> bool {
    let opens = run.delimiters.iter().all(|&(_, _, opens)| opens);
    let closes = run.delimiters.iter().all(|&(_, _, opens)| !opens);
    (opens || closes)
        && Reading::ALL.into_iter().all(|reading| {
            let (before, after) = run.neighbors(reading, mark);
            let (before, after) = (class(before, reading), class(after, reading));
            let (can_open, can_close) =
                (left_flanking(before, after), right_flanking(before, after));
            if opens {
                can_open && !can_close
            } else {
                can_close && !can_open
            }
        })
}

/// The runs of `mark` that the tokens write, with the characters around each.
fn runs(
    items: &[Inline],
    tokens: &[Token],
    mark: Mark,
    around: [Option<char>; 2],
    html_breaks: bool,
) -> Vec<Run> {
    let neighbor = |ch: Option<char>| ch.map_or(Neighbor::Edge, Neighbor::Char);
    let is_tilde = |token: &&Token| matches!(token, Token::Open(style, _) | Token::Close(style, _) if *style == Style::Strikethrough);
    let mut runs = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let start = index;
        let (mut delimiters, mut len) = (Vec::new(), 0);
        while let Some(&token) = tokens.get(index) {
            let delimiter = match token {
                Token::Open(style, span) | Token::Close(style, span) => Mark::of(style)
                    .filter(|&(of, _)| of == mark)
                    .map(|(_, len)| (span, len, matches!(token, Token::Open(..)))),
                Token::Item(_) => None,
            };
            let Some((span, length, opens)) = delimiter else {
                break;
            };
            delimiters.push((span, length, opens));
            len += length;
            index += 1;
        }
        if delimiters.is_empty() {
            index += 1;
            continue;
        }
        let earlier = tokens.get(..start).unwrap_or_default();
        let later = tokens.get(index..).unwrap_or_default();
        let last_of = |token: Option<&Token>| {
            token.map_or(neighbor(around[0]), |&token| {
                edges(items, token, html_breaks).1
            })
        };
        let first_of = |token: Option<&Token>| {
            token.map_or(neighbor(around[1]), |&token| {
                edges(items, token, html_breaks).0
            })
        };
        runs.push(Run {
            delimiters,
            len,
            before: last_of(earlier.last()),
            after: first_of(later.first()),
            before_past: last_of(earlier.iter().rev().find(|token| !is_tilde(token))),
            after_past: first_of(later.iter().find(|token| !is_tilde(token))),
        });
    }
    runs
}

/// What a token shows at its start and at its end. A hard break ends its line with a
/// backslash, and what follows starts a new line.
fn edges(items: &[Inline], token: Token, html_breaks: bool) -> (Neighbor, Neighbor) {
    let char = |ch: Option<char>| ch.map_or(Neighbor::Edge, Neighbor::Char);
    match token {
        Token::Item(i) => match items.get(i) {
            Some(Inline::Text(text, _)) => {
                (char(text.chars().next()), char(text.chars().next_back()))
            }
            Some(Inline::Code(..)) => (Neighbor::Char('`'), Neighbor::Char('`')),
            Some(Inline::Link(link, _)) if link.autolink.is_some() => {
                (Neighbor::Char('<'), Neighbor::Char('>'))
            }
            Some(Inline::Link(..)) => (Neighbor::Char('['), Neighbor::Char(')')),
            Some(Inline::Image(..)) => (Neighbor::Char('!'), Neighbor::Char(')')),
            Some(Inline::HardBreak) if html_breaks => (Neighbor::Char('<'), Neighbor::Char('>')),
            Some(Inline::Html(_)) => (Neighbor::Char('<'), Neighbor::Char('>')),
            Some(Inline::HardBreak) | None => (Neighbor::Char('\\'), Neighbor::Edge),
        },
        Token::Open(style, _) | Token::Close(style, _) => match Mark::of(style) {
            Some((mark, _)) => (Neighbor::Mark(mark), Neighbor::Mark(mark)),
            // `<sub>`, `</sub>`, `<sup>`, `</sup>`.
            None => (Neighbor::Char('<'), Neighbor::Char('>')),
        },
    }
}

/// How a character counts for the flanking rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Whitespace,
    Punctuation,
    Other,
}

/// How a renderer sorts characters into classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reading {
    /// Symbols (the S categories) are punctuation, as in CommonMark 0.31.2; earlier versions
    /// count them as text.
    symbols_are_punctuation: bool,
    /// Every Unicode white space character is whitespace, not only the Zs category with tab,
    /// line feed, form feed and carriage return.
    all_white_space: bool,
    /// A run of `*` looks past `~~` delimiters to the character beyond, as comrak with
    /// strikethrough does: in `~~*~~c` the `*` stands between `*` and `c`, so it cannot
    /// close. (They look past an escaped `~` too, to its backslash: punctuation, as the `~`.)
    tildes_skipped: bool,
}

impl Reading {
    /// Every combination of the three choices.
    const ALL: [Reading; 8] = [
        Reading::numbered(0),
        Reading::numbered(1),
        Reading::numbered(2),
        Reading::numbered(3),
        Reading::numbered(4),
        Reading::numbered(5),
        Reading::numbered(6),
        Reading::numbered(7),
    ];

    /// The combination whose bits are `n`.
    const fn numbered(n: u8) -> Reading {
        Reading {
            symbols_are_punctuation: n & 1 != 0,
            all_white_space: n & 2 != 0,
            tildes_skipped: n & 4 != 0,
        }
    }
}

/// The class of what stands next to a run; the start and end of a line count as whitespace.
fn class(neighbor: Neighbor, reading: Reading) -> Class {
    let ch = match neighbor {
        Neighbor::Edge => return Class::Whitespace,
        Neighbor::Mark(_) => return Class::Punctuation,
        Neighbor::Char(ch) => ch,
    };
    if ch.is_ascii() {
        return match ch {
            ' ' | '\t' | '\n' | '\u{c}' | '\r' => Class::Whitespace,
            _ if ch.is_ascii_punctuation() => Class::Punctuation,
            _ => Class::Other,
        };
    }
    match ch.general_category_group() {
        GeneralCategoryGroup::Punctuation => Class::Punctuation,
        GeneralCategoryGroup::Symbol if reading.symbols_are_punctuation => Class::Punctuation,
        _ if ch.general_category() == GeneralCategory::SpaceSeparator => Class::Whitespace,
        _ if reading.all_white_space && ch.is_whitespace() => Class::Whitespace,
        _ => Class::Other,
    }
}

/// A left-flanking run can open emphasis: not followed by whitespace, and not followed by
/// punctuation unless whitespace or punctuation comes before it.
fn left_flanking(before: Class, after: Class) -> bool {
    after != Class::Whitespace && (after != Class::Punctuation || before != Class::Other)
}

/// A right-flanking run can close emphasis; the mirror image of [`left_flanking`].
fn right_flanking(before: Class, after: Class) -> bool {
    before != Class::Whitespace && (before != Class::Punctuation || after != Class::Other)
}

/// What CommonMark's matching makes of the runs.
struct Matching {
    /// The pairs of runs that became a span: opener, closer, and how many `*` each gave (2 for
    /// strong emphasis, 1 for emphasis).
    pairs: Vec<(usize, usize, usize)>,
    /// For each run, how many `*` pairs used from its front (closing) and from its back
    /// (opening).
    used: Vec<(usize, usize)>,
}

/// Runs CommonMark's procedure for matching runs of `*` ("process emphasis"), or GFM's for `~`:
/// the same, except that an opener and a closer match only when they have the same length, of
/// at most two, and use all of it.
fn simulate(runs: &[Run], reading: Reading, mark: Mark) -> Matching {
    /// A potential opener on CommonMark's delimiter stack.
    struct Opener {
        run: usize,
        remaining: usize,
        len: usize,
        can_close: bool,
    }
    let mut matching = Matching {
        pairs: Vec::new(),
        used: vec![(0, 0); runs.len()],
    };
    let mut stack: Vec<Opener> = Vec::new();
    // For each kind of closer (its length modulo 3, and whether it can open), the first run that
    // can still open for it: no opener before it can match.
    let mut bottoms = [0usize; 6];
    for (index, run) in runs.iter().enumerate() {
        let (before, after) = run.neighbors(reading, mark);
        let (before, after) = (class(before, reading), class(after, reading));
        let (can_open, can_close) = (left_flanking(before, after), right_flanking(before, after));
        let len = run.len;
        let mut remaining = len;
        let key = len % 3 + if can_open { 3 } else { 0 };
        while can_close && remaining > 0 {
            let bottom = bottoms.get(key).copied().unwrap_or(0);
            let found = stack
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, opener)| opener.run >= bottom)
                .find(|(_, opener)| match mark {
                    Mark::Tilde => opener.remaining == remaining && remaining <= 2,
                    // CommonMark's "rule of 3".
                    Mark::Asterisk => {
                        !(opener.can_close || can_open)
                            || !(opener.len + len).is_multiple_of(3)
                            || (opener.len.is_multiple_of(3) && len.is_multiple_of(3))
                    }
                })
                .map(|(at, _)| at);
            let Some(at) = found else {
                if let Some(bottom) = bottoms.get_mut(key) {
                    *bottom = index;
                }
                break;
            };
            // The openers between it and this closer stay text.
            stack.truncate(at + 1);
            let Some(opener) = stack.last_mut() else {
                break;
            };
            let used = match mark {
                Mark::Tilde => remaining,
                Mark::Asterisk if opener.remaining >= 2 && remaining >= 2 => 2,
                Mark::Asterisk => 1,
            };
            matching.pairs.push((opener.run, index, used));
            if let Some((_, back)) = matching.used.get_mut(opener.run) {
                *back += used;
            }
            if let Some((front, _)) = matching.used.get_mut(index) {
                *front += used;
            }
            opener.remaining -= used;
            remaining -= used;
            if opener.remaining == 0 {
                stack.pop();
            }
        }
        if remaining > 0 && can_open {
            stack.push(Opener {
                run: index,
                remaining,
                len,
                can_close,
            });
        }
    }
    matching
}

#[cfg(test)]
mod tests {
    use crate::{Mode, Options, convert};

    #[test]
    fn only_the_emphasis_that_cannot_be_written_is_dropped() {
        // The emphasis would open between a letter and a quote, where it cannot; the strong
        // emphasis around it can still be written.
        let html = r#"<p>x<strong>a<em>"x</em>b</strong></p>"#;
        let markdown = convert(html, &Options::new().with_mode(Mode::Full))
            .unwrap()
            .into_markdown();
        assert_eq!(markdown, "x**a\"xb**\n");
    }
}
