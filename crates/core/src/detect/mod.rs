//! Whether the HTML looks like the page's content: a verdict, the reasons for it, and the
//! `refetch` flag, which the verdict sets.
//!
//! Read after the visibility rules that both modes share, so both modes reach the same verdict.
//! Markup and text patterns count only on short pages: an article about CAPTCHAs, or one with a
//! CAPTCHA-protected comment form, has plenty of text.

mod markup;
mod measure;
mod patterns;

use crate::dom::{Dom, NodeId};
use crate::result::{Reason, Signals, Verdict};

use markup::match_markup;
pub(crate) use measure::separates;
use measure::{Measure, measure};
pub(crate) use measure::{collapsed_chars, is_raw};
use patterns::{Kind, PATTERNS, Pattern, Points, SERVER_ERROR_WORDS, Strength};

/// Fewer visible characters than this: no content.
const EMPTY_CHARS: u64 = 50;
/// Fewer: thin content.
const THIN_CHARS: u64 = 500;
/// Common phrases that make up at least this share of a page's text make it a block message.
const PHRASE_SHARE_PERCENT: u64 = 20;
/// Fewer: a short page, on which patterns count.
const SHORT_CHARS: u64 = 2_000;
/// At least this many scripts, with no content: a JavaScript app.
const SHELL_SCRIPTS: u64 = 3;
/// A `<noscript>` with at least this much text of its own may be the page's content; notices
/// are shorter, and images, pixels and frames have none.
const NOSCRIPT_CONTENT_CHARS: u64 = 200;
/// At most this many links, and no metadata: a page a server or network made, such as its
/// default error page. A site's pages, even short posts, have menus and declare metadata.
const BARE_LINKS: u64 = 10;

/// Classifies the document. `title` is the first `<title>` with text, `status` the HTTP status
/// the caller got, `empty_input` whether the input had no characters at all, `fragment`
/// whether it is a piece of HTML rather than a page ([`is_fragment`]), `declared` whether
/// the page declares metadata (a description, Open Graph, JSON-LD or a canonical URL).
pub(crate) fn detect(
    dom: &mut Dom,
    title: Option<&str>,
    status: Option<u16>,
    empty_input: bool,
    fragment: bool,
    declared: bool,
) -> Signals {
    let measure = measure_shown(dom);
    let dom: &Dom = dom;
    let evidence = Evidence::gather(dom, &measure, title, declared);
    let verdict = verdict(&evidence, status, empty_input, fragment);
    let reasons = match verdict {
        Verdict::Ok => Vec::new(),
        _ => reasons(&evidence, verdict, status),
    };
    Signals::new(verdict, measure.chars, reasons)
}

/// How far into the input a document's own tags are looked for: a page starts with them.
const DOCUMENT_TAG_BYTES: usize = 64 * 1024;

/// Whether `html` is a piece of HTML rather than a page: it has tags, but no doctype and no
/// `<html>`, `<head>` or `<body>` tag near its start. A document has a doctype or one of these
/// tags; a snippet usually has none. Bare text, with no tags, is not a fragment.
pub(crate) fn is_fragment(html: &str) -> bool {
    let start = html
        .as_bytes()
        .get(..DOCUMENT_TAG_BYTES)
        .unwrap_or(html.as_bytes());
    let mut tags = false;
    for (index, _) in start.iter().enumerate().filter(|&(_, &b)| b == b'<') {
        let rest = start.get(index + 1..).unwrap_or_default();
        let starts = |name: &[u8]| {
            rest.get(..name.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        };
        let named = |name: &[u8]| {
            starts(name)
                && rest.get(name.len()).is_some_and(|b| {
                    matches!(b, b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' | b'/')
                })
        };
        if starts(b"!doctype") || named(b"html") || named(b"head") || named(b"body") {
            return false;
        }
        tags |= rest.first().is_some_and(u8::is_ascii_alphabetic);
    }
    tags
}

/// Measures the page. When the page shows under `THIN_CHARS` characters and its `<noscript>`
/// elements hold the content (each at least `NOSCRIPT_CONTENT_CHARS`, together `THIN_CHARS`),
/// they are shown and the page is measured again.
fn measure_shown(dom: &mut Dom) -> Measure {
    let measure = measure(dom);
    if measure.chars >= THIN_CHARS {
        return measure;
    }
    let content: Vec<(NodeId, u64)> = measure
        .noscripts
        .iter()
        .copied()
        .filter(|&(_, chars)| chars >= NOSCRIPT_CONTENT_CHARS)
        .collect();
    if content.iter().map(|&(_, chars)| chars).sum::<u64>() < THIN_CHARS {
        return measure;
    }
    for (id, _) in content {
        dom.show(id);
    }
    self::measure(dom)
}

/// What the page shows and which patterns it matches.
struct Evidence<'a> {
    measure: &'a Measure,
    /// The page is short: patterns count.
    short: bool,
    /// The indexes in [`PATTERNS`] of the patterns matched, in order, each once.
    matched: Vec<usize>,
    /// The page's scripts (counted on short pages only).
    scripts: u64,
    /// The page has no title with text.
    untitled: bool,
}

impl<'a> Evidence<'a> {
    fn gather(
        dom: &Dom,
        measure: &'a Measure,
        title: Option<&str>,
        declared: bool,
    ) -> Evidence<'a> {
        let short = measure.chars < SHORT_CHARS;
        // A page a server or network made: no metadata, at most a few links.
        let bare = !declared && measure.links <= BARE_LINKS;
        let mut matched: Vec<usize> = Vec::new();
        let mut scripts = 0u64;
        if short {
            let title = title.map(str::to_ascii_lowercase).unwrap_or_default();
            scripts = match_markup(dom, &mut matched);
            for (index, pattern) in PATTERNS.iter().enumerate() {
                let haystack = match pattern.kind {
                    // One reason for one title: a phrase such as "502 bad gateway" says it.
                    Kind::TitleStatus => {
                        let phrase = PATTERNS.iter().any(|other| {
                            other.kind == Kind::StatusTitle
                                && other.points == pattern.points
                                && title.contains(other.needle)
                        });
                        // A post titled after a status, on a site, is no error page.
                        if bare && !phrase && names_server_error(&title) {
                            matched.push(index);
                        }
                        continue;
                    }
                    Kind::StatusTitle if !bare => continue,
                    Kind::Title | Kind::StatusTitle => &title,
                    Kind::Text => &measure.text,
                    Kind::Noscript => &measure.noscript,
                    _ => continue,
                };
                if haystack.contains(pattern.needle) {
                    matched.push(index);
                }
            }
            matched.extend(measure.shells.iter().copied());
            matched.sort_unstable();
            matched.dedup();
        }
        Evidence {
            measure,
            short,
            matched,
            scripts,
            untitled: title.is_none_or(|title| title.trim().is_empty()),
        }
    }

    /// The matched patterns that point to this verdict.
    fn found(&self, points: Points) -> impl Iterator<Item = &'static Pattern> + '_ {
        self.matched
            .iter()
            .filter_map(|&index| PATTERNS.get(index))
            .filter(move |pattern| pattern.points == points)
    }

    /// The patterns' score for a verdict: 3 for each strong pattern, 2 for each medium one, 1
    /// for each weak one. A word of the markup counts once, however many elements and
    /// addresses hold it. A page that shows almost nothing but markup with such a word, and
    /// is not a JavaScript app (no empty mount point, no more than [`SHELL_SCRIPTS`] scripts),
    /// is a verification page: that adds 2.
    fn score(&self, points: Points) -> u32 {
        let mut words: Vec<&str> = Vec::new();
        let mut score = 0;
        for pattern in self.found(points) {
            if pattern.kind.is_markup() {
                if words.contains(&pattern.needle) {
                    continue;
                }
                words.push(pattern.needle);
            }
            score += match pattern.strength {
                Strength::Strong => 3,
                Strength::Medium => 2,
                Strength::Weak => 1,
            };
        }
        let app = self.scripts > SHELL_SCRIPTS
            || self
                .found(Points::JsShell)
                .any(|pattern| matches!(pattern.kind, Kind::ShellId | Kind::ShellElement));
        if !words.is_empty() && self.measure.chars < EMPTY_CHARS && !app {
            score += 2;
        }
        score
    }

    /// Phrases in the page's text (a request to verify the visit, "too many requests") also
    /// appear on ordinary short pages, such as a help page about CAPTCHAs. Alone they decide a
    /// verdict only when one of them is strong, the page has no title, or the phrases make up
    /// at least [`PHRASE_SHARE_PERCENT`] percent of its text. Otherwise another pattern must
    /// agree: one that is not a phrase of the text (the markup, the title, the `<noscript>`
    /// text).
    fn corroborated(&self, points: Points) -> bool {
        let phrase_chars: u64 = self
            .found(points)
            .filter(|pattern| pattern.kind == Kind::Text)
            .map(|pattern| pattern.needle.chars().count() as u64)
            .sum();
        self.found(points)
            .any(|pattern| pattern.kind != Kind::Text || pattern.strength == Strength::Strong)
            || self.untitled
            || phrase_chars * 100 >= self.measure.chars * PHRASE_SHARE_PERCENT
    }
}

/// Whether a part of the lower-cased `title` is a server error status ([`Kind::TitleStatus`]).
fn names_server_error(title: &str) -> bool {
    title
        .split(" - ")
        .flat_map(|part| part.split(['|', '\u{2013}', '\u{2014}', '\u{b7}', '\u{2022}', '\u{bb}']))
        .any(|part| {
            let part = part.trim();
            let part = ["http error ", "http ", "error "]
                .iter()
                .find_map(|prefix| part.strip_prefix(prefix))
                .unwrap_or(part);
            let bytes = part.as_bytes();
            let code = bytes.first() == Some(&b'5')
                && bytes.get(1).is_some_and(u8::is_ascii_digit)
                && bytes.get(2).is_some_and(u8::is_ascii_digit);
            let rest = part.get(3..).unwrap_or_default();
            code && (rest.is_empty()
                || (rest.starts_with([':', ' ', '-', '.'])
                    && SERVER_ERROR_WORDS.iter().any(|word| rest.contains(word))))
        })
}

/// The verdict, in order of precedence. A real error status wins over an empty page or an app
/// shell, so an error page is never re-fetched; a page with almost no text is empty only when
/// nothing else matched. The HTTP status, when known, decides whether the page is an error
/// page: its title counts only when no status was given.
fn verdict(evidence: &Evidence, status: Option<u16>, empty_input: bool, fragment: bool) -> Verdict {
    let Evidence { short, .. } = *evidence;
    let chars = evidence.measure.chars;
    let status_is = |codes: &[u16]| status.is_some_and(|status| codes.contains(&status));
    // The server says the page does not exist: an error page at any length (real 404 pages
    // carry the site's whole navigation). A 5xx page counts only when it is short.
    let not_found = status_is(&[404, 410]);
    let error_status = not_found || status.is_some_and(|status| (500..=599).contains(&status));
    let thin = chars < THIN_CHARS;
    let no_content = chars < EMPTY_CHARS;
    // A 202, 403, 405 or 503 status adds one sign of a challenge: with the page's own signs,
    // it settles one. A refusal (401, 403) is
    // an access-denied page at any length, as a missing page is an error page.
    let challenge_status = status_is(&[202, 403, 405, 503]);
    let suggests = |points: Points, score: u32| {
        short && evidence.corroborated(points) && evidence.score(points) >= score
    };
    if short
        && (evidence.corroborated(Points::Challenge) || challenge_status)
        && evidence.score(Points::Challenge) + u32::from(challenge_status) >= 3
    {
        Verdict::Challenge
    } else if suggests(Points::AccessDenied, 2) || status_is(&[401, 403]) {
        Verdict::AccessDenied
    } else if status_is(&[429]) || suggests(Points::RateLimited, 2) {
        Verdict::RateLimited
    } else if not_found || (short && error_status) {
        Verdict::ErrorPage
    } else if (thin && evidence.score(Points::JsShell) >= 2)
        || (no_content && evidence.scripts >= SHELL_SCRIPTS)
    {
        Verdict::JsShell
    } else if empty_input {
        Verdict::Empty
    } else if status.is_none() && short && evidence.score(Points::ErrorPage) >= 2 {
        Verdict::ErrorPage
    } else if no_content && !(fragment && chars > 0) {
        // A fragment with some text is a short piece of HTML, not a page that failed to load.
        Verdict::Empty
    } else if thin {
        Verdict::Thin
    } else {
        Verdict::Ok
    }
}

/// The reasons for a verdict other than `ok`: the patterns that point to it, the HTTP status
/// (except for thin and empty pages), the script count of an app shell, and the visible text.
fn reasons(evidence: &Evidence, verdict: Verdict, status: Option<u16>) -> Vec<Reason> {
    let points = match verdict {
        Verdict::Challenge => Some(Points::Challenge),
        Verdict::AccessDenied => Some(Points::AccessDenied),
        Verdict::RateLimited => Some(Points::RateLimited),
        Verdict::JsShell => Some(Points::JsShell),
        Verdict::ErrorPage => Some(Points::ErrorPage),
        _ => None,
    };
    let mut reasons: Vec<Reason> = points
        .map(|points| evidence.found(points).map(reason).collect())
        .unwrap_or_default();
    if let Some(status) = status
        && verdict != Verdict::Thin
        && verdict != Verdict::Empty
    {
        reasons.push(Reason::new("http_status".into(), status.to_string()));
    }
    if verdict == Verdict::JsShell && evidence.scripts >= SHELL_SCRIPTS {
        reasons.push(Reason::new(
            "script_count".into(),
            evidence.scripts.to_string(),
        ));
    }
    reasons.push(Reason::new(
        "visible_text_chars".into(),
        evidence.measure.chars.to_string(),
    ));
    reasons
}

/// The reason a matched pattern gives.
fn reason(pattern: &Pattern) -> Reason {
    let verdict = match pattern.points {
        Points::Challenge => "challenge",
        Points::AccessDenied => "access_denied",
        Points::RateLimited => "rate_limited",
        Points::JsShell => "js_shell",
        Points::ErrorPage => "error_page",
    };
    let (kind, detail) = match pattern.kind {
        Kind::Title | Kind::StatusTitle => {
            ("title", format!("title contains \"{}\"", pattern.needle))
        }
        Kind::TitleStatus => ("title", "the title names a server error status".into()),
        Kind::Text => ("text", format!("text contains \"{}\"", pattern.needle)),
        Kind::Noscript => (
            "noscript",
            format!("<noscript> text contains \"{}\"", pattern.needle),
        ),
        Kind::Source => (
            "source",
            format!("a script or frame source contains \"{}\"", pattern.needle),
        ),
        Kind::FormAction => (
            "form",
            format!("a form action contains \"{}\"", pattern.needle),
        ),
        Kind::Markup => (
            "markup",
            format!("an element's id or class contains \"{}\"", pattern.needle),
        ),
        Kind::ShellId => (
            "container",
            format!("the element with the id \"{}\" is empty", pattern.needle),
        ),
        Kind::ShellElement => ("container", format!("<{}> is empty", pattern.needle)),
    };
    Reason::new(format!("{verdict}_{kind}"), detail)
}

#[cfg(test)]
mod tests {
    use super::patterns::PATTERNS;
    use crate::{Mode, Options, Verdict, convert};
    use std::collections::BTreeSet;
    use std::path::Path;

    /// A spinner's style sheet inside an SVG: source code, not text a reader sees.
    const SPINNER_CSS: &str = ".spin{animation:r 1s linear infinite;transform-origin:50% 50%} @keyframes r{to{transform:rotate(360deg)}}";

    #[test]
    fn style_and_script_inside_svg_are_not_visible_text() {
        let css = SPINNER_CSS.repeat(6);
        let shell = format!(
            "<!DOCTYPE html><html><head><title>Shop</title></head><body><div id=\"root\"><svg class=spin viewBox=\"0 0 24 24\"><style>{css}</style><script>void 0</script><circle cx=12 cy=12 r=10/></svg></div><script src=\"/static/js/main.js\"></script><script src=\"/static/js/vendor.js\"></script></body></html>"
        );
        let result = convert(&shell, &Options::new()).ok();
        let signals = result.as_ref().map(|result| result.signals());
        assert_eq!(signals.map(|s| s.verdict()), Some(Verdict::JsShell));
        assert_eq!(signals.map(|s| s.refetch()), Some(true));
        assert_eq!(signals.map(|s| s.visible_text_chars()), Some(0));
    }

    #[test]
    fn style_inside_svg_does_not_keep_the_hidden_page_content_hidden() {
        // A page that a script shows once loaded: its content hidden by its own style is nearly
        // all of its text, whatever an icon's style sheet holds.
        let text = "The museum opens its new wing on Saturday with a glass roof and a new cafe. "
            .repeat(10);
        let css = ".a{fill:#123456;stroke:#654321} ".repeat(100);
        let page = format!(
            "<body><svg width=10 height=10><style>{css}</style><rect/></svg><div style=\"display:none\"><p>{text}</p></div><p>Loading.</p>"
        );
        let markdown = convert(&page, &Options::new().with_mode(Mode::Full))
            .map(|result| result.into_markdown())
            .unwrap_or_default();
        assert!(markdown.starts_with("The museum opens"), "{markdown}");
    }

    #[test]
    fn a_typographic_apostrophe_reads_as_a_plain_one() {
        let verdict = |html: &str| {
            convert(html, &Options::new())
                .map(|result| result.signals().verdict())
                .ok()
        };
        for apostrophe in ["'", "\u{2019}"] {
            let page = format!(
                "<!doctype html><p>You don{apostrophe}t have permission to access this resource.</p>"
            );
            assert_eq!(verdict(&page), Some(Verdict::AccessDenied), "{page}");
        }
    }

    #[test]
    fn a_fragment_with_text_is_thin_and_a_short_page_still_empty() {
        let verdict = |html: &str| {
            convert(html, &Options::new())
                .map(|result| result.signals().verdict())
                .ok()
        };
        // A snippet a developer passes: tags but no document, a little text.
        assert_eq!(verdict("<p>Un caf\u{e9} au lait.</p>"), Some(Verdict::Thin));
        assert_eq!(
            verdict("<title>Hi</title><h1>Hello</h1>"),
            Some(Verdict::Thin)
        );
        // A whole document with almost no text, bare text and an empty fragment stay empty.
        assert_eq!(
            verdict("<!doctype html><p>Loading</p>"),
            Some(Verdict::Empty)
        );
        assert_eq!(
            verdict("<html><body><p>Loading</p></body></html>"),
            Some(Verdict::Empty)
        );
        assert_eq!(verdict("Sorry"), Some(Verdict::Empty));
        assert_eq!(verdict("<p> </p>"), Some(Verdict::Empty));
        assert_eq!(verdict(""), Some(Verdict::Empty));
        // `<header>` is no document tag.
        assert_eq!(
            verdict("<header><p>Short</p></header>"),
            Some(Verdict::Thin)
        );
    }

    /// The shell check looks up only ids of at most 8 bytes and element names of exactly 8
    /// (`app-root`): every shell pattern must fit, or it would never match.
    #[test]
    fn every_shell_pattern_fits_the_quick_check() {
        for pattern in PATTERNS {
            match pattern.kind {
                super::Kind::ShellId => assert!(pattern.needle.len() <= 8, "{}", pattern.id),
                super::Kind::ShellElement => assert_eq!(pattern.needle.len(), 8, "{}", pattern.id),
                _ => {}
            }
        }
    }

    /// Every pattern names fixtures, and they exist.
    #[test]
    fn every_pattern_has_fixtures() {
        let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cases/detection");
        let mut ids = BTreeSet::new();
        for pattern in PATTERNS {
            assert!(
                ids.insert(pattern.id),
                "duplicate pattern id {}",
                pattern.id
            );
            assert!(
                !pattern.fixtures.is_empty(),
                "{} has no fixture",
                pattern.id
            );
            assert!(
                pattern.needle.bytes().all(|b| !b.is_ascii_uppercase()),
                "{} is not lower case",
                pattern.id
            );
            for fixture in pattern.fixtures {
                assert!(
                    cases.join(fixture).join("case.json").is_file(),
                    "{}: fixture detection/{fixture} is missing",
                    pattern.id
                );
            }
        }
    }

    /// Content only `llm` mode leaves out still counts, so both modes reach the same verdict.
    #[test]
    fn both_modes_reach_the_same_verdict() {
        let html = format!(
            "<div aria-hidden=\"true\"><p>{}</p></div><dialog open>Hi</dialog>",
            "word ".repeat(200)
        );
        for mode in [Mode::Llm, Mode::Full] {
            let Ok(conversion) = convert(&html, &Options::new().with_mode(mode)) else {
                panic!("conversion failed");
            };
            assert_eq!(conversion.signals().verdict(), Verdict::Ok, "{mode}");
        }
    }

    /// A short page whose title names a server error status (5xx) is an error page when no
    /// status was given; a title that only starts with such a number is not.
    #[test]
    fn a_title_naming_a_server_error_status_makes_an_error_page() {
        let verdict = |title: &str| {
            let body =
                "The web server reported an error. Please try again in a few minutes. ".repeat(10);
            let page = format!(
                "<!DOCTYPE html><html><head><title>{title}</title></head><body><p>{body}</p></body></html>"
            );
            convert(&page, &Options::new())
                .map(|result| result.signals().verdict())
                .ok()
        };
        for title in [
            "example.org | 521: Web server is down",
            "example.org | 522: Connection timed out",
            "example.org | 526: Invalid SSL certificate",
            "example.org | 502: Bad gateway",
            "503 Service Temporarily Unavailable",
            "HTTP 502",
            "Error 503 - Example",
            "504 Gateway Timeout",
        ] {
            assert_eq!(verdict(title), Some(Verdict::ErrorPage), "{title}");
        }
        for title in [
            "500 g Ground Coffee | Example Shop",
            "Fortune 500 companies",
            "500mm Lens - Photos",
            "Room 503",
            "North Coast 500 \u{2013} Road trip",
        ] {
            assert_eq!(verdict(title), Some(Verdict::Ok), "{title}");
        }
    }

    /// A short post on a site, titled after a status, is no error page: the rule holds only
    /// for a bare page (no metadata, at most a few links), as servers and networks make them.
    #[test]
    fn a_short_post_titled_after_a_server_error_is_not_an_error_page() {
        let verdict = |head: &str, links: usize| {
            let menu: String = (0..links)
                .map(|i| format!("<li><a href=\"/topic/{i}\">Topic {i}</a></li>"))
                .collect();
            let body = "When a server is overloaded or down for maintenance, it answers with \
                        this status. Here is what it means and how to handle it. "
                .repeat(6);
            let page = format!(
                "<!DOCTYPE html><html><head><title>503 Service Temporarily Unavailable</title>\
                 {head}</head><body><nav><ul>{menu}</ul></nav><article><p>{body}</p></article>\
                 </body></html>"
            );
            convert(&page, &Options::new())
                .map(|result| result.signals().verdict())
                .ok()
        };
        assert_eq!(verdict("", 12), Some(Verdict::Ok));
        assert_eq!(
            verdict("<meta name=description content=\"What a 503 means\">", 0),
            Some(Verdict::Ok)
        );
        assert_eq!(
            verdict("<meta property=og:title content=\"503 explained\">", 0),
            Some(Verdict::Ok)
        );
        // The same page with no metadata and few links is the server's own.
        assert_eq!(verdict("", 3), Some(Verdict::ErrorPage));
        // So for the phrases of default error pages: "503 Service Unavailable" too.
        let titled = |title: &str, links: usize| {
            let menu: String = (0..links)
                .map(|i| format!("<a href=\"/t/{i}\">Topic {i}</a> "))
                .collect();
            let page = format!(
                "<!DOCTYPE html><title>{title}</title><nav>{menu}</nav><p>{}</p>",
                "What this status means for your site, and what to do about it. ".repeat(8)
            );
            convert(&page, &Options::new())
                .map(|result| result.signals().verdict())
                .ok()
        };
        for title in [
            "503 Service Unavailable",
            "502 Bad Gateway",
            "404 Not Found",
        ] {
            assert_eq!(titled(title, 12), Some(Verdict::Ok), "{title}");
            assert_eq!(titled(title, 0), Some(Verdict::ErrorPage), "{title}");
        }
    }

    #[test]
    fn http_status_out_of_range_is_invalid() {
        let options = Options::new().with_http_status(600);
        assert!(convert("<p>x</p>", &options).is_err());
    }
}
