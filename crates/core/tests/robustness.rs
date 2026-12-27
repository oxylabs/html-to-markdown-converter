//! Inputs too large or too awkward for fixture files.

use html_to_markdown_converter::{Mode, Options, convert, convert_bytes};

fn full() -> Options {
    Options::new().with_mode(Mode::Full)
}

#[test]
fn large_text_and_attribute_convert() {
    let text = format!("<p>{}</p>", "word ".repeat(4_000_000));
    let markdown = convert(&text, &full()).expect("converts").into_markdown();
    assert_eq!(markdown.len(), 4_000_000 * 5);
    let attribute = format!("<p title=\"{}\">t</p>", "x".repeat(10_000_000));
    assert_eq!(
        convert(&attribute, &full()).expect("converts").markdown(),
        "t\n"
    );
}

#[test]
fn carriage_returns_become_line_feeds() {
    for input in ["<pre>a\r\nb\rc</pre>", "<pre>a\rb\r\nc</pre>"] {
        let markdown = convert(input, &full()).expect("converts").into_markdown();
        assert_eq!(markdown, "```\na\nb\nc\n```\n");
        let bytes = convert_bytes(input.as_bytes(), &full()).expect("converts");
        assert_eq!(bytes.markdown(), markdown);
    }
    let paragraph = convert("<p>a\r\nb</p>", &full()).expect("converts");
    assert_eq!(paragraph.markdown(), "a b\n");
}

#[test]
fn input_without_html_gets_a_hint() {
    let hint = |input: &str| {
        convert(input, &full())
            .expect("converts")
            .warnings()
            .iter()
            .find(|warning| warning.code() == html_to_markdown_converter::WarningCode::InputNotHtml)
            .map(|warning| warning.message().to_owned())
    };
    assert!(hint("https://ex.com/page").is_some_and(|m| m.contains("URL")));
    assert!(hint("page.HTML").is_some_and(|m| m.contains("file")));
    assert!(hint("just some text").is_some_and(|m| m.contains("plain text")));
    assert_eq!(hint("<p>html</p>"), None);
    // A `<` that starts no tag is text.
    assert!(hint("a < b and c > d").is_some());
    assert_eq!(hint("   "), None);
}

#[test]
fn a_noscript_written_with_a_slash_keeps_the_rest_of_the_page() {
    // HTML ignores the slash: the noscript opens, and the frame inside it ends at once.
    let html = "<p>Before</p><noscript/><iframe src=/f></noscript><p>After here</p>";
    let markdown = convert(html, &full()).expect("converts").into_markdown();
    assert!(markdown.contains("After here"), "{markdown}");
}
