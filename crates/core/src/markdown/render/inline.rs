//! Inline content as Markdown: text with its styles, code spans, links and images, escaped so
//! that it reads back as written.

use std::borrow::Cow;

use crate::markdown::emphasis::{self, Token};
use crate::markdown::escape::{self, Context, LineShape};
use crate::markdown::link::{self, Image, Link};
use crate::markdown::{Inline, Style};

use super::blocks::has_escaped_pipe;

/// A piece of a line of output: text to escape, a code span, a link, an image, or a delimiter.
pub(super) enum Segment<'a> {
    Text(Cow<'a, str>),
    Code(Cow<'a, str>),
    Link(&'a Link),
    Image(&'a Image),
    Mark(&'static str),
}

impl Segment<'_> {
    fn first(&self) -> Option<char> {
        match self {
            Segment::Text(text) => text.chars().next(),
            Segment::Code(_) => Some('`'),
            Segment::Link(link) if link.autolink.is_some() => Some('<'),
            Segment::Link(_) => Some('['),
            Segment::Image(_) => Some('!'),
            Segment::Mark(mark) => mark.chars().next(),
        }
    }

    fn last(&self) -> Option<char> {
        match self {
            Segment::Text(text) => text.chars().next_back(),
            Segment::Code(_) => Some('`'),
            Segment::Link(link) if link.autolink.is_some() => Some('>'),
            Segment::Link(_) | Segment::Image(_) => Some(')'),
            Segment::Mark(mark) => mark.chars().next_back(),
        }
    }
}

/// Writes a block's inline content, line by line: a hard break ends a line with a backslash.
pub(super) fn push_inlines(out: &mut String, items: &[Inline], heading: bool) {
    let mut line: Vec<Segment<'_>> = Vec::new();
    let mut first = true;
    for token in emphasis::layout(items, [None, None], false) {
        if let Token::Item(index) = token
            && let Some(Inline::HardBreak) = items.get(index)
        {
            push_line(out, &line, true, heading, first);
            out.push_str("\\\n");
            line.clear();
            first = false;
        } else {
            push_token(&mut line, items, token, false);
        }
    }
    push_line(out, &line, false, heading, first);
}

/// Adds the segment a token writes to a line; hard breaks are left to the caller. With
/// `code_as_html`, a code span is written as its text between `<code>` and `</code>`.
pub(super) fn push_token<'a>(
    line: &mut Vec<Segment<'a>>,
    items: &'a [Inline],
    token: Token,
    code_as_html: bool,
) {
    match token {
        Token::Item(index) => match items.get(index) {
            // Where a span lost its style, text next to text is escaped as one, and code next
            // to code is one span, as their backticks would run together.
            Some(Inline::Text(text, _)) => match line.last_mut() {
                Some(Segment::Text(last)) => last.to_mut().push_str(text),
                _ => line.push(Segment::Text(Cow::Borrowed(text))),
            },
            Some(Inline::Code(code, _)) if code_as_html => {
                line.push(Segment::Mark("<code>"));
                line.push(Segment::Text(Cow::Borrowed(code)));
                line.push(Segment::Mark("</code>"));
            }
            Some(Inline::Code(code, _)) => match line.last_mut() {
                Some(Segment::Code(last)) => last.to_mut().push_str(code),
                _ => line.push(Segment::Code(Cow::Borrowed(code))),
            },
            Some(Inline::Link(link, _)) => line.push(Segment::Link(link)),
            Some(Inline::Image(image, _)) => line.push(Segment::Image(image)),
            // An `Html` item comes from a table inside a table cell; here it is written as text.
            Some(Inline::Html(html)) => line.push(Segment::Text(Cow::Borrowed(html))),
            Some(Inline::HardBreak) | None => {}
        },
        Token::Open(style, _) => line.push(Segment::Mark(opening(style))),
        Token::Close(style, _) => line.push(Segment::Mark(closing(style))),
    }
}

fn opening(style: Style) -> &'static str {
    match style {
        Style::Strong => "**",
        Style::Emphasis => "*",
        Style::Strikethrough => "~~",
        Style::Subscript => "<sub>",
        Style::Superscript => "<sup>",
    }
}

fn closing(style: Style) -> &'static str {
    match style {
        Style::Strong => "**",
        Style::Emphasis => "*",
        Style::Strikethrough => "~~",
        Style::Subscript => "</sub>",
        Style::Superscript => "</sup>",
    }
}

/// Writes one line. `broken` says that a hard break ends it; a heading's content follows the
/// `#` marks and a space, so no line-start rule applies to it; `first` says that it is the first
/// line of its block.
fn push_line(out: &mut String, line: &[Segment<'_>], broken: bool, heading: bool, first: bool) {
    let shape = (!heading && matches!(line.first(), Some(Segment::Text(_))))
        .then(|| line_shape(line, broken));
    let edges = Edges {
        before: heading.then_some(' '),
        after: broken.then_some('\\'),
        line_start: shape,
        paragraph_start: first && !heading,
        heading,
        in_link: false,
        in_cell: false,
    };
    push_segments(out, line, &edges);
}

/// What stands around a sequence of segments.
pub(super) struct Edges {
    /// The characters before the first segment and after the last; none at the start and end
    /// of a line.
    pub(super) before: Option<char>,
    pub(super) after: Option<char>,
    /// The shape of the line, when the first segment starts it.
    pub(super) line_start: Option<LineShape>,
    /// The first segment starts a paragraph.
    pub(super) paragraph_start: bool,
    /// The segments are a heading's content.
    pub(super) heading: bool,
    /// The segments are link text.
    pub(super) in_link: bool,
    /// The segments are in a table cell.
    pub(super) in_cell: bool,
}

pub(super) fn push_segments(out: &mut String, line: &[Segment<'_>], edges: &Edges) {
    for (index, segment) in line.iter().enumerate() {
        match segment {
            Segment::Text(text) => {
                let before = match index.checked_sub(1).and_then(|i| line.get(i)) {
                    Some(segment) => segment.last(),
                    None => edges.before,
                };
                let after = match line.get(index + 1) {
                    Some(segment) => segment.first(),
                    None => edges.after,
                };
                let context = Context {
                    before,
                    after,
                    line_start: if index == 0 { edges.line_start } else { None },
                    heading_end: edges.heading && index + 1 == line.len(),
                    in_link: edges.in_link,
                };
                escape::push_text(out, text, &context);
            }
            Segment::Code(code) => push_code(out, code),
            Segment::Image(image) => push_image(out, image),
            Segment::Link(link) => {
                push_link(
                    out,
                    link,
                    index == 0 && edges.paragraph_start,
                    edges.in_cell,
                );
            }
            Segment::Mark(mark) => out.push_str(mark),
        }
    }
}

/// Writes a link: `[text](destination "title")`, or `<url>` as an autolink. `paragraph_start`
/// says that it starts a paragraph, `in_cell` that it is in a table cell.
fn push_link(out: &mut String, link: &Link, paragraph_start: bool, in_cell: bool) {
    if let Some(autolink) = &link.autolink {
        out.push('<');
        out.push_str(autolink);
        out.push('>');
        return;
    }
    // At the start of a paragraph, `[label]:` starts a link reference definition. Text escapes
    // every `]` in link text, but code cannot; where a `]` in code would be followed by `:`, the
    // code is written as escaped text in `<code>` tags.
    let code_as_html = (paragraph_start && starts_definition(&link.content))
        || (in_cell && has_escaped_pipe(&link.content));
    let mut text = Vec::new();
    for token in emphasis::layout(&link.content, [Some('['), Some(']')], false) {
        push_token(&mut text, &link.content, token, code_as_html);
    }
    out.push('[');
    let edges = Edges {
        before: Some('['),
        after: Some(']'),
        line_start: None,
        paragraph_start: false,
        heading: false,
        in_link: true,
        in_cell: false,
    };
    push_segments(out, &text, &edges);
    out.push_str("](");
    link::push_destination(out, &link.destination);
    if let Some(title) = &link.title {
        out.push_str(" \"");
        link::push_title(out, title);
        out.push('"');
    }
    out.push(')');
}

/// Writes an image: `![alt](source "title")`. The alt text is escaped as link text is.
fn push_image(out: &mut String, image: &Image) {
    out.push_str("![");
    let context = Context {
        before: Some('['),
        after: Some(']'),
        line_start: None,
        heading_end: false,
        in_link: true,
    };
    escape::push_text(out, &image.alt, &context);
    out.push_str("](");
    link::push_destination(out, &image.source);
    if let Some(title) = &image.title {
        out.push_str(" \"");
        link::push_title(out, title);
        out.push('"');
    }
    out.push(')');
}

/// Whether the first `]` in link text, which only code leaves unescaped, is followed by `:`.
/// Code spans in a row count as one, as they may be written as one.
fn starts_definition(content: &[Inline]) -> bool {
    let mut after_bracket = false;
    for item in content {
        match item {
            Inline::Code(code, _) if after_bracket => return code.starts_with(':'),
            Inline::Code(code, _) => {
                if let Some(at) = code.find(']') {
                    match code.get(at + 1..) {
                        Some("") | None => after_bracket = true,
                        Some(rest) => return rest.starts_with(':'),
                    }
                }
            }
            _ if after_bracket => return false,
            _ => {}
        }
    }
    false
}

/// What the line is made of, counting the `*` of emphasis; a code span or an HTML tag on it,
/// or the backslash of a hard break at its end, rules out every special shape.
fn line_shape(line: &[Segment<'_>], broken: bool) -> LineShape {
    let only = |allowed: &str| {
        !broken
            && line.iter().all(|segment| match segment {
                Segment::Text(text) => text.chars().all(|ch| allowed.contains(ch)),
                Segment::Mark(mark) => mark.chars().all(|ch| allowed.contains(ch)),
                Segment::Code(_) | Segment::Link(_) | Segment::Image(_) => false,
            })
    };
    let has_dash = || {
        line.iter().any(|segment| match segment {
            Segment::Text(text) => text.contains('-'),
            _ => false,
        })
    };
    LineShape {
        rule_like: only("-=*_ "),
        delimiter_row_like: only("-:| \t") && has_dash(),
    }
}

/// Writes a code span. The fence is one backtick longer than the longest run of backticks in
/// the content. A space pads each side when the content starts or ends with a backtick, which
/// would join the fence, or starts and ends with a space, one of which CommonMark would strip.
fn push_code(out: &mut String, code: &str) {
    let longest = code.split(|ch| ch != '`').map(str::len).max().unwrap_or(0);
    let pad = code.starts_with('`')
        || code.ends_with('`')
        || (code.starts_with(' ') && code.ends_with(' ') && code.bytes().any(|b| b != b' '));
    for _ in 0..=longest {
        out.push('`');
    }
    if pad {
        out.push(' ');
    }
    out.push_str(code);
    if pad {
        out.push(' ');
    }
    for _ in 0..=longest {
        out.push('`');
    }
}
