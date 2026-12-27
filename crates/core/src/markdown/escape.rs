//! Backslash escapes, so that a CommonMark renderer shows text as it reads.
//!
//! Only a character that could start Markdown syntax where it stands is escaped. Every such
//! character is ASCII, so a line is scanned byte by byte and copied in runs.

/// Where a piece of text stands on its line of output.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Context {
    /// The character before the text on its line; `None` at the start of the line.
    pub(super) before: Option<char>,
    /// The character after the text on its line (the backslash of a hard break, for one); `None`
    /// at the end of the line.
    pub(super) after: Option<char>,
    /// Set when the text starts its line, where the rules for the start of a line apply.
    pub(super) line_start: Option<LineShape>,
    /// The text ends a heading, where a run of `#` after a space would close it.
    pub(super) heading_end: bool,
    /// The text is link text, where `]` would end it.
    pub(super) in_link: bool,
}

/// What a whole line is made of, for the rules about lines made only of some characters.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LineShape {
    /// The line could be a thematic break or a setext heading underline: it is the last line of
    /// its block and made only of `-`, `=`, `*`, `_` and spaces.
    pub(super) rule_like: bool,
    /// The line could be the delimiter row of a pipe table, which needs no pipe when it has one
    /// column: it is the last line of its block and made only of `-`, `:`, `|` and spaces, with
    /// a `-`.
    pub(super) delimiter_row_like: bool,
}

/// Writes `text` escaped for where it stands.
pub(super) fn push_text(out: &mut String, text: &str, context: &Context) {
    let bytes = text.as_bytes();
    let mut written = 0;
    let mut pos = 0;
    if let Some(at) = line_start_escape(bytes, context) {
        out.push_str(text.get(..at).unwrap_or_default());
        out.push('\\');
        written = at;
        pos = at + 1;
    }
    while let Some(offset) = bytes
        .get(pos..)
        .and_then(|rest| rest.iter().position(|&b| may_need_escape(b)))
    {
        let at = pos + offset;
        if needs_escape(text, at, context) {
            out.push_str(text.get(written..at).unwrap_or_default());
            out.push('\\');
            written = at;
        }
        pos = at + 1;
    }
    // Only `#` follows the start of a heading's closing run, so nothing after it is escaped.
    if let Some(at) = heading_end_escape(bytes, context) {
        out.push_str(text.get(written..at).unwrap_or_default());
        out.push('\\');
        written = at;
    }
    out.push_str(text.get(written..).unwrap_or_default());
}

/// For each byte, whether it is a character that can need a backslash anywhere in a line. It
/// is a lookup table because every byte of text is checked.
#[expect(
    clippy::indexing_slicing,
    reason = "evaluated while compiling: an index out of bounds would fail the build"
)]
static MAY_NEED_ESCAPE: [bool; 256] = {
    let mut table = [false; 256];
    table[b'\\' as usize] = true;
    table[b'`' as usize] = true;
    table[b'*' as usize] = true;
    table[b'_' as usize] = true;
    table[b'~' as usize] = true;
    table[b'[' as usize] = true;
    table[b'<' as usize] = true;
    table[b'&' as usize] = true;
    table[b']' as usize] = true;
    table[b'!' as usize] = true;
    table
};

fn may_need_escape(b: u8) -> bool {
    MAY_NEED_ESCAPE.get(usize::from(b)) == Some(&true)
}

/// Whether the character at byte `at` of `text`, one that [`may_need_escape`], needs a backslash.
fn needs_escape(text: &str, at: usize, context: &Context) -> bool {
    let before = match text.get(..at) {
        Some("") | None => context.before,
        Some(before) => before.chars().next_back(),
    };
    let rest = text.get(at + 1..).unwrap_or_default();
    let next = rest.chars().next().or(context.after);
    match text.as_bytes().get(at) {
        // Before punctuation it would escape it; at the end of a line it would be a hard break.
        Some(b'\\') => next.is_none_or(|ch| ch.is_ascii_punctuation()),
        // Code spans and fences; fences and strikethrough; links, images and the like.
        Some(b'`' | b'~' | b'[') => true,
        // Emphasis: an asterisk with a space on both sides cannot open or close it; an underscore
        // between letters or digits cannot either.
        Some(b'*') => !(is_space(before) && is_space(next)),
        Some(b'_') => !(is_alphanumeric(before) && is_alphanumeric(next)),
        // Raw HTML, autolinks and email autolinks.
        Some(b'<') => match next {
            Some(ch) if ch.is_ascii_alphabetic() || matches!(ch, '/' | '!' | '?') => true,
            _ => starts_email_autolink(rest.as_bytes(), context.after),
        },
        // Character references.
        Some(b'&') => starts_reference(rest.as_bytes()),
        // The end of link text.
        Some(b']') => context.in_link,
        // An image, right before a link. (Text never has a `[` that is not escaped.)
        Some(b'!') => rest.is_empty() && context.after == Some('['),
        _ => false,
    }
}

/// A space or a tab, or the start or end of a line. Other whitespace counts as text here: an
/// asterisk next to it is escaped, which is always safe.
fn is_space(ch: Option<char>) -> bool {
    ch.is_none_or(|ch| ch == ' ' || ch == '\t')
}

fn is_alphanumeric(ch: Option<char>) -> bool {
    ch.is_some_and(char::is_alphanumeric)
}

/// Whether `rest`, the text after a `<`, makes it an email autolink: characters of an address's
/// local part, `@`, a domain and `>`. Where the text ends inside the local part, what follows it
/// decides: the `*` of emphasis and the backtick of a code span could continue the address.
fn starts_email_autolink(rest: &[u8], after: Option<char>) -> bool {
    let in_local_part = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
    let local = rest.iter().take_while(|&&b| in_local_part(b)).count();
    match rest.get(local) {
        None => after.is_some_and(|ch| u8::try_from(ch).is_ok_and(in_local_part)),
        Some(b'@') if local > 0 => {
            let domain = rest.get(local + 1..).unwrap_or_default();
            let len = domain
                .iter()
                .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
                .count();
            len > 0 && domain.get(len) == Some(&b'>')
        }
        _ => false,
    }
}

/// Whether `rest`, the text after an `&`, makes it a character reference: a name, `#` and 1–7
/// digits, or `#x` and 1–6 hexadecimal digits, then `;`.
pub(super) fn starts_reference(rest: &[u8]) -> bool {
    match rest {
        [b'#', b'x' | b'X', digits @ ..] => ends_run(digits, 1, 6, u8::is_ascii_hexdigit),
        [b'#', digits @ ..] => ends_run(digits, 1, 7, u8::is_ascii_digit),
        [first, name @ ..] if first.is_ascii_alphabetic() => {
            ends_run(name, 0, usize::MAX, u8::is_ascii_alphanumeric)
        }
        _ => false,
    }
}

/// Whether `bytes` starts with `min` to `max` bytes that are `accepted`, then a `;`.
fn ends_run(bytes: &[u8], min: usize, max: usize, accepted: fn(&u8) -> bool) -> bool {
    let run = bytes.iter().take_while(|b| accepted(b)).count();
    (min..=max).contains(&run) && bytes.get(run) == Some(&b';')
}

/// The byte a line-start rule escapes, if any. A `>` or `#` would start a block quote or a
/// heading; `-`, `+`, `*`, or 1–9 digits and `.` or `)`, followed by a space, a tab or the end of
/// the line, a list item; and the first character of a line that could be a thematic break, a
/// setext heading underline or a table's delimiter row (see [`LineShape`]).
fn line_start_escape(line: &[u8], context: &Context) -> Option<usize> {
    let shape = context.line_start?;
    let ends_marker = |at: usize| match line.get(at) {
        Some(b) => matches!(b, b' ' | b'\t'),
        None => context.after.is_none(),
    };
    match *line.first()? {
        b'>' | b'#' => return Some(0),
        b'-' | b'+' | b'*' if ends_marker(1) => return Some(0),
        b'0'..=b'9' => {
            let digits = line.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits <= 9
                && matches!(line.get(digits), Some(b'.' | b')'))
                && ends_marker(digits + 1)
            {
                return Some(digits);
            }
        }
        _ => {}
    }
    (shape.rule_like || shape.delimiter_row_like).then_some(0)
}

/// The first `#` of a run at the end of a heading that would close it: a run after a space, or
/// the whole content.
fn heading_end_escape(text: &[u8], context: &Context) -> Option<usize> {
    if !context.heading_end {
        return None;
    }
    let run = text.iter().rev().take_while(|&&b| b == b'#').count();
    let start = text.len().checked_sub(run).filter(|_| run > 0)?;
    let after_space = match start.checked_sub(1) {
        Some(before) => matches!(text.get(before), Some(b' ' | b'\t')),
        None => context.before.is_none_or(|ch| ch == ' ' || ch == '\t'),
    };
    after_space.then_some(start)
}
