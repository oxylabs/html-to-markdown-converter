//! Tag soup built from the elements and attributes the converter has rules for, in both modes.
#![no_main]

use arbitrary::Unstructured;
use html_to_markdown_converter::{Mode, Options, convert};
use libfuzzer_sys::fuzz_target;

const TAGS: &[&str] = &[
    "p", "div", "span", "a", "b", "i", "em", "strong", "s", "del", "code", "pre", "kbd", "sub",
    "sup", "q", "br", "hr", "h1", "h2", "h3", "ul", "ol", "li", "dl", "dt", "dd", "table", "thead",
    "tbody", "tfoot", "tr", "td", "th", "caption", "blockquote", "img", "picture", "source",
    "video", "iframe", "figure", "figcaption", "details", "summary", "button", "textarea",
    "select", "option", "input", "label", "form", "dialog", "template", "slot", "svg", "title",
    "math", "annotation", "semantics", "noscript", "script", "style", "base", "ruby", "rt", "rp",
    "listing", "xmp", "plaintext", "wbr", "my-element",
];

const ATTRIBUTES: &[&str] = &[
    " href=\"/x\"", " href=\"javascript:x\"", " href=\"#a\"", " src=\"a.png\"",
    " srcset=\"a.png 1x, b.png 2x\"", " data-src=\"c.png\"", " alt=\"alt *text*\"",
    " title=\"t\\\"\"", " colspan=\"3\"", " rowspan=\"0\"", " start=\"-5\"", " value=\"7\"",
    " reversed", " checked", " type=\"checkbox\"", " hidden", " style=\"display:none\"",
    " aria-hidden=\"true\"", " aria-controls=\"a\"", " id=\"a\"", " open",
    " shadowrootmode=\"open\"", " slot=\"s\"", " name=\"s\"", " class=\"language-rust\"",
    " encoding=\"application/x-tex\"", " role=\"presentation\"", " width=\"1\" height=\"1\"",
    " role=\"switch\"", " class=\"cookie-switch\"", " class=\"consent\"", " class=\"post\"",
    " class=\"post bg2\"", " class=\"row\"", " class=\"row active\"", " aria-expanded=\"false\"",
    " aria-haspopup=\"true\"", " aria-roledescription=\"slide\"", " role=\"tab\"",
    " role=\"tabpanel\"",
];

const TEXT: &[&str] = &[
    "a", " ", "\n", "*", "_", "`", "~", "[", "]", "|", "\\", "#", "- ", "1. ", "<", "&amp;", "&lt;",
    "&#0;", "\u{a0}", "\u{feff}", "日本", "https://ex.com/", "> ",
    "A post long enough to read as prose, by a member who has followed the thread for a while and adds a point of their own about the rules, the moderators and new members.",
];

/// Writes random elements: opened, filled, sometimes closed.
fn soup(u: &mut Unstructured<'_>, html: &mut String, depth: u32) -> arbitrary::Result<()> {
    for _ in 0..u.int_in_range(0..=6)? {
        if depth < 40 && u.ratio(1, 2)? {
            let tag = u.choose(TAGS)?;
            html.push('<');
            html.push_str(tag);
            for _ in 0..u.int_in_range(0..=2)? {
                html.push_str(u.choose(ATTRIBUTES)?);
            }
            html.push('>');
            soup(u, html, depth + 1)?;
            if u.ratio(3, 4)? {
                html.push_str("</");
                html.push_str(tag);
                html.push('>');
            }
        } else {
            html.push_str(u.choose(TEXT)?);
        }
    }
    Ok(())
}

fuzz_target!(|data: &[u8]| {
    let mut u = Unstructured::new(data);
    let mut html = String::new();
    if soup(&mut u, &mut html, 0).is_err() && html.is_empty() {
        return;
    }
    for mode in [Mode::Full, Mode::Llm] {
        let options = Options::new().with_mode(mode).with_url("https://ex.com/a/");
        let conversion = convert(&html, &options).expect("generated HTML converts");
        html_to_markdown_converter_fuzz::check(conversion.markdown());
    }
});
