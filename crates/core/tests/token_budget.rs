//! The token budget at its edges: a budget too small for the first block still says the output
//! was cut, and a larger budget never gives less.

use html_to_markdown_converter::{Options, WarningCode, convert};

fn page() -> String {
    let paragraph =
        "<p>This is a real paragraph with plenty of words in it to look like content.</p>";
    format!(
        "<title>T</title><main><h1>Title</h1>{}</main>",
        paragraph.repeat(10)
    )
}

#[test]
fn a_budget_too_small_for_the_first_block_says_the_output_was_cut() {
    for header in [true, false] {
        let options = Options::new()
            .with_max_tokens(1)
            .with_metadata_header(header);
        let result = convert(&page(), &options).expect("converts");
        assert!(
            result.truncated(),
            "header {header}: {:?}",
            result.markdown()
        );
        let codes: Vec<_> = result.warnings().iter().map(|w| w.code()).collect();
        assert!(codes.contains(&WarningCode::Truncated), "{codes:?}");
        // The warning still gives the size of the whole output.
        let truncated = result
            .warnings()
            .iter()
            .find(|w| w.code() == WarningCode::Truncated)
            .expect("warned");
        assert!(
            !truncated.message().contains("about 0 tokens"),
            "{}",
            truncated.message()
        );
        assert!(
            !codes.contains(&WarningCode::ExtractionFallback),
            "{codes:?}"
        );
    }
}

#[test]
fn a_larger_budget_never_gives_less() {
    let html = page();
    let mut previous = 0;
    for max in 1..120 {
        let result = convert(&html, &Options::new().with_max_tokens(max)).expect("converts");
        let body = result
            .markdown()
            .rsplit_once("---\n\n")
            .map_or(result.markdown(), |(_, body)| body)
            .len();
        assert!(
            body >= previous,
            "max_tokens {max}: {body} bytes of body after {previous}"
        );
        previous = body;
    }
}

#[test]
fn a_cut_inside_the_first_block_never_leaves_a_bare_marker_or_a_dangling_break() {
    let cut = |html: &str, max: u64| {
        let options = Options::new()
            .with_max_tokens(max)
            .with_metadata_header(false);
        convert(html, &options)
            .expect("converts")
            .markdown()
            .to_owned()
    };
    for max in 1..12 {
        for html in [
            "<main><h1>Hello wonderful world and some more words</h1></main>",
            "<main><ul><li>Hello wonderful world and some more words</li></ul></main>",
            "<main><ol><li>Hello wonderful world and some more words</li></ol></main>",
            "<main><blockquote>Hello wonderful world and some more words</blockquote></main>",
        ] {
            let markdown = cut(html, max);
            let text = markdown.trim();
            assert!(
                text.is_empty() || text.chars().any(char::is_alphabetic),
                "{max} {html}: {markdown:?}"
            );
        }
        let markdown = cut(
            "<main><p>first line here<br>second line here<br>third line is a lot longer than both of them</p></main>",
            max,
        );
        assert!(!markdown.trim_end().ends_with('\\'), "{max}: {markdown:?}");
    }
}

#[test]
fn full_mode_counts_tokens_too_and_is_never_cut() {
    use html_to_markdown_converter::Mode;
    let options = Options::new().with_mode(Mode::Full).with_max_tokens(5);
    let result = convert(&page(), &options).expect("converts");
    assert!(
        result.token_count().is_some_and(|count| count > 5),
        "{:?}",
        result.token_count()
    );
    assert_eq!(result.tokenizer(), Some("estimate-v1"));
    assert!(!result.truncated());
}

#[test]
fn a_header_dropped_to_fit_the_budget_is_a_cut_too() {
    let description = "A very long description of the page. ".repeat(20);
    let html = format!(
        "<title>Title</title><meta name=\"description\" content=\"{description}\"><main><p>Short body.</p></main>"
    );
    let result = convert(&html, &Options::new().with_max_tokens(30)).expect("converts");
    assert_eq!(result.markdown(), "Short body.\n");
    assert!(result.truncated());
    assert!(
        result
            .warnings()
            .iter()
            .any(|warning| warning.code().as_str() == "truncated"),
        "{:?}",
        result.warnings()
    );
}

#[test]
fn a_first_block_of_several_lines_is_cut_inside_its_first_line_too() {
    // A first line too long for the budget is cut between words, as a one-line block is.
    let words = "word ".repeat(300);
    let cut = |html: &str| {
        let options = Options::new()
            .with_max_tokens(20)
            .with_metadata_header(false);
        let result = convert(html, &options).expect("converts");
        assert!(result.truncated(), "{html}");
        result.into_markdown()
    };
    let one_line = cut(&format!("<p>{words} more text after the break</p>"));
    assert!(one_line.starts_with("word word"), "{one_line:?}");
    assert_eq!(
        cut(&format!("<p>{words}<br>more text after the break</p>")),
        one_line
    );
    let item = cut(&format!("<ul><li>{words}<li>second item</ul>"));
    assert!(item.starts_with("- word word"), "{item:?}");
    let quote = cut(&format!(
        "<blockquote><p>{words}</p><p>second</p></blockquote>"
    ));
    assert!(quote.starts_with("> word word"), "{quote:?}");
}

#[test]
fn a_cut_inside_styled_text_closes_what_it_leaves_open() {
    let balanced = |markdown: &str| {
        let strong = markdown.matches("**").count();
        let single = markdown.replace("**", "").matches('*').count();
        strong.is_multiple_of(2)
            && single.is_multiple_of(2)
            && markdown.matches("~~").count().is_multiple_of(2)
            && markdown.matches("<sub>").count() == markdown.matches("</sub>").count()
    };
    let pages = [
        "<main><p><strong>bold words that go on and on for quite a while</strong> then plain words and <em>some emphasis here too</em> and <del>struck words here</del> and H<sub>2 words</sub>O end</p></main>",
        "<main><p><strong><em>bold italic words that go on for a while</em> and bold</strong> after</p></main>",
        "<main><p><strong>first bold line here<br>second bold line here<br>third line</strong> after</p></main>",
        "<main><ul><li><strong>a bold item with many words in it</strong></li></ul></main>",
    ];
    for html in pages {
        for max in 1..40 {
            let options = Options::new()
                .with_max_tokens(max)
                .with_metadata_header(false);
            let markdown = convert(html, &options).expect("converts").into_markdown();
            assert!(balanced(&markdown), "{max} {html}: {markdown:?}");
        }
    }
}

/// A page whose short opening is followed by one long list, and by one long table.
fn opening_then(block: &str) -> String {
    format!("<title>T</title><main><h1>All videos</h1><p>Sort by</p>{block}</main>")
}

fn list_page() -> String {
    let item = |n: usize| {
        format!(
            "<li><h3>Programme {n}</h3><p>A documentary about the sea and the people who live by it.</p></li>"
        )
    };
    opening_then(&format!(
        "<ul>{}</ul>",
        (0..60).map(item).collect::<String>()
    ))
}

fn table_page() -> String {
    let row =
        |n: usize| format!("<tr><td>Row {n}</td><td>A value with several words in it</td></tr>");
    opening_then(&format!(
        "<table><tr><th>Name</th><th>Value</th></tr>{}</table>",
        (0..60).map(row).collect::<String>()
    ))
}

#[test]
fn a_list_or_table_that_does_not_fit_keeps_its_first_whole_items() {
    for (html, start) in [
        (list_page(), "- ### Programme 0"),
        (table_page(), "| Name | Value |"),
    ] {
        let options = Options::new()
            .with_max_tokens(200)
            .with_metadata_header(false);
        let result = convert(&html, &options).expect("converts");
        let markdown = result.markdown();
        assert!(result.truncated(), "{markdown}");
        assert!(markdown.contains(start), "{markdown}");
        let tokens = result.token_count().expect("counted");
        assert!((100..=200).contains(&tokens), "{tokens} tokens: {markdown}");
        // Whole items only: the last line ends an item or a row.
        let last = markdown.trim_end().lines().last().unwrap_or_default();
        assert!(
            last.ends_with("by it.") || last.ends_with("words in it |"),
            "{last:?}"
        );
    }
}

#[test]
fn a_larger_budget_never_gives_fewer_items() {
    for html in [list_page(), table_page()] {
        let mut previous = 0;
        for max in 1..400 {
            let result = convert(&html, &Options::new().with_max_tokens(max)).expect("converts");
            let tokens = result.token_count().expect("counted");
            assert!(tokens <= max, "max_tokens {max}: {tokens}");
            let body = result.markdown().len();
            assert!(
                body >= previous,
                "max_tokens {max}: {body} after {previous}"
            );
            previous = body;
        }
    }
}

#[test]
fn a_first_line_cut_between_words_stays_within_the_budget() {
    let html = "<main><p>One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty.</p></main>";
    for max in 1..40 {
        let options = Options::new()
            .with_max_tokens(max)
            .with_metadata_header(false);
        let result = convert(html, &options).expect("converts");
        let tokens = result.token_count().expect("counted");
        assert!(
            tokens <= max,
            "max_tokens {max}: {tokens} tokens in {:?}",
            result.markdown()
        );
    }
}

#[test]
fn a_cut_code_block_or_table_keeps_a_whole_frame() {
    let code = "<main><pre><code>let first = 1;\nlet second = 2;\nlet third = 3;\nlet fourth = 4;</code></pre></main>";
    let table = "<main><table><tr><th>Name</th><th>Value</th></tr><tr><td>One</td><td>First value</td></tr><tr><td>Two</td><td>Second value</td></tr></table></main>";
    let cuts = |html: &str| {
        (1..80)
            .map(|max| {
                let options = Options::new()
                    .with_max_tokens(max)
                    .with_metadata_header(false);
                convert(html, &options).expect("converts").into_markdown()
            })
            .collect::<Vec<_>>()
    };
    // A code block keeps its fences and at least one line of code.
    let code_cuts = cuts(code);
    for markdown in &code_cuts {
        let lines: Vec<&str> = markdown.lines().collect();
        assert!(
            markdown.is_empty() || (lines.len() >= 3 && lines.last() == Some(&"```")),
            "{markdown:?}"
        );
    }
    assert!(
        code_cuts.contains(&"```\nlet first = 1;\n```\n".to_owned()),
        "{code_cuts:?}"
    );
    // A table keeps its header and delimiter rows and at least one row of data, as a later
    // table does.
    let table_cuts = cuts(table);
    for markdown in &table_cuts {
        assert!(
            markdown.is_empty() || markdown.lines().count() >= 3,
            "{markdown:?}"
        );
    }
    assert!(
        table_cuts
            .iter()
            .any(|markdown| markdown.lines().count() == 3),
        "{table_cuts:?}"
    );
}

/// The cut warning gives the whole output's size, the token count it has with no budget, at
/// every budget: also when nothing fits, and with or without the header.
#[test]
fn the_cut_warning_gives_the_unbudgeted_token_count() {
    for header in [true, false] {
        let base = Options::new().with_metadata_header(header);
        let whole = convert(&page(), &base)
            .expect("converts")
            .token_count()
            .expect("counted");
        for budget in 1..whole {
            let result = convert(&page(), &base.clone().with_max_tokens(budget)).expect("converts");
            let truncated = result
                .warnings()
                .iter()
                .find(|w| w.code() == WarningCode::Truncated)
                .expect("warned");
            assert!(
                truncated
                    .message()
                    .ends_with(&format!("about {whole} tokens")),
                "header {header}, budget {budget}: {}",
                truncated.message()
            );
        }
    }
}

#[test]
fn a_cut_html_table_keeps_whole_rows_and_is_closed() {
    // Merged cells, and code of several lines in a cell, make tables HTML.
    let merged = "<table><tr><th>Name</th><th>Value</th></tr><tr><td rowspan=\"2\">One</td><td>First value of many words</td></tr><tr><td>Second value of many words</td></tr><tr><td>Three</td><td>Third value of many words</td></tr></table>";
    let code = "<table><tr><th>Lang</th><th>Code</th></tr><tr><td>Python</td><td><pre>def hello():\n    print(\"hi\")\n    return True</pre></td></tr><tr><td>JS</td><td><pre>function hello() {\n    return true;\n}</pre></td></tr></table>";
    for table in [merged, code] {
        for before in ["", "<p>Intro paragraph before the table.</p>"] {
            let html = format!("<main>{before}{table}</main>");
            let mut previous = 0;
            let mut rows_kept = Vec::new();
            for max in 1..200 {
                let options = Options::new()
                    .with_max_tokens(max)
                    .with_metadata_header(false);
                let result = convert(&html, &options).expect("converts");
                let markdown = result.markdown();
                let tokens = result.token_count().expect("counted");
                assert!(tokens <= max, "max_tokens {max}: {tokens} in {markdown:?}");
                assert!(markdown.len() >= previous, "max_tokens {max}: {markdown:?}");
                previous = markdown.len();
                if let Some(at) = markdown.find("<table>") {
                    let table = markdown.get(at..).unwrap_or_default();
                    assert!(table.trim_end().ends_with("</table>"), "{markdown:?}");
                    for (open, close) in [("<tr>", "</tr>"), ("<pre>", "</pre>")] {
                        assert_eq!(
                            table.matches(open).count(),
                            table.matches(close).count(),
                            "{markdown:?}"
                        );
                    }
                    // No cell spans past the last row kept, and a row of data is kept with
                    // the header.
                    let rows = table.matches("<tr>").count();
                    if rows == 2 {
                        assert!(!table.contains("rowspan"), "{markdown:?}");
                    }
                    assert!(rows >= 2, "max_tokens {max}: {markdown:?}");
                    rows_kept.push(rows);
                }
            }
            for rows in 2..=3 {
                assert!(rows_kept.contains(&rows), "{html}: {rows_kept:?}");
            }
        }
    }
}

/// Whether every code span of `markdown` is closed: a run of backticks opens one that only a run
/// of the same length closes; a backslash escapes a backtick outside code spans only.
fn code_spans_closed(markdown: &str) -> bool {
    let mut open = 0;
    let mut chars = markdown.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && open == 0 {
            chars.next();
        } else if c == '`' {
            let mut run = 1;
            while chars.next_if_eq(&'`').is_some() {
                run += 1;
            }
            if open == 0 {
                open = run;
            } else if run == open {
                open = 0;
            }
        }
    }
    open == 0
}

/// A line cut between words keeps as many words as fit: an unmatched parenthesis, an escaped
/// bracket or backtick, or a bracket in code does not stop the cut, which never falls inside a
/// code span, a link or its address. Text without spaces, such as Chinese, is cut between its
/// characters.
#[test]
fn a_line_is_cut_where_its_words_fit_and_never_inside_code_or_a_link() {
    let words = (1..60)
        .map(|n| format!("word{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    let lines = [
        format!("Step 1) {words}"),
        format!("Smiley :) {words}"),
        format!("Array [0 {words}"),
        format!("Literal ` mark {words}"),
        format!("Call <code>f(</code> then {words}"),
        format!("Use <code>a ` b</code> then {words}"),
        format!(
            "See <a href=\"https://example.com/a(1)\">the [linked] page text here</a> and {words}"
        ),
        format!("<strong>Important (note:</strong> {words}"),
        "\u{8fd9}\u{662f}\u{4e00}\u{4e2a}\u{6d4b}\u{8bd5}\u{3002}".repeat(30),
    ];
    for line in &lines {
        let html = format!("<main><p>{line}</p></main>");
        let whole = convert(&html, &Options::new().with_metadata_header(false))
            .expect("converts")
            .token_count()
            .expect("counted");
        for max in 1..80 {
            let options = Options::new()
                .with_max_tokens(max)
                .with_metadata_header(false);
            let result = convert(&html, &options).expect("converts");
            let markdown = result.markdown();
            let tokens = result.token_count().expect("counted");
            assert!(
                tokens <= max,
                "{line}: max_tokens {max}: {tokens} in {markdown:?}"
            );
            assert!(
                code_spans_closed(markdown),
                "{line}: max_tokens {max}: {markdown:?}"
            );
            assert!(
                markdown.matches("](").count()
                    == markdown.matches('[').count() - markdown.matches("\\[").count(),
                "{line}: max_tokens {max}: {markdown:?}"
            );
            // Most of a budget of 40 tokens is used, unless the whole line is shorter.
            if max == 40 && whole > 40 {
                assert!(tokens >= 30, "{line}: {tokens} tokens in {markdown:?}");
            }
        }
    }
}

/// How many lines open or close a code block, in a list item or a quote too.
fn fence_count(markdown: &str) -> usize {
    markdown
        .lines()
        .filter(|line| line.trim_start_matches(['>', ' ', '-']).starts_with("```"))
        .count()
}

/// Whether every `*` outside code spans, autolinks and escapes is matched: an even count.
fn stars_even(markdown: &str) -> bool {
    let (mut stars, mut code, mut angle) = (0u32, false, false);
    let mut chars = markdown.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if !code => {
                chars.next();
            }
            '`' => code = !code,
            '<' if !code => angle = true,
            '>' if !code => angle = false,
            '*' if !code && !angle => stars += 1,
            _ => {}
        }
    }
    stars.is_multiple_of(2)
}

/// A cut never leaves what the renderer wrote half open or turned into another block: an
/// autolink is kept whole, a code block or table inside a list or quote is kept whole or left
/// out, the emphasis it opens is closed, and no thematic break or heading closing sequence is
/// made of text. When the budget is too small for anything, the page is not said to have no
/// main content.
#[test]
fn a_cut_leaves_nothing_half_open_inside_lists_quotes_and_links() {
    type Check = fn(&str) -> bool;
    let cases: [(&str, Check); 14] = [
        (
            "<p><a href=\"https://example.com/日本語テスト記事一覧ページ\">https://example.com/日本語テスト記事一覧ページ</a></p>",
            |md| md.is_empty() || md.contains("ページ>"),
        ),
        (
            "<p><a href=\"https://example.com/*foo\">https://example.com/*foo</a> word1 word2 word3 word4 word5</p>",
            |md| !md.trim_end().ends_with('*'),
        ),
        (
            "<p><a href=\"mailto:*a@example.com\">*a@example.com</a> word1 word2 word3 word4 word5</p>",
            |md| !md.trim_end().ends_with('*'),
        ),
        (
            "<ul><li>Item one<pre><code class=\"language-python\">def a():\n    x = 1\n    y = 2\n    z = 3\n</code></pre></li><li>Item two</li></ul>",
            |md| fence_count(md).is_multiple_of(2),
        ),
        (
            "<blockquote><pre><code class=\"language-python\">def a():\n    x = 1\n    y = 2\n</code></pre></blockquote>",
            |md| fence_count(md).is_multiple_of(2),
        ),
        (
            "<blockquote><table><tr><th colspan=\"2\">Header</th></tr><tr><td>A1</td><td>B1</td></tr><tr><td>A2</td><td>B2</td></tr></table></blockquote>",
            |md| md.matches("<table>").count() == md.matches("</table>").count(),
        ),
        (
            "<blockquote><table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table></blockquote>",
            |md| !md.contains("| --- |") || md.contains("| 1 | 2 |"),
        ),
        (
            "<ul><li><p>First para of item one with words.</p><p>Second para of item one with words.</p></li><li><p>Item two.</p></li></ul>",
            |md| !md.ends_with("\n\n"),
        ),
        (
            "<p><em>alpha<strong>beta</strong> gamma delta epsilon</em></p>",
            stars_even,
        ),
        (
            "<p><strong>alpha<em>beta</em>gamma delta epsilon</strong></p>",
            stars_even,
        ),
        (
            "<p><em>日本語\u{3000}テスト文章の続き</em></p>",
            |md| !md.contains("\u{3000}*"),
        ),
        (
            "<p>| <em>first line words<br>second line words<br>third line words<br>fourth line words</em></p>",
            |md| stars_even(md) && !md.trim_end().ends_with('\\'),
        ),
        ("<p>--- foo bar<br>second line</p>", |md| {
            md.lines().all(|line| line.trim() != "---")
        }),
        (
            "<h1>Title ## more words following after the hashes</h1>",
            |md| !md.trim_end().ends_with(" ##"),
        ),
    ];
    for (body, check) in cases {
        let html = format!("<main>{body}</main>");
        for max in 1..80 {
            let options = Options::new()
                .with_max_tokens(max)
                .with_metadata_header(false);
            let result = convert(&html, &options).expect("converts");
            let markdown = result.markdown();
            assert!(check(markdown), "{body}: max_tokens {max}: {markdown:?}");
            assert!(
                result.token_count().expect("counted") <= max,
                "{body}: max_tokens {max}: {markdown:?}"
            );
            if result.truncated() {
                assert!(
                    result
                        .warnings()
                        .iter()
                        .all(|warning| warning.code() != WarningCode::NoMainContent),
                    "{body}: max_tokens {max}"
                );
            }
        }
    }
}

/// A word cut keeps the words before an autolink that holds a `[`, and a list in the first block
/// keeps whole items when one fits.
#[test]
fn an_autolink_with_a_bracket_and_a_first_list_are_cut_as_other_text() {
    let cut = |body: &str, max: u64| {
        let options = Options::new()
            .with_max_tokens(max)
            .with_metadata_header(false);
        convert(&format!("<main>{body}</main>"), &options)
            .expect("converts")
            .markdown()
            .to_owned()
    };
    let bracket = cut(
        "<p><a href=\"https://example.com/[a\">https://example.com/[a</a> word1 word2 word3 word4 word5</p>",
        21,
    );
    assert!(
        bracket.starts_with("<https://example.com/[a> word1"),
        "{bracket:?}"
    );
    let list = cut(
        "<ul><li>First item with a few words.</li><li>Second item with a good many more words in it than the first.</li></ul>",
        14,
    );
    assert_eq!(list, "- First item with a few words.\n");
}

/// A table written as HTML whose header is two rows of header cells, without a head, keeps a
/// row of data or goes.
#[test]
fn a_cut_html_table_with_two_header_rows_keeps_a_row_of_data() {
    let html = "<main><table><tr><th rowspan=\"2\">Name</th><th colspan=\"2\">Scores</th></tr><tr><th>Math</th><th>Art</th></tr><tr><td>Alice</td><td>90</td><td>95</td></tr><tr><td>Bob</td><td>80</td><td>85</td></tr></table></main>";
    for max in 1..120 {
        let options = Options::new()
            .with_max_tokens(max)
            .with_metadata_header(false);
        let result = convert(html, &options).expect("converts");
        let markdown = result.markdown();
        assert!(
            markdown.is_empty() || markdown.contains("<td>Alice</td>"),
            "max_tokens {max}: {markdown:?}"
        );
    }
}
