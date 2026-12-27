//! Crafted inputs cannot make the converter build or write far more than their size.
#![expect(
    clippy::expect_used,
    reason = "a failed conversion should stop the test"
)]

use html_to_markdown_converter::{Conversion, Mode, Options, convert};

fn both(html: &str) -> [Conversion; 2] {
    [Mode::Full, Mode::Llm]
        .map(|mode| convert(html, &Options::new().with_mode(mode)).expect("converts"))
}

fn codes(conversion: &Conversion) -> Vec<&'static str> {
    conversion
        .warnings()
        .iter()
        .map(|warning| warning.code().as_str())
        .collect()
}

#[test]
fn reopened_formatting_elements_stop_at_the_node_limit() {
    // Each `<div>x</div>` makes the parser reopen all 500 formatting elements around the `x`.
    let open: String = (0..500).map(|i| format!("<b class=c{i}>")).collect();
    let html = format!("<div>{open}</div>{}", "<div>x</div>".repeat(4_000));
    for conversion in both(&html) {
        assert!(
            codes(&conversion).contains(&"node_limit_reached"),
            "{:?}",
            codes(&conversion)
        );
        assert!(conversion.markdown().len() < html.len());
    }
}

#[test]
fn reopened_elements_with_long_attributes_stop_at_the_attribute_limit() {
    // Few nodes, but each `<div>x</div>` copies 20 formatting elements with 64 KB of class each.
    let class = "z".repeat(65_536);
    let open: String = (0..20)
        .map(|i| format!("<b class=\"c{i} {class}\">"))
        .collect();
    let html = format!("<div>{open}</div>{}", "<div>x</div>".repeat(2_000));
    for conversion in both(&html) {
        let message = conversion
            .warnings()
            .iter()
            .find(|warning| warning.code().as_str() == "node_limit_reached")
            .map(|warning| warning.message().to_owned())
            .expect("node_limit_reached");
        assert!(message.contains("attribute text"), "{message}");
    }
}

#[test]
fn markup_far_denser_than_any_real_test_page_stops_at_the_node_limit() {
    // Two nodes for every five bytes; the real test pages make at most 7 for every 100.
    let html = format!("<ul>{}</ul>", "<li>x".repeat(400_000));
    for conversion in both(&html) {
        assert!(
            codes(&conversion).contains(&"node_limit_reached"),
            "{:?}",
            codes(&conversion)
        );
    }
}

#[test]
fn a_large_page_as_dense_as_the_densest_real_test_page_is_far_from_the_node_limit() {
    // Two nodes for every 28 bytes, 2 MB: about the most nodes per byte of any real test page.
    let html = format!(
        "<div>{}</div>",
        "<p>words of a short text</p>".repeat(75_000)
    );
    assert!(html.len() > 2_000_000);
    for conversion in both(&html) {
        assert!(!codes(&conversion).contains(&"node_limit_reached"));
    }
}

#[test]
fn an_ordinary_page_is_far_from_the_node_limit() {
    let html = format!(
        "<main>{}</main>",
        "<p>A <b>short</b> paragraph with <a href=\"/l\">a link</a>.</p>".repeat(5_000)
    );
    for conversion in both(&html) {
        assert!(!codes(&conversion).contains(&"node_limit_reached"));
    }
}

/// A table with one row of `wide` cells and `narrow` rows of one cell.
fn ragged_table(wide: usize, narrow: usize) -> String {
    format!(
        "<table><tr>{}{}</table>",
        "<td>x".repeat(wide),
        "<tr><td>y".repeat(narrow)
    )
}

#[test]
fn a_ragged_table_that_would_need_much_padding_is_written_as_html() {
    let html = ragged_table(2_000, 2_000);
    for conversion in both(&html) {
        assert!(conversion.markdown().starts_with("<table>"));
        assert!(conversion.markdown().len() < html.len() * 4);
        assert!(codes(&conversion).contains(&"table_simplified"));
    }
}

#[test]
fn a_ragged_table_with_little_padding_stays_a_pipe_table() {
    // 101 rows of 100 columns, 200 cells: 9,900 empty cells.
    let html = ragged_table(100, 100);
    for conversion in both(&html) {
        assert!(
            conversion.markdown().starts_with("| "),
            "{}",
            conversion.markdown()
        );
    }
    // 200 rows of 200 columns: 19,900 empty cells, fewer than the 20,100 real ones.
    let html = format!(
        "<table>{}{}</table>",
        format!("<tr>{}", "<td>x".repeat(200)).repeat(100),
        "<tr><td>y".repeat(100)
    );
    for conversion in both(&html) {
        assert!(
            conversion.markdown().starts_with("| "),
            "{}",
            conversion.markdown()
        );
    }
}

#[test]
fn deeply_nested_wide_list_markers_indent_at_most_64_columns() {
    let html = format!(
        "{}{}",
        "<ol start=999999990><li>".repeat(32),
        "a<br>".repeat(2_000)
    );
    for conversion in both(&html) {
        let widest = conversion
            .markdown()
            .lines()
            .map(|line| line.len() - line.trim_start().len())
            .max()
            .unwrap_or(0);
        assert!(widest <= 64, "{widest} columns");
        assert!(conversion.markdown().len() < html.len() * 16);
    }
}

#[test]
fn deeply_nested_quotes_indent_at_most_64_columns() {
    let html = format!("{}{}", "<blockquote>".repeat(40), "<p>a".repeat(2_000));
    for conversion in both(&html) {
        let deepest = conversion
            .markdown()
            .lines()
            .map(|line| line.chars().filter(|&ch| ch == '>').count())
            .max()
            .unwrap_or(0);
        assert!(deepest <= 32, "{deepest} levels");
    }
}

/// A page whose many short relative links each resolve against a long base.
fn long_base_page() -> String {
    format!(
        "<base href=\"https://example.com/{}/\"><p>{}</p>",
        "x".repeat(7_880),
        "<a href=\"a\">l</a> ".repeat(50_000)
    )
}

fn warning_message(conversion: &Conversion, code: &str) -> Option<String> {
    conversion
        .warnings()
        .iter()
        .find(|warning| warning.code().as_str() == code)
        .map(|warning| warning.message().to_owned())
}

#[test]
fn a_long_base_with_many_links_stays_within_the_resolving_budget() {
    let html = long_base_page();
    for conversion in both(&html) {
        let markdown = conversion.markdown();
        assert!(
            markdown.len() < html.len() * 3 + (1 << 21),
            "{} bytes of Markdown from {} bytes",
            markdown.len(),
            html.len()
        );
        // The first links are still made absolute; the rest stay as written.
        assert!(markdown.contains("[l](https://example.com/xxx"));
        assert!(markdown.contains(" [l](a) "));
        let message = warning_message(&conversion, "relative_urls_unresolved").expect("warned");
        assert!(message.contains("too large"), "{message}");
    }
}

#[test]
fn a_long_page_url_with_many_links_stays_within_the_resolving_budget() {
    let page = format!("https://example.com/{}/", "x".repeat(7_880));
    let html = format!("<p>{}</p>", "<a href=\"a\">l</a> ".repeat(50_000));
    for mode in [Mode::Full, Mode::Llm] {
        let options = Options::new().with_mode(mode).with_url(page.clone());
        let conversion = convert(&html, &options).expect("converts");
        assert!(conversion.markdown().len() < html.len() * 3 + (1 << 21));
        assert!(codes(&conversion).contains(&"relative_urls_unresolved"));
    }
}

#[test]
fn a_long_page_url_with_a_few_links_still_converts_in_full() {
    let page = format!("https://example.com/{}/", "x".repeat(50_000));
    let html = "<p><a href=\"a\">one</a> <a href=\"b\">two</a></p>";
    let options = Options::new().with_url(page.clone());
    let conversion = convert(html, &options).expect("converts");
    assert!(conversion.markdown().contains(&format!("[one]({page}a)")));
    assert!(conversion.markdown().contains(&format!("[two]({page}b)")));
    assert!(!codes(&conversion).contains(&"relative_urls_unresolved"));
}

#[test]
fn an_image_with_many_ascending_candidates_stays_within_the_resolving_budget() {
    let candidates: Vec<String> = (1..=20_000).map(|i| format!("i{i}.png {i}w")).collect();
    let html = format!(
        "<base href=\"https://example.com/{}/\"><p><img alt=\"a\" srcset=\"{}\"></p>",
        "x".repeat(7_880),
        candidates.join(", ")
    );
    let options = Options::new().with_mode(Mode::Full);
    let conversion = convert(&html, &options).expect("converts");
    // The widest candidate is the last; past the budget it stays as written.
    assert!(
        conversion.markdown().contains("](i20000.png)"),
        "{}",
        conversion.markdown()
    );
}
