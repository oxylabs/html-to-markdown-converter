//! Nesting 1,000 and 1,000,000 levels deep converts on the same small thread stack, so stack use
//! does not grow with depth; parse time stays linear thanks to the depth guard.
#![expect(
    clippy::expect_used,
    reason = "a failed conversion or a crashed thread should stop the test"
)]

use html_to_markdown_converter::{Mode, Options, WarningCode, convert};

/// A small stack: well below the 2 MiB a spawned thread gets by default.
const STACK: usize = 512 * 1024;

fn nested(open: &str, levels: usize) -> String {
    let mut html = String::with_capacity(levels * open.len() + 64);
    html.push_str("<!DOCTYPE html><html><body>");
    for _ in 0..levels {
        html.push_str(open);
    }
    html.push_str("deep text</body></html>");
    html
}

/// Converts on a thread with the small stack; returns the Markdown and the warning codes.
fn convert_on_small_stack(html: String, mode: Mode) -> (String, Vec<WarningCode>) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let conversion = convert(&html, &Options::new().with_mode(mode)).expect("converts");
            // The pages hold only "deep text": their verdict is `empty`, which is not checked here.
            let codes = conversion
                .warnings()
                .iter()
                .map(|w| w.code())
                .filter(|&code| code != WarningCode::ContentUnusable)
                .collect();
            (conversion.into_markdown(), codes)
        })
        .expect("the thread starts")
        .join()
        .expect("the conversion finishes without overflowing the stack")
}

#[test]
fn nesting_1_000_levels() {
    // Nested `<b>` is one strong span; lists and quotes nest 32 levels deep, here all on one
    // line.
    let lists = format!("{}deep text\n", "- ".repeat(32));
    let quotes = format!("{}deep text\n", "> ".repeat(32));
    for (open, expected) in [
        ("<div>", "deep text\n"),
        ("<b>", "**deep text**\n"),
        ("<span>", "deep text\n"),
        ("<section>", "deep text\n"),
        ("<ul><li>", lists.as_str()),
        ("<blockquote>", quotes.as_str()),
    ] {
        for mode in [Mode::Full, Mode::Llm] {
            let (markdown, warnings) = convert_on_small_stack(nested(open, 1_000), mode);
            assert_eq!(markdown, expected, "{open} in {mode}");
            assert_eq!(
                warnings,
                [WarningCode::DepthLimitFlattened],
                "{open} in {mode}"
            );
        }
    }
}

#[test]
fn nesting_1_000_000_levels() {
    let (markdown, warnings) = convert_on_small_stack(nested("<div>", 1_000_000), Mode::Full);
    assert_eq!(markdown, "deep text\n");
    assert_eq!(warnings, [WarningCode::DepthLimitFlattened]);
}

#[test]
fn lists_50_000_levels() {
    let (markdown, warnings) = convert_on_small_stack(nested("<ul><li>", 50_000), Mode::Full);
    assert_eq!(markdown, format!("{}deep text\n", "- ".repeat(32)));
    assert_eq!(warnings, [WarningCode::DepthLimitFlattened]);
}

#[test]
fn unclosed_table_with_10_000_rows() {
    let mut html = String::from("<table><tr><th>n</th><th>square</th>");
    for n in 0..10_000u32 {
        html.push_str(&format!("<tr><td>{n}<td>{}", n * n));
    }
    let (markdown, warnings) = convert_on_small_stack(html, Mode::Full);
    assert_eq!(markdown.lines().count(), 10_002);
    assert!(markdown.starts_with("| n | square |\n| --- | --- |\n| 0 | 0 |\n"));
    assert!(markdown.ends_with("| 9999 | 99980001 |\n"));
    assert!(warnings.is_empty());
}

#[test]
fn self_closing_non_void_tags_nest_and_are_flattened_past_max_depth() {
    // HTML ignores the slash of a `<div/>`: each one opens a div that stays open.
    let (markdown, codes) = convert_on_small_stack(nested("<div/>", 1_000), Mode::Full);
    assert_eq!(markdown, "deep text\n");
    assert!(
        codes.contains(&WarningCode::DepthLimitFlattened),
        "{codes:?}"
    );
    // Void elements and self-closing SVG elements are closed at once: nothing nests.
    for html in [
        nested("<br/>", 1_000),
        nested("<img src=\"a.png\" alt=\"\"/>", 1_000),
        nested("<input/>", 1_000),
        format!(
            "<!DOCTYPE html><html><body><svg>{}</svg>deep text</body></html>",
            "<rect/>".repeat(1_000)
        ),
    ] {
        let (_, codes) = convert_on_small_stack(html, Mode::Full);
        assert!(
            !codes.contains(&WarningCode::DepthLimitFlattened),
            "{codes:?}"
        );
    }
}

#[test]
fn self_closing_svg_and_math_past_max_depth_flatten_nothing() {
    // In HTML content `<svg/>` and `<math/>` are closed at once, as void elements are: past
    // max_depth they hold nothing, so nothing more is flattened for them.
    let convert_deep = |icons: &str| {
        let html = format!(
            "<!DOCTYPE html><html><body>{}{icons}deep text<svg><title>Logo</title></svg></body></html>",
            "<div>".repeat(1_000)
        );
        let conversion = convert(&html, &Options::new().with_mode(Mode::Full)).expect("converts");
        let flattened = conversion
            .warnings()
            .iter()
            .find(|warning| warning.code() == WarningCode::DepthLimitFlattened)
            .map(|warning| warning.count());
        (conversion.into_markdown(), flattened)
    };
    assert_eq!(convert_deep(&"<svg/><math/>".repeat(10)), convert_deep(""));
}
