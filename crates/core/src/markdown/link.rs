//! Links and images: grouping link text into links, autolinks, and writing destinations and
//! titles.

use std::borrow::Cow;
use std::fmt::Write as _;

use super::escape::starts_reference;
use super::{Inline, Style, Styles};

/// How deeply parentheses in a destination may nest and still be written raw. CommonMark lets
/// renderers set a limit; cmark and comrak allow 32.
const MAX_PARENTHESIS_DEPTH: usize = 32;

/// A link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Link {
    /// The link text. It has no hard breaks and no links.
    pub(crate) content: Vec<Inline>,
    /// The destination, before the escaping that writing it needs.
    pub(crate) destination: String,
    pub(crate) title: Option<String>,
    /// What goes between `<` and `>` when the link is written as an autolink.
    pub(crate) autolink: Option<String>,
}

/// An image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Image {
    /// The alt text, as plain text on one line.
    pub(crate) alt: String,
    /// The source, before the escaping that writing it needs.
    pub(crate) source: String,
    pub(crate) title: Option<String>,
}

impl Link {
    fn new(content: Vec<Inline>, destination: String, title: Option<String>) -> Link {
        let autolink = autolink(&content, &destination, title.as_deref());
        Link {
            content,
            destination,
            title,
            autolink,
        }
    }
}

/// Moves each run of items in one link into a [`Link`]. The styles that every item of a link has
/// go around it; the others stay inside. `targets` holds each link's destination and title, the
/// first for link id 1.
pub(super) fn group(items: Vec<Inline>, targets: &[(String, Option<String>)]) -> Vec<Inline> {
    if items.iter().all(|item| item.styles().link().is_none()) {
        return items;
    }
    let mut grouped = Vec::with_capacity(items.len());
    let mut items = items.into_iter().peekable();
    while let Some(item) = items.next() {
        let Some(id) = item.styles().link() else {
            grouped.push(item);
            continue;
        };
        let mut content = vec![item];
        while let Some(item) = items.next_if(|item| item.styles().link() == Some(id)) {
            content.push(item);
        }
        let around = content
            .iter()
            .map(Inline::styles)
            .reduce(Styles::intersection)
            .unwrap_or_default()
            .with_link(None);
        for item in &mut content {
            if let Some(styles) = item.styles_mut() {
                *styles = styles.difference(around);
            }
        }
        let index = usize::try_from(id.get() - 1).unwrap_or(usize::MAX);
        let Some((destination, title)) = targets.get(index).cloned() else {
            grouped.extend(content);
            continue;
        };
        grouped.push(Inline::Link(
            Box::new(Link::new(content, destination, title)),
            around,
        ));
        // Links that touch, as in menus laid out by style sheets, are separated by a space, with
        // the formatting the two have in common; a footnote mark, raised or lowered, stays on
        // its word.
        if let Some(next) = items.peek()
            && next.styles().link().is_some()
            && !next.styles().contains(Style::Superscript)
            && !next.styles().contains(Style::Subscript)
        {
            let styles = around.intersection(next.styles().with_link(None));
            grouped.push(Inline::Text(" ".to_owned(), styles));
        }
    }
    grouped
}

/// The query parameters that only track where a visit came from, by exact lowercase name.
const TRACKING_PARAMETERS: [&str; 23] = [
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "utm_id",
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "igshid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "yclid",
    "twclid",
    "ttclid",
    "li_fat_id",
];

/// The URL without tracking parameters. The other parameters keep their order and encoding;
/// the `?` goes when none is left.
pub(crate) fn without_tracking(url: &str) -> Cow<'_, str> {
    let (before_fragment, fragment) = match url.split_once('#') {
        Some((before, fragment)) => (before, Some(fragment)),
        None => (url, None),
    };
    let Some((path, query)) = before_fragment.split_once('?') else {
        return Cow::Borrowed(url);
    };
    let tracking = |pair: &str| {
        let name = pair.split_once('=').map_or(pair, |(name, _)| name);
        TRACKING_PARAMETERS.contains(&name)
    };
    if !query.split('&').any(tracking) {
        return Cow::Borrowed(url);
    }
    let kept: Vec<&str> = query.split('&').filter(|pair| !tracking(pair)).collect();
    let mut out = String::from(path);
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    Cow::Owned(out)
}

/// The autolink form of a link, if it has one: its text is its absolute `http` or `https` URL,
/// or the email address of its `mailto:` URL, and it has no title. Formatting around the whole
/// text stays outside the link; text with formatting of its own, code included, keeps the
/// normal form, which shows it.
fn autolink(content: &[Inline], destination: &str, title: Option<&str>) -> Option<String> {
    if title.is_some() {
        return None;
    }
    let scheme = |name: &str| {
        destination
            .get(..name.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
    };
    let shown = if scheme("http://") || scheme("https://") {
        destination
    } else {
        destination
            .get("mailto:".len()..)
            .filter(|&address| scheme("mailto:") && is_email_address(address))?
    };
    // The text, piece by piece, without formatting.
    let mut rest = shown;
    let shows = content.iter().all(|item| match item {
        Inline::Text(piece, styles) if *styles == Styles::default() => {
            rest.strip_prefix(piece.as_str()).is_some_and(|after| {
                rest = after;
                true
            })
        }
        _ => false,
    });
    // Autolinks take no backslash escapes, and renderers decode character references in them.
    let plain = !shown
        .bytes()
        .any(|b| b <= b' ' || matches!(b, 0x7f | b'<' | b'>'))
        && !shown
            .match_indices('&')
            .any(|(at, _)| starts_reference(shown.get(at + 1..).unwrap_or_default().as_bytes()));
    (shows && rest.is_empty() && plain).then(|| shown.to_owned())
}

/// Whether `address` has the syntax of an email autolink in CommonMark.
fn is_email_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    let label = |label: &str| {
        let bytes = label.as_bytes();
        (1..=63).contains(&bytes.len())
            && bytes
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || b == b'-')
            && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
    };
    !local.is_empty()
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b))
        && domain.split('.').all(label)
}

/// Writes a link destination. Spaces, control characters, `<` and `>` are percent-encoded. It is
/// written raw when its parentheses are balanced, and between `<` and `>` otherwise.
pub(super) fn push_destination(out: &mut String, destination: &str) {
    let encoded = percent_encode(destination);
    let angle = !balanced(&encoded);
    if angle {
        out.push('<');
    }
    push_escaped(out, &encoded, false, angle);
    if angle {
        out.push('>');
    }
}

/// Writes a link title, without its quotation marks.
pub(super) fn push_title(out: &mut String, title: &str) {
    push_escaped(out, title, true, true);
}

/// Writes `text` with a backslash before each `"` if `quote`, and before each backslash that is
/// followed by ASCII punctuation or ends the text. An `&` that starts a character reference is
/// written as `&amp;`: cmark and comrak decode references before backslash escapes here, so
/// `\&` would not keep one. When `closed`, a delimiter that only a renderer's scanner finds
/// follows the text: they take the longest match there, so a final `\\` would let a title run
/// on to the next quotation mark, and a final backslash is written as `&#92;` instead.
fn push_escaped(out: &mut String, text: &str, quote: bool, closed: bool) {
    let bytes = text.as_bytes();
    let mut written = 0;
    for (at, &b) in bytes.iter().enumerate() {
        let rest = bytes.get(at + 1..).unwrap_or_default();
        let replacement = match b {
            b'"' if quote => "\\\"",
            b'\\' if rest.is_empty() && closed => "&#92;",
            b'\\' if rest.first().is_none_or(u8::is_ascii_punctuation) => "\\\\",
            b'&' if starts_reference(rest) => "&amp;",
            _ => continue,
        };
        out.push_str(text.get(written..at).unwrap_or_default());
        out.push_str(replacement);
        written = at + 1;
    }
    out.push_str(text.get(written..).unwrap_or_default());
}

/// `destination` with spaces, control characters, `<` and `>` percent-encoded.
pub(super) fn percent_encode(destination: &str) -> Cow<'_, str> {
    let encode = |b: u8| b <= b' ' || matches!(b, 0x7f | b'<' | b'>');
    if !destination.bytes().any(encode) {
        return Cow::Borrowed(destination);
    }
    let mut encoded = String::with_capacity(destination.len() + 8);
    for ch in destination.chars() {
        match u8::try_from(ch) {
            Ok(b) if encode(b) => {
                let _ = write!(encoded, "%{b:02X}");
            }
            _ => encoded.push(ch),
        }
    }
    Cow::Owned(encoded)
}

/// Whether every parenthesis is closed, in order, and none nests deeper than renderers allow.
fn balanced(destination: &str) -> bool {
    let mut depth = 0usize;
    for b in destination.bytes() {
        match b {
            b'(' => {
                depth += 1;
                if depth > MAX_PARENTHESIS_DEPTH {
                    return false;
                }
            }
            b')' => match depth.checked_sub(1) {
                Some(less) => depth = less,
                None => return false,
            },
            _ => {}
        }
    }
    depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn destination(url: &str) -> String {
        let mut out = String::new();
        push_destination(&mut out, url);
        out
    }

    #[test]
    fn only_web_and_mailto_links_become_autolinks() {
        let text = |text: &str| vec![Inline::Text(text.to_owned(), Styles::default())];
        assert_eq!(
            autolink(&text("https://ex.com/"), "https://ex.com/", None).as_deref(),
            Some("https://ex.com/")
        );
        assert_eq!(
            autolink(&text("a@ex.com"), "mailto:a@ex.com", None).as_deref(),
            Some("a@ex.com")
        );
        // An address after seven characters of another scheme is no email link.
        assert_eq!(autolink(&text("a@ex.com"), "tel:123a@ex.com", None), None);
        assert_eq!(
            autolink(&text("a@ex.com"), "mailto:a@ex.com", Some("t")),
            None
        );
    }

    #[test]
    fn destinations_are_raw_when_their_parentheses_balance() {
        assert_eq!(destination("https://ex.com/a_(b)"), "https://ex.com/a_(b)");
        assert_eq!(destination("https://ex.com/a)b"), "<https://ex.com/a)b>");
        assert_eq!(destination("https://ex.com/a(b"), "<https://ex.com/a(b>");
        assert_eq!(destination(")("), "<)(>");
        let deep = format!("{}{}", "(".repeat(33), ")".repeat(33));
        assert_eq!(destination(&deep), format!("<{deep}>"));
        assert_eq!(destination("a)b\\"), "<a)b&#92;>");
        assert_eq!(destination("a(b)\\"), "a(b)\\\\");
    }

    #[test]
    fn destinations_are_encoded_and_escaped() {
        assert_eq!(destination("a b<c>\u{1}"), "a%20b%3Cc%3E%01");
        assert_eq!(destination("a\\*b\\c\\"), "a\\\\*b\\c\\\\");
        assert_eq!(destination("?a&copy;&b=1&#1;"), "?a&amp;copy;&b=1&amp;#1;");
    }

    #[test]
    fn titles_escape_quotes_and_backslashes() {
        let title = |title: &str| {
            let mut out = String::new();
            push_title(&mut out, title);
            out
        };
        assert_eq!(
            title("a \"b\" \\ c\\\" &amp;"),
            "a \\\"b\\\" \\ c\\\\\\\" &amp;amp;"
        );
        assert_eq!(title("c\\"), "c&#92;");
    }

    #[test]
    fn email_addresses_follow_commonmark() {
        for valid in ["a@b", "a.b+c@ex.com", "*@a", "1@a-b.c"] {
            assert!(is_email_address(valid), "{valid}");
        }
        for invalid in [
            "a", "@b", "a@", "a@-b", "a@b-", "a@b..c", "a b@c", "a@b_c", "a@b?x",
        ] {
            assert!(!is_email_address(invalid), "{invalid}");
        }
    }
}
