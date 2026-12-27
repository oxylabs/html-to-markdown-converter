//! Properties on generated HTML and bytes, in both modes: no panic and no error within the
//! limits, the same output every time and on every thread, and valid output.
//!
//! `PROPTEST_CASES` sets the number of cases (default 256).

use std::sync::Arc;

use html_to_markdown_converter::{Error, Mode, Options, convert, convert_bytes};
use proptest::prelude::*;

/// Blocks, inlines, elements that are dropped, and unknown ones.
const ELEMENTS: &[&str] = &[
    "base",
    "div",
    "p",
    "span",
    "section",
    "article",
    "b",
    "i",
    "em",
    "strong",
    "a",
    "ul",
    "ol",
    "li",
    "table",
    "tr",
    "td",
    "th",
    "pre",
    "code",
    "h1",
    "h2",
    "blockquote",
    "br",
    "hr",
    "img",
    "image",
    "picture",
    "source",
    "video",
    "audio",
    "embed",
    "object",
    "figure",
    "figcaption",
    "dialog",
    "slot",
    "canvas",
    "map",
    "area",
    "param",
    "fieldset",
    "legend",
    "script",
    "style",
    "noscript",
    "template",
    "head",
    "title",
    "svg",
    "math",
    "my-element",
    "select",
    "option",
    "textarea",
    "button",
    "form",
    "input",
    "iframe",
    "details",
    "summary",
    "dl",
    "dt",
    "dd",
    "body",
    "html",
    "frameset",
];

/// Text with whitespace, Markdown metacharacters, entities, NUL and non-ASCII characters.
fn text() -> impl Strategy<Value = String> {
    let pieces = prop_oneof![
        Just(" "),
        Just("\n"),
        Just("\t"),
        Just("\r\n"),
        Just("\r"),
        Just("*"),
        Just("_"),
        Just("#"),
        Just("`"),
        Just("["),
        Just("]"),
        Just("|"),
        Just(">"),
        Just("<"),
        Just("&amp;"),
        Just("&nbsp;"),
        Just("&#0;"),
        Just("\u{0}"),
        Just("\u{a0}"),
        Just("\u{200b}"),
        Just("\u{feff}"),
        Just("é"),
        Just("日本"),
        Just("🙂"),
        Just("word"),
        Just("1."),
    ];
    prop::collection::vec(pieces, 0..12).prop_map(|parts| parts.concat())
}

/// URLs for `href` and `title` attributes: relative, absolute, unsafe, malformed, with
/// non-ASCII hosts, and with characters that Markdown destinations and titles must escape.
const URLS: &[&str] = &[
    "/x",
    "../y",
    "//cdn.ex.com/z",
    "#frag",
    "?q=1",
    "",
    " ",
    "a b",
    "\u{fc}",
    "https://ex.com/",
    "HTTPS://Ex.com/a/../b",
    "https://b\u{fc}cher.de/\u{fc}",
    "//\u{65e5}\u{672c}.jp/",
    "https:x",
    "javascript:alert(1)",
    "java&#9;script:x",
    "data:text/html,x",
    "mailto:a@ex.com",
    "tel:+1 2",
    "http://exa mple.com/",
    "https://[::1/",
    "https://ex.com:99999/",
    "a)b(",
    "((((((((((c))))))))))",
    "a\\",
    "a\\*b",
    "&amp;copy;",
    "&quot;q&quot;",
    "x&#10;y",
    "&lt;&gt;",
    "\u{0}",
];

/// Attributes that hide, reveal, open, slot or annotate.
const STATES: &[&str] = &[
    " hidden",
    " hidden=\"until-found\"",
    " style=\"display:none\"",
    " style=\"visibility: hidden !important\"",
    " aria-hidden=\"true\"",
    " aria-controls=\"a b\"",
    " id=\"a\"",
    " open",
    " shadowrootmode=\"open\"",
    " slot=\"a\"",
    " name=\"a\"",
    " display=\"block\"",
    " encoding=\"application/x-tex\"",
    " alttext=\"x^2\"",
    " type=\"checkbox\" checked",
    " type=\"checkbox\" role=\"switch\"",
];

/// Classes the boilerplate and thread rules read: cookie and consent words, posts whose classes
/// alternate, and layout words.
const CLASSES: &[&str] = &[
    "cookie-switch",
    "consent",
    "cookie-banner",
    "post",
    "post bg1",
    "post bg2",
    "row",
    "col-md-6",
];

/// Prose long enough for posts to count as a thread.
const POST: &str = "A post with enough words in it to read as prose, written by a member of the board who has followed the discussion for a while, agrees with most of it, and adds one point of their own about the rules, the moderators and the way new members are welcomed. It goes on for a second paragraph's worth of words, so that each post holds well over four hundred characters, as the posts of a real thread on a board often do.";

/// Random nested elements, some left unclosed, with attributes and text; sometimes inside the
/// posts of a thread.
fn html() -> impl Strategy<Value = String> {
    let soup = soup().boxed();
    prop_oneof![3 => soup.clone(), 1 => thread(soup)]
}

/// Three to six posts of one kind, with long text and random content each.
fn thread(inner: BoxedStrategy<String>) -> impl Strategy<Value = String> {
    (
        prop::collection::vec(inner, 3..6),
        prop::sample::select(&["post", "post bg1", "comment odd"][..]),
    )
        .prop_map(|(posts, class)| {
            let mut html = String::from("<div class=\"thread\">");
            for (at, post) in posts.iter().enumerate() {
                let alternate = if at % 2 == 0 { "" } else { " bg2" };
                html.push_str(&format!(
                    "<div class=\"{class}{alternate}\"><p>{POST}</p>{post}</div>"
                ));
            }
            html.push_str("</div>");
            html
        })
}

/// Random nested elements, some left unclosed, with attributes and text.
fn soup() -> impl Strategy<Value = String> {
    text().prop_recursive(6, 64, 6, |inner| {
        (
            prop::sample::select(ELEMENTS),
            prop::collection::vec(inner, 0..6),
            any::<bool>(),
            prop::option::of(prop_oneof![
                "[a-z]{1,6}",
                prop::sample::select(CLASSES).prop_map(str::to_owned),
            ]),
            prop::option::of((
                prop::sample::select(URLS),
                prop::sample::select(URLS),
                any::<bool>(),
            )),
            prop::option::of(prop::sample::select(STATES)),
        )
            .prop_map(|(tag, children, close, class, link, state)| {
                let mut attrs = class
                    .map(|c| format!(" class=\"{c}\" id=\"{c}\" style=\"color: red\""))
                    .unwrap_or_default();
                if let Some((url, other, pixel)) = link {
                    attrs.push_str(&format!(
                        " href=\"{url}\" title=\"{other}\" src=\"{other}\" data-src=\"{url}\" \
                         srcset=\"{url} 2x, {other} 640w\" data=\"{url}\" alt=\"{other}\""
                    ));
                    if pixel {
                        attrs.push_str(" width=\"1\" height=\"0\"");
                    }
                }
                attrs.push_str(state.unwrap_or_default());
                let mut html = format!("<{tag}{attrs}>");
                for child in children {
                    html.push_str(&child);
                }
                if close {
                    html.push_str(&format!("</{tag}>"));
                }
                html
            })
    })
}

/// Options valid in every case, sometimes with the page's URL.
fn options() -> impl Strategy<Value = Options> {
    let url = prop::sample::select(vec![
        "https://ex.com/a/page",
        "http://b\u{fc}cher.de/",
        "https://ex.gr",
    ]);
    (any::<bool>(), 1u32..600, prop::option::of(url)).prop_map(|(full, depth, url)| {
        let options = Options::new()
            .with_mode(if full { Mode::Full } else { Mode::Llm })
            .with_max_depth(depth);
        match url {
            Some(url) => options.with_url(url),
            None => options,
        }
    })
}

/// Byte input: random bytes, or generated HTML encoded in another encoding, sometimes with a
/// byte-order mark or a `<meta>` declaration in front.
fn bytes() -> impl Strategy<Value = Vec<u8>> {
    let encoded = (html(), 0usize..6).prop_map(|(html, how)| match how {
        0 => html.into_bytes(),
        1 => [b"\xef\xbb\xbf".as_slice(), html.as_bytes()].concat(),
        2 => [
            b"\xff\xfe".as_slice(),
            &html
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        ]
        .concat(),
        3 => [
            b"\xfe\xff".as_slice(),
            &html
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect::<Vec<_>>(),
        ]
        .concat(),
        4 => format!("<meta charset=\"shift_jis\">{html}").into_bytes(),
        _ => format!("<meta http-equiv=content-type content='text/html; charset=koi8-r'>{html}")
            .into_bytes(),
    });
    prop_oneof![prop::collection::vec(any::<u8>(), 0..2048), encoded]
}

/// Options for byte input: sometimes a charset label, valid in every case.
fn byte_options() -> impl Strategy<Value = Options> {
    let labels = prop::sample::select(vec![
        "utf-8",
        "utf-16le",
        "utf-16be",
        "windows-1252",
        "shift_jis",
        "gb18030",
        "koi8-r",
        "x-user-defined",
        "replacement",
        "iso-2022-jp",
    ]);
    (options(), prop::option::of(labels)).prop_map(|(options, label)| match label {
        Some(label) => options.with_charset(label),
        None => options,
    })
}

fn assert_valid(markdown: &str) -> Result<(), TestCaseError> {
    prop_assert!(
        !markdown.contains(|c| matches!(c, '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}')),
        "no control characters but tab and line feed: {markdown:?}"
    );
    prop_assert!(
        markdown.is_empty() || (markdown.ends_with('\n') && !markdown.ends_with("\n\n")),
        "ends with one newline: {markdown:?}"
    );
    prop_assert!(
        !markdown.starts_with('\n'),
        "starts with content: {markdown:?}"
    );
    // Lines inside code blocks are kept as they are.
    let mut fence: Option<usize> = None;
    for line in markdown.lines() {
        let content = line.trim_start_matches([' ', '>', '-', '*']);
        let content = content.trim_start_matches(|ch: char| ch.is_ascii_digit());
        let content = content.trim_start_matches(['.', ')', ' ']);
        let ticks = content.bytes().take_while(|&b| b == b'`').count();
        match fence {
            Some(open) if ticks >= open && content.trim_end().len() == ticks => fence = None,
            Some(_) => continue,
            None if ticks >= 3 => {
                fence = Some(ticks);
                continue;
            }
            None => {}
        }
        prop_assert!(
            !line.ends_with([' ', '\t']),
            "no trailing whitespace: {line:?}"
        );
    }
    Ok(())
}

proptest! {
    #[test]
    fn never_fails_within_the_limits(html in html(), options in options()) {
        prop_assert!(convert(&html, &options).is_ok());
    }

    #[test]
    fn same_output_every_time_and_on_every_thread(html in html(), options in options()) {
        let first = convert(&html, &options).map(|c| c.into_markdown());
        prop_assert_eq!(&first, &convert(&html, &options).map(|c| c.into_markdown()));
        let shared = Arc::new((html, options));
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || convert(&shared.0, &shared.1).map(|c| c.into_markdown()))
            })
            .collect();
        for thread in threads {
            prop_assert_eq!(&first, &thread.join().expect("the thread finished"));
        }
    }

    #[test]
    fn output_is_valid(html in html(), options in options()) {
        assert_valid(&convert(&html, &options).expect("converts").into_markdown())?;
    }

    /// Bytes within the limits convert, unless they are binary data, which is refused.
    #[test]
    fn bytes_never_fail_within_the_limits(bytes in bytes(), options in byte_options()) {
        let converted = convert_bytes(&bytes, &options);
        prop_assert!(matches!(converted, Ok(_) | Err(Error::BinaryInput)), "{converted:?}");
    }

    #[test]
    fn byte_output_is_valid(bytes in bytes(), options in byte_options()) {
        if let Ok(conversion) = convert_bytes(&bytes, &options) {
            assert_valid(&conversion.into_markdown())?;
        }
    }
}
