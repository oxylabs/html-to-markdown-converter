//! URLs: the document's base URL, and the destinations of links.
//!
//! Parsing and resolution follow the WHATWG URL Standard (the `url` crate), without IDNA: a host
//! name with non-ASCII letters is kept as written. The parser rejects such a host, so while a URL
//! is parsed an ASCII stand-in takes its place, and the written host is put back afterwards.

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use url::{Host, Position, Url};

use crate::dom::{Dom, NodeId, NodeKind};

/// The stand-ins for a host with non-ASCII letters: one in the base URL, one in the reference.
const BASE_HOST: &str = "base.idn.invalid";
const REFERENCE_HOST: &str = "reference.idn.invalid";

/// An absolute `http` or `https` URL that relative references resolve against.
#[derive(Clone)]
pub(crate) struct Base {
    /// The URL, with [`BASE_HOST`] in place of a host with non-ASCII letters.
    url: Url,
    /// That host as written.
    host: Option<String>,
}

impl Base {
    /// Parses the page's URL: an absolute `http` or `https` URL with a host, and no whitespace or
    /// control character anywhere.
    pub(crate) fn parse(url: &str) -> Option<Base> {
        if url.bytes().any(|b| b <= b' ' || b == 0x7f) {
            return None;
        }
        let (stood_in, host) = stand_in(url, BASE_HOST)?;
        let parsed = Url::parse(&stood_in).ok()?;
        (is_http(&parsed) && parsed.has_host()).then(|| Base {
            url: parsed,
            host: host.map(str::to_owned),
        })
    }

    /// The top-level domain in lower-case ASCII, without a period, as the encoding detector
    /// takes it; `None` for an IP address or a top-level domain with non-ASCII letters.
    pub(crate) fn top_level_domain(&self) -> Option<String> {
        let host = match (&self.host, self.url.host()) {
            (Some(host), _) => host.as_str(),
            (None, Some(Host::Domain(host))) => host,
            _ => return None,
        };
        let label = host.trim_end_matches('.').rsplit('.').next()?;
        (!label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .then(|| label.to_ascii_lowercase())
    }
}

/// The page's URL without a user name or password (`https://user:pw@host/` gives
/// `https://host/`), which would otherwise be copied into the metadata and every link made
/// absolute. A URL of a special scheme (`http`, `https`, `ftp`, `ws`, `wss`) may have any number
/// of slashes and backslashes before its authority, as the URL standard reads it
/// (`https:user:pw@host/` gives `https://host/` too). A URL without credentials stays as written.
pub(crate) fn without_credentials(url: &str) -> Cow<'_, str> {
    let mut written = written_without_credentials(url);
    if let Cow::Borrowed(_) = written {
        // The parser trims the URL and drops tabs and newlines first, which can make an
        // authority of what did not read as one.
        if let Cow::Owned(cleaned) = written_without_credentials(&clean(trim(url))) {
            written = Cow::Owned(cleaned);
        }
    }
    // The URL parser has the last word: if it still reads a user name or password, its own
    // serialization without them is given.
    let reparsed = {
        let cleaned = clean(trim(&written));
        stand_in(&cleaned, BASE_HOST).and_then(|(stood_in, host)| {
            let mut parsed = Url::parse(&stood_in).ok()?;
            if parsed.username().is_empty() && parsed.password().is_none() {
                return None;
            }
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            Some(serialize(&parsed, None, host))
        })
    };
    reparsed.map_or(written, Cow::Owned)
}

/// `url` as a message may show it: its user name and password, as far as it may have any,
/// replaced by `***`, and the rest as written (`https:///user:pw@host/` gives
/// `https:///***@host/`). The user information starts after the scheme and its slashes, or after
/// `//` when the scheme is mistyped (`https//user:pw@host/`). A password may also hold a
/// character that ends the authority (`/`, `?`, `#` or `\`), so that the parser reads part of it
/// as the host, a port or the path, or cannot read the URL at all: when the URL has a `:` before
/// its last `@`, or a URL with a scheme cannot be parsed, everything from the start of its
/// authority to that `@` is hidden. Otherwise an `@` in the authority hides what is before it.
/// Anything else, a file path included, stays as written.
pub(crate) fn shown(url: &str) -> String {
    hidden_user(url).unwrap_or_else(|| url.to_owned())
}

/// [`shown`], when it hides anything.
fn hidden_user(url: &str) -> Option<String> {
    let Some((start, has_scheme)) = authority_start(url) else {
        return hidden_mistyped_user(url);
    };
    let rest = url.get(start..)?;
    let last = rest.rfind('@')?;
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let in_authority = rest.get(..end)?.rfind('@');
    let cleaned = clean(trim(url));
    let parsed = if host_may_have_non_ascii(&cleaned) {
        None
    } else {
        Url::parse(&cleaned).ok()
    };
    let at = if rest.get(..last)?.contains(':') {
        last
    } else if let Some(at) = in_authority {
        at
    } else if parsed.is_none() && has_scheme {
        last
    } else {
        return None;
    };
    Some(format!("{}***{}", url.get(..start)?, rest.get(at..)?))
}

/// [`shown`] of text with no authority to be found, as a mistyped URL may be written
/// (`user:pw@host/`, `htps:user:pw@host/`, a tab in the scheme): everything before the last `@`
/// is hidden when a `:` comes before it, unless that is a Windows drive's or `mailto:`'s.
fn hidden_mistyped_user(url: &str) -> Option<String> {
    let text = url.trim_start_matches(|ch: char| ch <= ' ' || ch.is_whitespace());
    let lead = url.len() - text.len();
    let last = text.rfind('@')?;
    let before = text.get(..last)?;
    let drive = matches!(before.as_bytes(), [letter, b':', _, ..] if letter.is_ascii_alphabetic());
    let mailto = before
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("mailto:"));
    let colons = before.get(if drive { 2 } else { 0 }..)?;
    (colons.contains(':') && !mailto).then(|| {
        format!(
            "{}***{}",
            url.get(..lead).unwrap_or_default(),
            text.get(last..).unwrap_or_default()
        )
    })
}

/// Where the authority of `url` may start, and whether `url` has a scheme: after the scheme and
/// any slashes and backslashes, for a scheme whose URLs the parser always gives one, or another
/// one followed by a slash; or else after the first `//`.
fn authority_start(url: &str) -> Option<(usize, bool)> {
    let lead = url.len() - url.trim_start_matches(|ch| matches!(ch, '\0'..=' ')).len();
    let trimmed = url.get(lead..)?;
    let Some(colon) = scheme_end(trimmed) else {
        return url.find("//").map(|at| (at + 2, false));
    };
    let scheme = trimmed.get(..colon)?;
    let after = trimmed.get(colon + 1..)?;
    let slashes = after.len() - after.trim_start_matches(['/', '\\']).len();
    let special = ["http", "https", "ftp", "ws", "wss"]
        .iter()
        .any(|name| scheme.eq_ignore_ascii_case(name));
    // A one-letter scheme is a Windows drive.
    let other = colon > 1 && after.starts_with('/');
    (special || other).then_some((lead + colon + 1 + slashes, true))
}

/// [`without_credentials`] as read from the text alone.
fn written_without_credentials(url: &str) -> Cow<'_, str> {
    let (scheme, rest) = match scheme_end(url) {
        Some(colon) => {
            let scheme = url.get(..colon).unwrap_or_default();
            let after = url.get(colon + 1..).unwrap_or_default();
            let authority = after.trim_start_matches(['/', '\\']);
            let two_slashes = after.starts_with("//") && after.len() - authority.len() == 2;
            let special = ["http", "https", "ftp", "ws", "wss"]
                .iter()
                .any(|name| scheme.eq_ignore_ascii_case(name));
            if !two_slashes && !special {
                return url.into();
            }
            (scheme, authority)
        }
        None => match url.split_once("://") {
            Some(parts) => parts,
            None => return url.into(),
        },
    };
    // A backslash ends the authority too: page URLs are http(s), where the URL standard reads
    // it as a slash.
    let authority_end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(authority_end);
    match authority.rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://{host}{path}").into(),
        None => url.into(),
    }
}

/// The work one conversion may spend resolving URLs against the base, shared by everything that
/// resolves them (the metadata and the Markdown): each resolution costs the base's length, as it
/// copies the base, whether or not its result is used. Once spent, the rest of the page is
/// written as if it had no base, so a long base with many short relative URLs cannot make the
/// output or the time grow with their product. The real test pages use at most a fifth of it.
#[derive(Clone)]
pub(crate) struct Budget(Rc<BudgetState>);

struct BudgetState {
    left: Cell<usize>,
    spent: Cell<bool>,
}

impl Budget {
    /// The budget for an input of `input_bytes`: twice its size, and 1 MiB more.
    pub(crate) fn for_input(input_bytes: usize) -> Budget {
        Budget(Rc::new(BudgetState {
            left: Cell::new(input_bytes.saturating_mul(2).saturating_add(1 << 20)),
            spent: Cell::new(false),
        }))
    }

    /// Takes `cost` from the budget; `false`, from then on, once it does not hold that much.
    fn take(&self, cost: usize) -> bool {
        let state = &self.0;
        if state.spent.get() {
            return false;
        }
        match state.left.get().checked_sub(cost) {
            Some(left) => {
                state.left.set(left);
                true
            }
            None => {
                state.spent.set(true);
                false
            }
        }
    }

    /// Whether the budget ran out, so relative URLs from then on were kept as written.
    pub(crate) fn spent(&self) -> bool {
        self.0.spent.get()
    }
}

/// The document's base URL: the `href` of the first `<base>` element that has one, resolved
/// against the page's URL, or the page's URL. Only an `http` or `https` URL can be the base.
/// Resolving the `href` takes from `budget`.
pub(crate) fn document_base(dom: &Dom, page: Option<&str>, budget: &Budget) -> Option<Base> {
    let page = page.and_then(Base::parse);
    let Some(href) = base_href(dom) else {
        return page;
    };
    let cleaned = clean(href);
    let Some((reference, reference_host)) = stand_in(&cleaned, REFERENCE_HOST) else {
        return page;
    };
    let resolved = match &page {
        Some(page) if budget.take(page.url.as_str().len()) => page.url.join(&reference),
        Some(_) => return page,
        None => Url::parse(&reference),
    };
    match resolved {
        Ok(url) if is_http(&url) => {
            let page_host = page.as_ref().and_then(|page| page.host.as_deref());
            Base::parse(&serialize(&url, reference_host, page_host)).or(page)
        }
        _ => page,
    }
}

/// The `href` of the first `<base>` element, in tree order, that has one.
fn base_href(dom: &Dom) -> Option<&str> {
    let is_base = |id: NodeId| {
        dom.element(id)
            .filter(|element| element.html_name().is_some_and(|name| &**name == "base"))
            .and_then(|element| element.attr("href"))
    };
    // Most documents have none, and looking through the nodes in the order they were made is
    // quicker than walking the tree.
    if !dom.ids().any(|id| is_base(id).is_some()) {
        return None;
    }
    let mut next = Some(NodeId::DOCUMENT);
    while let Some(id) = next {
        if let Some(href) = is_base(id) {
            return Some(href);
        }
        let descend = matches!(dom.node(id).kind, NodeKind::Document | NodeKind::Element(_));
        next = dom.next_in(NodeId::DOCUMENT, id, descend);
    }
    None
}

/// What a link's `href` comes to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    /// The URL to write.
    Url(String),
    /// A relative reference, kept as written because there is no base URL.
    Unresolved(String),
    /// A URL whose scheme links may not have, such as `javascript:`.
    Unsafe,
    /// Empty, or not a URL.
    Invalid,
}

/// Resolves link destinations against the document's base URL, within the conversion's
/// [`Budget`]; copies share it.
#[derive(Clone)]
pub(crate) struct Resolver {
    base: Option<Base>,
    /// A base that no reference names: a reference that resolves against it to what it parses
    /// to alone is absolute.
    probe: Option<Url>,
    budget: Budget,
}

impl Resolver {
    pub(crate) fn new(base: Option<Base>, budget: Budget) -> Resolver {
        Resolver {
            base,
            probe: Url::parse("https://probe.invalid/probe/").ok(),
            budget,
        }
    }

    /// Whether the budget ran out, so relative URLs from then on were kept as written.
    pub(crate) fn budget_spent(&self) -> bool {
        self.budget.spent()
    }

    /// The destination of a link with this `href`: an `http`, `https`, `mailto`, `tel` or `ftp`
    /// URL. Fragment-only references are kept as written; absolute URLs are kept as written too,
    /// unless they have whitespace, a control character, `<`, `>` or `\`; resolved references
    /// are serialized.
    pub(crate) fn link(&self, href: &str) -> Destination {
        self.resolve(href, &["http", "https", "mailto", "tel", "ftp"], true)
    }

    /// The URL of an image or media source: an `http` or `https` URL, written as [`link`]
    /// writes it. A fragment-only reference is not a source.
    ///
    /// [`link`]: Resolver::link
    pub(crate) fn source(&self, src: &str) -> Destination {
        self.resolve(src, &["http", "https"], false)
    }

    /// Resolves `value` against the base, allowing only `schemes`; a bare fragment is kept only
    /// when `fragments`.
    fn resolve(&self, value: &str, schemes: &[&str], fragments: bool) -> Destination {
        let trimmed = trim(value);
        if trimmed.is_empty() {
            return Destination::Invalid;
        }
        let cleaned = clean(trimmed);
        if cleaned.starts_with('#') {
            return if fragments {
                Destination::Url(cleaned.into_owned())
            } else {
                Destination::Invalid
            };
        }
        let Some((reference, reference_host)) = stand_in(&cleaned, REFERENCE_HOST) else {
            return Destination::Invalid;
        };
        // Once the budget is spent, the page has no base.
        let mut base = self.base.as_ref().filter(|_| !self.budget.spent());
        let Some(against) = base.map(|base| &base.url).or(self.probe.as_ref()) else {
            return Destination::Invalid;
        };
        let (url, absolute) = match Url::parse(&reference) {
            // A URL with another scheme than the base's, or with `//` after its scheme, resolves
            // to itself; only the others need resolving to tell.
            Ok(url)
                if url.scheme() != against.scheme()
                    || reference
                        .split_once(':')
                        .is_some_and(|(_, rest)| rest.starts_with("//")) =>
            {
                (url, true)
            }
            alone => {
                let against = match base {
                    Some(page) if self.budget.take(page.url.as_str().len()) => against,
                    Some(_) => {
                        base = None;
                        let Some(probe) = self.probe.as_ref() else {
                            return Destination::Invalid;
                        };
                        probe
                    }
                    None => against,
                };
                match against.join(&reference) {
                    Ok(url) => {
                        let absolute = alone.as_ref() == Ok(&url);
                        (url, absolute)
                    }
                    Err(_) => return Destination::Invalid,
                }
            }
        };
        if !schemes.contains(&url.scheme()) {
            return Destination::Unsafe;
        }
        if absolute
            && !trimmed
                .bytes()
                .any(|b| b <= b' ' || matches!(b, 0x7f | b'<' | b'>' | b'\\'))
        {
            return Destination::Url(trimmed.to_owned());
        }
        match base {
            Some(base) => Destination::Url(serialize(&url, reference_host, base.host.as_deref())),
            None if absolute => Destination::Url(serialize(&url, reference_host, None)),
            None => Destination::Unresolved(cleaned.into_owned()),
        }
    }
}

fn is_http(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// Without leading and trailing C0 controls and spaces, as the URL parser takes it.
fn trim(value: &str) -> &str {
    value.trim_matches(|ch| matches!(ch, '\0'..=' '))
}

/// Without tabs and newlines, which the URL parser removes.
fn clean(value: &str) -> Cow<'_, str> {
    if value.contains(['\t', '\n', '\r']) {
        Cow::Owned(value.replace(['\t', '\n', '\r'], ""))
    } else {
        Cow::Borrowed(value)
    }
}

/// `url` with [`REFERENCE_HOST`] or [`BASE_HOST`] replaced by the host it stands in for.
fn serialize(url: &Url, reference_host: Option<&str>, base_host: Option<&str>) -> String {
    let host = match url.host_str() {
        Some(REFERENCE_HOST) => reference_host,
        Some(BASE_HOST) => base_host,
        _ => None,
    };
    match host {
        Some(host) => format!(
            "{}{host}{}",
            &url[..Position::BeforeHost],
            &url[Position::AfterHost..]
        ),
        None => url.as_str().to_owned(),
    }
}

/// `url` with `stand_in` in place of its host when the host has non-ASCII letters, and that
/// host as written; `None` when the URL parser could still find a host with non-ASCII letters
/// (written percent-encoded, with a forbidden character, or without `//` after `http:`). Such a
/// host would fail to parse anyway, as international domain names are not supported; it never
/// reaches the parser, whose IDNA back end asserts on it in debug builds.
fn stand_in<'a>(url: &'a str, stand_in: &str) -> Option<(Cow<'a, str>, Option<&'a str>)> {
    let host = authority_host(url).and_then(|range| Some((url.get(range.clone())?, range)));
    let replaced = match host {
        Some((host, range)) if !host.is_ascii() && host.chars().all(allowed_in_host) => {
            let before = url.get(..range.start).unwrap_or_default();
            let after = url.get(range.end..).unwrap_or_default();
            (Cow::Owned(format!("{before}{stand_in}{after}")), Some(host))
        }
        _ => (Cow::Borrowed(url), None),
    };
    (!host_may_have_non_ascii(&replaced.0)).then_some(replaced)
}

/// Parses an absolute URL, unless the URL parser could find a host with non-ASCII letters in
/// it (see [`host_may_have_non_ascii`]): such a URL would fail to parse anyway.
#[cfg(any(feature = "fetch", test))]
pub(crate) fn parse(url: &str) -> Option<Url> {
    if host_may_have_non_ascii(url) {
        return None;
    }
    Url::parse(url).ok()
}

/// Whether the URL parser could find a host with non-ASCII letters in `url`: written so,
/// percent-encoded, or after slashes it reads as an authority. International domain names are
/// not supported, so such a host fails to parse; it must never reach the parser, whose IDNA back
/// end asserts on it in debug builds.
pub(crate) fn host_may_have_non_ascii(url: &str) -> bool {
    loose_host(&clean(trim(url))).is_some_and(has_non_ascii)
}

/// Where the scheme's `:` is, if `url` starts with a scheme.
fn scheme_end(url: &str) -> Option<usize> {
    url.find(':').filter(|&colon| {
        let mut name = url.bytes().take(colon);
        name.next().is_some_and(|b| b.is_ascii_alphabetic())
            && name.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    })
}

/// Where the host is in a URL or reference with an authority (`//` after the scheme, if there
/// is one): after any user information, before any port.
fn authority_host(url: &str) -> Option<Range<usize>> {
    let start = scheme_end(url).map_or(0, |colon| colon + 1);
    let authority_start = start + 2;
    if url.get(start..authority_start) != Some("//") {
        return None;
    }
    let rest = url.get(authority_start..)?;
    let authority_end = authority_start + rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let authority = url.get(authority_start..authority_end)?;
    let host_start = authority_start + authority.rfind('@').map_or(0, |at| at + 1);
    let host = url.get(host_start..authority_end)?;
    Some(host_start..host_start + host.find(':').unwrap_or(host.len()))
}

/// Everything the URL parser might read as a host, found generously: after a scheme it parses
/// hosts of (`http:`, `https:`, `ftp:`, `ws:`, `wss:`, `file:`) and any slashes or backslashes,
/// or after two slashes or backslashes that start a reference; up to the path, query or
/// fragment, and after any user information. A `file:` URL has no user information: its host
/// runs to the path, an `@` included.
fn loose_host(url: &str) -> Option<&str> {
    let (rest, file) = match scheme_end(url) {
        Some(colon) => {
            let scheme = url.get(..colon)?;
            let special = ["http", "https", "ftp", "ws", "wss", "file"]
                .iter()
                .any(|name| scheme.eq_ignore_ascii_case(name));
            if !special {
                return None;
            }
            let rest = url.get(colon + 1..)?.trim_start_matches(['/', '\\']);
            (rest, scheme.eq_ignore_ascii_case("file"))
        }
        None => {
            let rest = url.trim_start_matches(['/', '\\']);
            if url.len() - rest.len() < 2 {
                return None;
            }
            (rest, false)
        }
    };
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    if file {
        return Some(authority);
    }
    authority.rsplit('@').next()
}

/// Whether a host has a non-ASCII character, as written or percent-encoded.
fn has_non_ascii(host: &str) -> bool {
    !host.is_ascii()
        || host.as_bytes().windows(3).any(|window| {
            matches!(window, [b'%', high, low] if matches!(high, b'8'..=b'9' | b'a'..=b'f' | b'A'..=b'F')
                && low.is_ascii_hexdigit())
        })
}

/// Whether a host name may have this character: none of the code points the URL Standard
/// forbids in a domain.
fn allowed_in_host(ch: char) -> bool {
    !(ch.is_ascii_control()
        || matches!(
            ch,
            ' ' | '#' | '%' | '/' | ':' | '<' | '>' | '?' | '@' | '[' | '\\' | ']' | '^' | '|'
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_leave_the_page_url_and_nothing_else_changes() {
        assert_eq!(
            without_credentials("https://u:p@ex.com/a?b=c#d"),
            "https://ex.com/a?b=c#d"
        );
        assert_eq!(without_credentials("https://u@ex.com"), "https://ex.com");
        assert_eq!(
            without_credentials("https://ex.com/a@b"),
            "https://ex.com/a@b"
        );
        assert_eq!(
            without_credentials("https://B\u{fc}cher.de/x"),
            "https://B\u{fc}cher.de/x"
        );
        assert_eq!(without_credentials("not a url"), "not a url");
        // A backslash ends the authority of an http(s) URL, as the URL standard reads it: the
        // host stays the one before it.
        assert_eq!(
            without_credentials("https://ex.com\\@evil.com/"),
            "https://ex.com\\@evil.com/"
        );
        // Without exactly two slashes, an http(s) URL still has an authority.
        for url in [
            "https:u:p@ex.com/a",
            "https:/u:p@ex.com/a",
            "https:///u:p@ex.com/a",
        ] {
            assert_eq!(without_credentials(url), "https://ex.com/a", "{url}");
        }
        for url in ["https:ex.com/a", "mailto:u@ex.com", "news:u@ex.com"] {
            assert_eq!(without_credentials(url), url);
        }
        // The parser reads an authority after any slashes of another special scheme too, and
        // drops a tab; a host with non-ASCII letters is put back as written.
        for (url, expected) in [
            ("ftp:///u:p@ex.com/a", "ftp://ex.com/a"),
            ("ht\ttps:u:p@ex.com/a", "https://ex.com/a"),
            ("ht\ttps:u:p@B\u{fc}cher.de/x", "https://B\u{fc}cher.de/x"),
            (" ws:/u:p@ex.com/a", "ws://ex.com/a"),
        ] {
            assert_eq!(without_credentials(url), expected, "{url:?}");
        }
        // A non-ASCII host the parser would reject never reaches it, credentials or not.
        assert_eq!(
            without_credentials("ht\ttps://B%C3%BCcher.de/x"),
            "ht\ttps://B%C3%BCcher.de/x"
        );
    }

    #[test]
    fn a_url_is_shown_without_anything_that_may_be_a_password() {
        for (url, expected) in [
            // Credentials the URL parser reads, after any number of slashes.
            (
                "https://user:s3cret@example.com/",
                "https://***@example.com/",
            ),
            ("https://user@example.com/", "https://***@example.com/"),
            (
                "https:///user:s3cret@example.com/",
                "https:///***@example.com/",
            ),
            (
                "https:////user:s3cret@example.com/",
                "https:////***@example.com/",
            ),
            (
                "HTTPS:///user:s3cret@example.com/",
                "HTTPS:///***@example.com/",
            ),
            ("https:/user:s3cret@example.com/", "https:/***@example.com/"),
            ("https:user:s3cret@example.com/", "https:***@example.com/"),
            (
                "https:\\\\user:s3cret@example.com/",
                "https:\\\\***@example.com/",
            ),
            (
                " https://user:s3cret@example.com/",
                " https://***@example.com/",
            ),
            (
                "ht\ttps://user:s3cret@example.com/",
                "ht\ttps://***@example.com/",
            ),
            ("https:///user:s3cret@/", "https:///***@/"),
            // Everything to the last `@` may be a password with a `/` in it, which the parser
            // reads as the host and the path.
            ("https://user:s3cret@example.com/a@b", "https://***@b"),
            (
                "https://user:s3@cret/x@example.com/",
                "https://***@example.com/",
            ),
            (
                "https://user@example.com/a@b",
                "https://***@example.com/a@b",
            ),
            (
                "https:///user:s3cret@ex\u{e4}mple.com/",
                "https:///***@ex\u{e4}mple.com/",
            ),
            ("ftp://user:s3cret@example.com/", "ftp://***@example.com/"),
            (
                "https://user:s3cret@exa mple.com/",
                "https://***@exa mple.com/",
            ),
            // A password with a character that ends the authority: the parser reads part of it
            // as the host, a port or the path, or cannot read the URL.
            (
                "https://user:s3/cret@example.com/",
                "https://***@example.com/",
            ),
            (
                "https://user:s3?cret@example.com/",
                "https://***@example.com/",
            ),
            (
                "https://user:s3#cret@example.com/",
                "https://***@example.com/",
            ),
            (
                "https://user:12/s3cret@example.com/",
                "https://***@example.com/",
            ),
            (
                "https:///user:s3/cret@example.com/",
                "https:///***@example.com/",
            ),
            (
                "https://user:s3/cret@exa mple.com/",
                "https://***@exa mple.com/",
            ),
            // Another scheme, or a mistyped one, with user information after its slashes.
            ("sftp://s3cret@example.com/", "sftp://***@example.com/"),
            ("sftp:///s3cret@example.com/", "sftp:///***@example.com/"),
            ("htps:/user:s3cret@example.com/", "htps:/***@example.com/"),
            (
                " https:/user:s3cret@example.com/",
                " https:/***@example.com/",
            ),
            ("https//user:s3cret@example.com/", "https//***@example.com/"),
            (
                "https;//user:s3cret@example.com/",
                "https;//***@example.com/",
            ),
            ("//user:s3cret@example.com/", "//***@example.com/"),
            // Mistyped so that no authority can be found: no slashes, a backslash, a tab in
            // the scheme, or a space the URL standard does not trim.
            ("user:s3cret@example.com/", "***@example.com/"),
            ("htps:user:s3cret@example.com/", "***@example.com/"),
            ("https\\user:s3cret@example.com/", "***@example.com/"),
            ("ht\ttps:/user:s3cret@example.com/", "***@example.com/"),
            ("ht\ntps:user:s3/cret@example.com/", "***@example.com/"),
            (
                "\u{a0}https:/user:s3cret@example.com/",
                "\u{a0}***@example.com/",
            ),
            ("C:\\a:s3cret@example.com/", "***@example.com/"),
        ] {
            assert_eq!(shown(url), expected, "{url:?}");
        }
        for url in [
            "https://example.com/",
            "HTTPS://Example.com",
            "https://example.com/a@b",
            "https://medium.com/@user/post",
            "https://ex.com\\@evil.com/",
            "page.html",
            "C:\\Users\\me@x\\page.html",
            "/home/me@x/page.html",
            "C:/Users/me@x/page.html",
            "C:/me@x/page.html",
            "//server/share/me@x/page.html",
            "file:///home/me@x/page.html",
            "mailto:u@ex.com",
            " page.html ",
        ] {
            assert_eq!(shown(url), url, "{url:?}");
        }
    }

    fn resolver(base: Option<&str>) -> Resolver {
        Resolver::new(
            base.map(|base| Base::parse(base).expect("a valid base")),
            Budget::for_input(0),
        )
    }

    #[test]
    fn past_the_budget_relative_urls_stay_as_written() {
        let base = Base::parse("https://ex.com/a/").expect("a valid base");
        let cost = base.url.as_str().len();
        // Room for one resolution beyond the 1 MiB every budget has.
        let budget = Budget::for_input(0);
        assert!(budget.take((1 << 20) - cost));
        let r = Resolver::new(Some(base), budget);
        assert_eq!(r.link("b"), url("https://ex.com/a/b"));
        assert!(!r.budget_spent());
        // Absolute URLs cost nothing and are kept.
        assert_eq!(r.link("https://other.com/x"), url("https://other.com/x"));
        assert_eq!(r.link("c"), Destination::Unresolved("c".to_owned()));
        assert!(r.budget_spent());
        assert_eq!(r.link("d"), Destination::Unresolved("d".to_owned()));
        assert_eq!(r.link("https://other.com/y"), url("https://other.com/y"));
        assert_eq!(r.link("#top"), url("#top"));
        // Copies share the budget.
        assert_eq!(
            r.clone().source("e.png"),
            Destination::Unresolved("e.png".to_owned())
        );
    }

    fn url(value: &str) -> Destination {
        Destination::Url(value.to_owned())
    }

    #[test]
    fn the_page_url_must_be_absolute_http_with_a_host() {
        for valid in [
            "https://ex.com/",
            "http://ex.com:8080/a?b#c",
            "https://bücher.de/",
        ] {
            assert!(Base::parse(valid).is_some(), "{valid}");
        }
        for invalid in [
            "ex.com",
            "/a",
            "ftp://ex.com/",
            "https://exa mple.com/",
            " https://ex.com/",
            "https://ex.com:99999/",
            "https://[::1/",
            "https://ex.com/\t",
        ] {
            assert!(Base::parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn references_resolve_against_the_base() {
        let r = resolver(Some("https://ex.com/a/page"));
        assert_eq!(r.link("../x"), url("https://ex.com/x"));
        assert_eq!(r.link("//cdn.ex.com/y"), url("https://cdn.ex.com/y"));
        assert_eq!(r.link("https:x"), url("https://ex.com/a/x"));
        assert_eq!(r.link(" b\tc "), url("https://ex.com/a/bc"));
        assert_eq!(r.link("#top"), url("#top"));
        assert_eq!(r.link("  "), Destination::Invalid);
        // A resolved reference is serialized as the URL Standard says: `^` is percent-encoded
        // in the path, but not in the query or the fragment.
        assert_eq!(r.link("x^y?q=^#^"), url("https://ex.com/a/x%5Ey?q=^#^"));
    }

    #[test]
    fn absolute_urls_are_kept_as_written_when_they_can_be() {
        let r = resolver(None);
        assert_eq!(
            r.link("HTTPS://Ex.com/a/../b"),
            url("HTTPS://Ex.com/a/../b")
        );
        assert_eq!(r.link("https://ex.com/a^b"), url("https://ex.com/a^b"));
        assert_eq!(r.link("https://ex.com/a b"), url("https://ex.com/a%20b"));
        assert_eq!(r.link("https://ex.com\\x"), url("https://ex.com/x"));
        assert_eq!(r.link("mailto:a@ex.com"), url("mailto:a@ex.com"));
    }

    #[test]
    fn without_a_base_relative_references_are_kept() {
        let r = resolver(None);
        assert_eq!(r.link("/x"), Destination::Unresolved("/x".to_owned()));
        assert_eq!(
            r.link("https:x"),
            Destination::Unresolved("https:x".to_owned())
        );
        assert_eq!(r.link("//exa mple.com/"), Destination::Invalid);
    }

    #[test]
    fn only_some_schemes_are_safe() {
        let r = resolver(Some("https://ex.com/"));
        for unsafe_url in [
            "javascript:x",
            "java\tscript:x",
            "data:,x",
            "file:///x",
            "about:blank",
        ] {
            assert_eq!(r.link(unsafe_url), Destination::Unsafe, "{unsafe_url}");
        }
        assert_eq!(r.link("ftp://ex.com/f"), url("ftp://ex.com/f"));
        assert_eq!(r.link("tel:+1"), url("tel:+1"));
        assert_eq!(r.source("mailto:a@ex.com"), Destination::Unsafe);
        assert_eq!(r.source("#x"), Destination::Invalid);
        assert_eq!(r.source("/i.png"), url("https://ex.com/i.png"));
    }

    #[test]
    fn hosts_with_non_ascii_letters_are_kept_as_written() {
        let r = resolver(Some("https://bücher.de/a/"));
        assert_eq!(r.link("x y"), url("https://bücher.de/a/x%20y"));
        assert_eq!(r.link("//日本.jp/z"), url("https://日本.jp/z"));
        assert_eq!(r.link("https://ü.de/ü"), url("https://ü.de/ü"));
        assert_eq!(
            r.link("https://u:p@ü.de:81/ a"),
            url("https://u:p@ü.de:81/%20a")
        );
        assert_eq!(r.link("https://exa mple.ü/"), Destination::Invalid);
    }

    #[test]
    fn a_file_url_host_runs_to_the_path() {
        // A file URL has no user information: everything before its path is the host, an `@`
        // too, so a host with non-ASCII letters before an `@` never reaches the parser either.
        for r in [resolver(None), resolver(Some("https://ex.com/"))] {
            for href in [
                "file://Bü@ex.com/",
                "FILE:\\\\aÜB@ex.com/x",
                "file:/\\þD@e0.com/",
            ] {
                assert_eq!(r.link(href), Destination::Invalid, "{href}");
                assert_eq!(r.source(href), Destination::Invalid, "{href}");
            }
        }
        // As written, anything before an `@` could be credentials, so it goes.
        assert_eq!(without_credentials("file://Bü@ex.com/"), "file://ex.com/");
        assert_eq!(without_credentials("file:\\\\Bü/x"), "file:\\\\Bü/x");
    }

    #[test]
    fn only_urls_whose_host_is_ascii_reach_the_parser() {
        for url in [
            "https://Bücher.de/",
            "https://B%C3%BCcher.de/",
            "http:Bü.de",
            " wss://u@Bü.de",
            "file://Bü@ex.com/",
            "file:\\\\Bü/",
        ] {
            assert!(parse(url).is_none(), "{url}");
        }
        for url in [
            "https://ex.com/bücher",
            "mailto:Bü@ex.com",
            "https://Bü@ex.com/",
        ] {
            assert!(parse(url).is_some(), "{url}");
        }
    }

    #[test]
    fn no_written_url_reaches_the_parser_with_a_non_ascii_host() {
        // Every way of writing a host the parser could read, with an upper-case letter beside a
        // non-ASCII one: the IDNA back end asserts on that in debug builds, where this runs.
        let resolvers = [
            resolver(None),
            resolver(Some("https://ex.com/a/")),
            resolver(Some("https://Bü.de/x")),
        ];
        for scheme in ["https:", "FILE:", "ws:", "foo:", ""] {
            for slashes in ["", "/", "//", "\\\\", "/\\", "\t//"] {
                for user in ["", "Bü@", "%C3%BCB@"] {
                    for host in ["ex.com", "Bü.de", "B%C3%BC.de", "a.Bü", "x\u{301}B"] {
                        for tail in ["", ":80/p", "\\p", "@Bü/"] {
                            let url = format!("{scheme}{slashes}{user}{host}{tail}");
                            let _ = parse(&url);
                            let _ = Base::parse(&url);
                            let _ = without_credentials(&url);
                            for r in &resolvers {
                                let _ = r.link(&url);
                                let _ = r.source(&url);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_top_level_domain_is_lower_case_ascii() {
        let tld = |url: &str| Base::parse(url).and_then(|base| base.top_level_domain());
        assert_eq!(tld("https://EX.RU/").as_deref(), Some("ru"));
        assert_eq!(tld("https://ex.co.uk./").as_deref(), Some("uk"));
        assert_eq!(tld("https://BÜCHER.DE/").as_deref(), Some("de"));
        assert_eq!(tld("https://ex.рф/"), None);
        assert_eq!(tld("https://127.0.0.1/"), None);
        assert_eq!(tld("https://[::1]/"), None);
    }
}
