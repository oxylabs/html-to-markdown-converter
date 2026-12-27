//! The declarations of a CSS declaration list: an inline `style` attribute, or the inside of a
//! rule. Only what finds where each declaration starts and ends is read, as CSS reads it.

/// The value of the declaration of `property` in `list` that applies, lowercase, without
/// `!important`: the last one marked `!important`, or else the last one. Names are compared
/// without case.
pub(super) fn last_value(list: &str, property: &str) -> Option<String> {
    // Most lists, and most rules of a large style sheet, do not name the property at all:
    // nothing to read. A declaration of it has its name written whole, without case.
    let name = property.as_bytes();
    if name.is_empty()
        || !list
            .as_bytes()
            .windows(name.len())
            .any(|window| window.eq_ignore_ascii_case(name))
    {
        return None;
    }
    let value = |declaration: &str| {
        let (name, value) = declaration.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(property)
            .then(|| without_important(value))
    };
    let applying = |values: &mut dyn Iterator<Item = (String, bool)>| {
        let mut last = None;
        let mut important = None;
        for (value, is_important) in values {
            if is_important {
                important = Some(value);
            } else {
                last = Some(value);
            }
        }
        important.or(last)
    };
    // Most lists have no comment, string, escape or block: each `;` ends a declaration.
    if !list.contains(['/', '"', '\'', '\\', '(', '[', '{']) {
        return applying(&mut list.split(';').filter_map(value));
    }
    // A declaration is read in place; one with a comment is read without it.
    applying(
        &mut declaration_ranges(list).into_iter().filter_map(|range| {
            let declaration = list.get(range)?;
            if declaration.contains("/*") {
                value(&without_comments(declaration))
            } else {
                value(declaration)
            }
        }),
    )
}

/// The end of what CSS reads as one piece from byte `at`, where nothing in it is syntax: a
/// string, an escaped character or an unquoted `url(…)`, which stay as written, or a comment,
/// which counts as a space. `None` when none of them starts there. What CSS reads as syntax is
/// ASCII, and no byte of another character is ASCII, so bytes are enough. A name that
/// ends right before a `url(` makes it part of itself.
pub(super) fn piece(css: &str, at: usize) -> Option<(Piece, usize)> {
    let bytes = css.as_bytes();
    let &byte = bytes.get(at)?;
    match byte {
        b'/' if bytes.get(at + 1) == Some(&b'*') => {
            let end = css.get(at + 2..).and_then(|rest| rest.find("*/"));
            Some((Piece::Comment, end.map_or(bytes.len(), |end| at + end + 4)))
        }
        b'"' | b'\'' => {
            let mut end = at + 1;
            while let Some(&inner) = bytes.get(end) {
                end += if inner == b'\\' { 2 } else { 1 };
                if inner == byte || inner == b'\n' {
                    break;
                }
            }
            Some((Piece::Verbatim, end))
        }
        b'\\' => Some((Piece::Verbatim, at + 2)),
        b'u' | b'U' => {
            // Checked first: reading to the `)` for each of many `myurl(` would read the rest
            // of the text again and again.
            let in_name = at
                .checked_sub(1)
                .and_then(|before| bytes.get(before))
                .is_some_and(|&before| !before.is_ascii() || name_char(char::from(before)));
            if in_name {
                return None;
            }
            let length = unquoted_url(css.get(at..)?)?;
            Some((Piece::Verbatim, at + length))
        }
        _ => None,
    }
}

/// What [`piece`] found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Piece {
    Verbatim,
    Comment,
}

/// Where each declaration of `list` starts and ends: it is split at each `;` outside strings,
/// unquoted URLs, comments, parentheses, brackets and braces.
fn declaration_ranges(list: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = list.as_bytes();
    let mut ranges = Vec::new();
    // The closing characters of the blocks open, innermost last.
    let mut open: Vec<u8> = Vec::new();
    let (mut at, mut start) = (0, 0);
    while let Some(&byte) = bytes.get(at) {
        if let Some((_, end)) = piece(list, at) {
            at = end;
            continue;
        }
        match byte {
            b'(' => open.push(b')'),
            b'[' => open.push(b']'),
            b'{' => open.push(b'}'),
            b')' | b']' | b'}' => {
                if open.last() == Some(&byte) {
                    open.pop();
                }
            }
            b';' if open.is_empty() => {
                ranges.push(start..at);
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    ranges.push(start..bytes.len());
    ranges
}

/// `css` with a space for each comment.
pub(super) fn without_comments(css: &str) -> String {
    let mut text = String::with_capacity(css.len());
    let (mut at, mut copied) = (0, 0);
    while at < css.len() {
        match piece(css, at) {
            Some((Piece::Comment, end)) => {
                text.push_str(css.get(copied..at).unwrap_or_default());
                text.push(' ');
                (at, copied) = (end, end);
            }
            Some((Piece::Verbatim, end)) => at = end,
            None => at += 1,
        }
    }
    text.push_str(css.get(copied..).unwrap_or_default());
    text
}

/// `value` trimmed and lowercase, without a final `!important` (a space may follow the `!`),
/// and whether it had one.
fn without_important(value: &str) -> (String, bool) {
    let value = value.trim().to_ascii_lowercase();
    match value
        .strip_suffix("important")
        .map(str::trim_end)
        .and_then(|rest| rest.strip_suffix('!'))
    {
        Some(rest) => (rest.trim().to_owned(), true),
        None => (value, false),
    }
}

/// The length of the unquoted `url(…)` that starts `rest`, up to and with its `)`, or to the
/// end: CSS reads it as one token, in which nothing starts a comment, a string or a block, and
/// a backslash escapes the character after it. `None` when `rest` starts otherwise, or when the
/// address is quoted (a string, read as other strings are). The caller checks that no name
/// character comes before (`myurl(` is another function).
fn unquoted_url(rest: &str) -> Option<usize> {
    const START: &str = "url(";
    if !rest.get(..START.len())?.eq_ignore_ascii_case(START) {
        return None;
    }
    let after = rest.get(START.len()..)?;
    if after
        .trim_start_matches([' ', '\t', '\n', '\r', '\x0c'])
        .starts_with(['"', '\''])
    {
        return None;
    }
    let mut chars = after.char_indices();
    while let Some((index, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            ')' => return Some(START.len() + index + 1),
            _ => {}
        }
    }
    Some(rest.len())
}

/// Whether `c` may be part of a CSS name, so that a `url(` right after it is not a URL.
pub(super) fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()
}

#[cfg(test)]
mod tests {
    use super::{last_value, name_char, unquoted_url, without_important};

    /// The declarations of `list`, without comments: it is split at each `;` outside strings,
    /// unquoted URLs, parentheses, brackets and braces. A comment counts as a space; a string ends
    /// at its closing quotation mark or at the end of the line; a backslash escapes the character
    /// after it.
    fn declarations(list: &str) -> Vec<String> {
        let mut declarations = Vec::new();
        let mut current = String::new();
        // The closing characters of the blocks open, innermost last.
        let mut open: Vec<char> = Vec::new();
        let mut chars = list.char_indices().peekable();
        while let Some((index, c)) = chars.next() {
            match c {
                '/' if chars.peek().map(|&(_, c)| c) == Some('*') => {
                    chars.next();
                    let mut star = false;
                    for (_, c) in chars.by_ref() {
                        if star && c == '/' {
                            break;
                        }
                        star = c == '*';
                    }
                    current.push(' ');
                }
                '"' | '\'' => {
                    current.push(c);
                    while let Some((_, inner)) = chars.next() {
                        current.push(inner);
                        if inner == '\\' {
                            if let Some((_, escaped)) = chars.next() {
                                current.push(escaped);
                            }
                        } else if inner == c || inner == '\n' {
                            break;
                        }
                    }
                }
                '\\' => {
                    current.push(c);
                    if let Some((_, escaped)) = chars.next() {
                        current.push(escaped);
                    }
                }
                'u' | 'U' if !current.chars().next_back().is_some_and(name_char) => {
                    let rest = list.get(index..).unwrap_or_default();
                    match unquoted_url(rest) {
                        Some(len) => {
                            current.push_str(rest.get(..len).unwrap_or_default());
                            while chars.peek().is_some_and(|&(at, _)| at < index + len) {
                                chars.next();
                            }
                        }
                        None => current.push(c),
                    }
                }
                '(' | '[' | '{' => {
                    open.push(match c {
                        '(' => ')',
                        '[' => ']',
                        _ => '}',
                    });
                    current.push(c);
                }
                ')' | ']' | '}' => {
                    if open.last() == Some(&c) {
                        open.pop();
                    }
                    current.push(c);
                }
                ';' if open.is_empty() => declarations.push(std::mem::take(&mut current)),
                _ => current.push(c),
            }
        }
        declarations.push(current);
        declarations
    }

    /// [`last_value`] as the declarations, copied without comments, give it.
    fn copied_value(list: &str, property: &str) -> Option<String> {
        let mut last = None;
        let mut important = None;
        for declaration in declarations(list) {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            if name.trim().eq_ignore_ascii_case(property) {
                match without_important(value) {
                    (value, true) => important = Some(value),
                    (value, false) => last = Some(value),
                }
            }
        }
        important.or(last)
    }

    #[test]
    fn declarations_read_in_place_are_those_copied_without_comments() {
        const PIECES: [&str; 24] = [
            "display",
            ":",
            "none",
            ";",
            "block",
            " ",
            "/*",
            "*/",
            "\"",
            "'",
            "\\",
            "(",
            ")",
            "[",
            "]",
            "{",
            "}",
            "url(",
            "URL( ",
            "x",
            "!important",
            "\n",
            "é",
            "u",
        ];
        // A fixed sequence of pseudo-random numbers, so the cases are the same on every run.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % u64::try_from(below).unwrap_or(1)).unwrap_or(0)
        };
        for _ in 0..20_000 {
            let len = next(16);
            let list: String = (0..len).map(|_| PIECES[next(PIECES.len())]).collect();
            assert_eq!(
                last_value(&list, "display"),
                copied_value(&list, "display"),
                "{list:?}"
            );
        }
    }

    #[test]
    fn a_declaration_ends_at_a_semicolon_outside_comments_strings_and_blocks() {
        let display = |list: &str| last_value(list, "display");
        assert_eq!(
            display("color:red; display: Block").as_deref(),
            Some("block")
        );
        assert_eq!(
            display("display:none;display:flex !IMPORTANT").as_deref(),
            Some("flex")
        );
        assert_eq!(display("display:none ! important").as_deref(), Some("none"));
        assert_eq!(display("/* x;y */ DISPLAY:none").as_deref(), Some("none"));
        assert_eq!(display("display:/* ; */none").as_deref(), Some("none"));
        assert_eq!(display("dis/**/play:none"), None);
        assert_eq!(display("font-family:'a;display:none'"), None);
        assert_eq!(display("content:\"a\\\";display:none\""), None);
        assert_eq!(display("background:url(a;display:none;)"), None);
        assert_eq!(display("grid-area:[a;display:none]"), None);
        assert_eq!(display("content:'a\ndisplay:none"), None);
        assert_eq!(
            display("content:'a\n;display:none").as_deref(),
            Some("none")
        );
        assert_eq!(
            display("background:url(a;b);display:none").as_deref(),
            Some("none")
        );
        assert_eq!(display("display"), None);
    }

    #[test]
    fn an_unquoted_url_is_read_whole_to_its_closing_parenthesis() {
        let display = |list: &str| last_value(list, "display");
        for list in [
            "background: url(https://ex.com/a/*b); display: none",
            "background: url(https://ex.com/it's.png); display: none",
            r#"background: URL( a\)b\"c ); display: none"#,
            "background: url(a}b); display: none",
        ] {
            assert_eq!(display(list).as_deref(), Some("none"), "{list}");
        }
        // A quoted address is a string; a function named otherwise is not a URL.
        assert_eq!(
            display("background: url('a/*b'); display: none").as_deref(),
            Some("none")
        );
        assert_eq!(display("x: myurl(a/*b); display: none"), None);
    }

    #[test]
    fn an_important_declaration_wins_over_a_later_one() {
        let display = |list: &str| last_value(list, "display");
        assert_eq!(
            display("display: none !important; display: block").as_deref(),
            Some("none")
        );
        assert_eq!(
            display("display: none !important; display: flex ! important").as_deref(),
            Some("flex")
        );
        assert_eq!(
            display("display: none; display: block").as_deref(),
            Some("block")
        );
    }
}
