//! Worst-case inputs convert in time that grows linearly with their size. Wall-clock time is
//! noisy on shared machines, so these run only when asked:
//! `cargo test --release --test linear_time -- --ignored`.
#![expect(
    clippy::expect_used,
    reason = "a failed conversion should stop the test"
)]

use std::time::{Duration, Instant};

use html_to_markdown_converter::{Mode, Options, convert};

/// The best of a few runs, in both modes.
fn best_time(html: &str) -> Duration {
    (0..5)
        .map(|_| {
            let start = Instant::now();
            for mode in [Mode::Full, Mode::Llm] {
                convert(html, &Options::new().with_mode(mode)).expect("converts");
            }
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

/// Eight times the input may take at most 24 times as long: generous for noise and caches,
/// while quadratic growth would take 64 times.
fn assert_linear(name: &str, make: impl Fn(usize) -> String, small: usize) {
    let (base, large) = (best_time(&make(small)), best_time(&make(small * 8)));
    let ratio = large.as_secs_f64() / base.as_secs_f64().max(1e-6);
    println!("{name}: {base:?} -> {large:?} (x{ratio:.1})");
    assert!(
        ratio < 24.0,
        "{name} grows faster than linearly: x{ratio:.1}"
    );
}

/// A name, a maker of inputs of a given size, and the smaller size.
type Input = (&'static str, fn(usize) -> String, usize);

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn worst_case_inputs_grow_linearly() {
    let inputs: [Input; 45] = [
        ("nested div", |n| "<div>".repeat(n) + "x", 20_000),
        (
            "switches in cookie-named panels",
            |n| {
                format!(
                    "<div class=\"cookie-panel\">{}</div><p>Text of the page.</p>",
                    "<div><label class=\"cookie-switch\"><input type=\"checkbox\"></label><p class=\"cookie-text\">a kind of storage</p></div>".repeat(n)
                )
            },
            5_000,
        ),
        (
            "many small panels of cookie-named switches",
            |n| {
                format!(
                    "{}<p>Text of the page, long enough to be read as its content.</p>",
                    "<b><input type=\"checkbox\" class=\"cookie\"><input type=\"checkbox\" class=\"cookie\"><input type=\"checkbox\" class=\"cookie\"></b>".repeat(n)
                )
            },
            20_000,
        ),
        (
            "posts of a thread with alternating classes",
            |n| {
                "<div class=\"post bg1\"><p>A post with enough words in it to count as prose for the scoring of the page.</p></div><div class=\"post bg2\"><p>Another post with enough words in it to count as prose for the page.</p></div>".repeat(n)
            },
            2_500,
        ),
        (
            "posts of a long thread",
            |n| {
                "<div class=\"post\"><div class=\"user\">u</div><div class=\"body\"><p>A post with enough words in it to count as prose for the scoring of the page.</p></div></div>".repeat(n)
            },
            5_000,
        ),
        (
            "visual copies beside screen-reader text",
            |n| {
                format!(
                    "<main><p>{}</p></main>",
                    "<a href=\"/n\"><span class=\"sr-only\">a headline here</span><span aria-hidden=\"true\">a headline here</span></a>".repeat(n)
                )
            },
            5_000,
        ),
        (
            "id rules hiding elements, in nested blocks",
            |n| {
                format!(
                    "<style>{}{}</style>{}",
                    "#a{display:none}@media x{#b{display:block}".repeat(n),
                    "}".repeat(n),
                    "<div id=a><p>hidden by the style sheet</p></div><div id=b>shown</div>"
                        .repeat(n)
                )
            },
            2_000,
        ),
        (
            "frames with fallback text",
            |n| "<iframe src=\"/f\">fallback text in a frame</iframe>".repeat(n),
            5_000,
        ),
        (
            "frames left open in noscript",
            |n| "<noscript><iframe src=\"/f\"></noscript><p>text</p>".repeat(n),
            5_000,
        ),
        ("unclosed b", |n| "<b>".repeat(n) + "x", 5_000),
        ("nested lists", |n| "<ul><li>x".repeat(n), 5_000),
        ("nested quotes", |n| "<blockquote>x".repeat(n), 5_000),
        (
            "table rows",
            |n| format!("<table>{}</table>", "<tr><td>a<td>b|c".repeat(n)),
            5_000,
        ),
        (
            "table cells",
            |n| format!("<table><tr>{}</table>", "<td>x".repeat(n)),
            5_000,
        ),
        (
            "a cell spanning every row",
            |n| {
                format!(
                    "<table><tr><td rowspan=0>a<td>b{}</table>",
                    "<tr><td>c".repeat(n)
                )
            },
            5_000,
        ),
        (
            "wide spans in every row",
            |n| format!("<table>{}</table>", "<tr><td colspan=50>a<td>b".repeat(n)),
            2_000,
        ),
        (
            "tables nested in a data table",
            |n| {
                format!(
                    "<table><tr><th>a<th>b{}</table>",
                    "<tr><td>x<td><table><tr><td>y<td>z</table>".repeat(n)
                )
            },
            2_000,
        ),
        (
            "groups of rows in tables of their own",
            |n| {
                format!(
                    "<table><tr><th>a<th>b{}</table>",
                    "<tr><td colspan=2><table><tr><td>x<td>y<tr><td>z</table>".repeat(n)
                )
            },
            2_000,
        ),
        (
            "groups of rows nested in each other",
            |n| {
                format!(
                    "<table><tr><th>a<th>b{}",
                    "<tr><td colspan=2><table><tr><td>x<td>y".repeat(n)
                )
            },
            1_000,
        ),
        (
            "tables alone in rows without a header",
            |n| "<table><tr><td><table><tr><td>x</table><tr><td>".repeat(n),
            1_000,
        ),
        (
            "data tables nested in cells, deep",
            |n| "<table><tr><th>a<th>b<tr><td>x<td>".repeat(n),
            1_000,
        ),
        (
            "a table laid out in parts, many parts",
            |n| {
                format!(
                    "<table cellpadding=0><tr><td><table><tr><th>a<th>b</table>{}</table>",
                    "<tr><td><table><tr><td>x<td>y</table>".repeat(n)
                )
            },
            5_000,
        ),
        (
            "tables laid out in parts, nested in cells",
            |n| {
                "<table cellpadding=0><tr><td><table><tr><th>a<th>b</table><tr><td><table><tr><td>x<td>".repeat(n)
            },
            500,
        ),
        (
            "an ordered list in a cell, long",
            |n| {
                format!(
                    "<table><tr><th>a<th>b<tr><td colspan=2><ol>{}</ol></table>",
                    "<li>x".repeat(n)
                )
            },
            20_000,
        ),
        (
            "rows spanning a headed table, many",
            |n| {
                format!(
                    "<table><tr><th>a<th>b{}</table>",
                    "<tr><td colspan=2><h2>g</h2><tr><td>x<td>y".repeat(n)
                )
            },
            5_000,
        ),
        (
            "alt text between words, many",
            |n| format!("<p>{}</p>", "w<img alt=\"icon\">w".repeat(n)),
            20_000,
        ),
        (
            "spans shown as blocks, nested",
            |n| "<span style=\"display:block\">x".repeat(n),
            5_000,
        ),
        (
            "long text",
            |n| format!("<p>{}</p>", "word ".repeat(n)),
            50_000,
        ),
        (
            "long attribute",
            |n| format!("<a title=\"{}\" href=\"/\">t</a>", "x".repeat(n)),
            200_000,
        ),
        (
            "emphasis runs",
            |n| format!("<p>{}</p>", "<b>a</b><i>*</i>".repeat(n)),
            2_000,
        ),
        (
            "links",
            |n| format!("<p>{}</p>", "<a href=\"/x?a=1\">l</a> ".repeat(n)),
            5_000,
        ),
        (
            "images",
            |n| format!("<p>{}</p>", "<img src=\"/i.png\" alt=\"a\">".repeat(n)),
            5_000,
        ),
        (
            "list items",
            |n| format!("<ol>{}</ol>", "<li>item".repeat(n)),
            5_000,
        ),
        (
            "hard breaks",
            |n| format!("<p>{}</p>", "a<br>".repeat(n)),
            10_000,
        ),
        (
            "code",
            |n| format!("<pre>{}</pre>", "```x\n".repeat(n)),
            20_000,
        ),
        (
            "boilerplate-named siblings",
            |n| {
                format!(
                    "<main><h1>t</h1>{}</main>",
                    "<div class=\"item widget\"><p>an item with a few words</p></div>".repeat(n)
                )
            },
            2_000,
        ),
        (
            "nested hidden slides",
            |n| {
                "<div class=\"s\"><div class=\"s\" aria-hidden=\"true\">a slide</div>".repeat(n)
                    + "x"
            },
            2_000,
        ),
        (
            "nested link blocks",
            |n| {
                "<div><a href=\"/a\">a</a> <a href=\"/b\">b</a> <a href=\"/c\">c</a>".repeat(n)
                    + "<a href=\"/h\"><h3>headline</h3></a>"
            },
            2_000,
        ),
        (
            "hidden siblings",
            |n| {
                (0..n)
                    .map(|i| format!("<p class=\"c{i}\" aria-hidden=\"true\">hidden {i}</p>"))
                    .collect::<String>()
            },
            2_000,
        ),
        (
            "hidden slides beside the active one",
            |n| {
                let slides: String = (0..n)
                    .map(|i| format!("<p class=\"s c{i}\" aria-hidden=\"true\">slide {i}</p>"))
                    .collect();
                format!("<main><p class=\"s active\">a slide</p>{slides}</main>")
            },
            2_000,
        ),
        (
            "hidden slides like one with much in it",
            |n| {
                format!(
                    "<main><p class=\"s active\">{}</p>{}</main>",
                    "<i></i>".repeat(n),
                    "<p class=\"s\" aria-hidden=\"true\"></p>".repeat(n)
                )
            },
            2_000,
        ),
        (
            "closed panels nested in each other",
            |n| {
                let open: String = (0..n)
                    .map(|i| {
                        format!(
                            "<button aria-expanded=\"false\" aria-controls=\"p{i}\">b{i}</button>\
                             <div id=\"p{i}\" aria-hidden=\"true\">"
                        )
                    })
                    .collect();
                format!(
                    "<main><p>{}</p>{open}{}x",
                    "A text longer than what the panels hold. ".repeat(100),
                    "<i></i>".repeat(200 * n)
                )
            },
            50,
        ),
        (
            "closed panels deep in the page",
            |n| {
                let panels: String = (0..100 * n)
                    .map(|i| format!("<i id=\"p{i}\" aria-hidden=\"true\">x</i><b aria-controls=\"p{i}\"></b>"))
                    .collect();
                format!(
                    "<main><p>{}</p>{}{panels}",
                    "A text longer than what the panels hold. ".repeat(100 * n),
                    "<div class=\"a b-c d\">".repeat(n)
                )
            },
            50,
        ),
        (
            "closed panels with their buttons",
            |n| {
                (0..n)
                    .map(|i| {
                        format!(
                            "<button aria-expanded=\"false\" aria-controls=\"p{i}\">b{i}</button>\
                             <div id=\"p{i}\" aria-hidden=\"true\"><p>answer {i}</p></div>"
                        )
                    })
                    .collect::<String>()
            },
            1_000,
        ),
        (
            "one control of many panels",
            |n| {
                let names: String = (0..n).map(|i| format!("p{i} ")).collect();
                let panels: String = (0..n)
                    .map(|i| format!("<div id=\"p{i}\" aria-hidden=\"true\">{i}</div>"))
                    .collect();
                format!(
                    "<button aria-expanded=\"false\" aria-controls=\"{names}\">b</button>{panels}"
                )
            },
            2_000,
        ),
    ];
    for (name, make, small) in inputs {
        assert_linear(name, make, small);
    }
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn links_against_a_long_base_grow_linearly() {
    // The base grows with the input too: each resolution copies it.
    assert_linear(
        "short links against a long base",
        |n| {
            format!(
                "<base href=\"https://example.com/{}/\"><p>{}</p>",
                "x".repeat(n),
                "<a href=\"a\">l</a> ".repeat(n)
            )
        },
        2_000,
    );
    assert_linear(
        "ascending srcset candidates against a long base",
        |n| {
            let candidates: Vec<String> = (1..=n).map(|i| format!("i{i}.png {i}w")).collect();
            format!(
                "<base href=\"https://example.com/{}/\"><p><img alt=\"a\" srcset=\"{}\"></p>",
                "x".repeat(n),
                candidates.join(", ")
            )
        },
        2_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn reopened_elements_with_long_classes_grow_linearly() {
    // The class grows with the input too: each copy of a formatting element carries it.
    assert_linear(
        "reopened elements with long classes",
        |n| {
            let open: String = (0..100)
                .map(|i| format!("<b class=\"c{i} {}\">", "z".repeat(n)))
                .collect();
            format!("<div>{open}</div>{}", "<div>x</div>".repeat(n))
        },
        500,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn nested_style_rules_grow_linearly() {
    let page = |css: String| format!("<style>{css}</style><p id=a class=b>Text of the page.</p>");
    // The rule around a nested one is found without looking through the at-rules between them.
    assert_linear(
        "nested at-rules",
        |n| page("@x{".repeat(n) + &"}".repeat(n)),
        10_000,
    );
    assert_linear(
        "nested at-rules that set display",
        |n| page("#a{".to_owned() + &"@x{".repeat(n) + &"display:x}".repeat(n) + "}"),
        10_000,
    );
    // The names of a rule are read once for all the rules nested in it.
    assert_linear(
        "rules nested in one with many selectors",
        |n| page("#a,.b,".repeat(n) + "c{" + &"d{display:x}".repeat(n) + "}"),
        1_000,
    );
    assert_linear(
        "rules nested in one with a comment before each selector",
        |n| page("/**/#a,.b,".repeat(n) + "c{" + &"d{display:x}".repeat(n) + "}"),
        1_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn unclosed_functions_named_like_urls_grow_linearly() {
    let calls = |n: usize| "aurl(".repeat(n);
    assert_linear(
        "a style sheet",
        |n| format!("<style>#a{{display:none;x:{}</style><p>Text.</p>", calls(n)),
        20_000,
    );
    assert_linear(
        "a style attribute",
        |n| format!("<p style=\"display:block;x:{}\">Text.</p>", calls(n)),
        20_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn many_slots_of_one_shadow_root_grow_linearly() {
    assert_linear(
        "named slots and children of one host",
        |n| {
            let slots: String = (0..n)
                .map(|i| format!("<slot name=\"s{i}\"></slot>"))
                .collect();
            format!(
                "<main><div><template shadowrootmode=\"open\">{slots}</template>{}</div></main>",
                "<p>word</p>".repeat(n)
            )
        },
        1_000,
    );
    assert_linear(
        "fallback slots and text children of one host",
        |n| {
            let slots: String = (0..n)
                .map(|i| format!("<slot name=\"s{i}\">f</slot>"))
                .collect();
            format!(
                "<main><div><template shadowrootmode=\"open\">{slots}<slot></slot></template>{}</div></main>",
                "<span>w</span> text ".repeat(n)
            )
        },
        1_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn repeated_html_and_body_tags_grow_linearly() {
    assert_linear(
        "body tags with new attributes",
        |n| {
            let tags: String = (0..n).map(|i| format!("<body b{i}=x>")).collect();
            format!("<body><p>text</p>{tags}")
        },
        4_000,
    );
    assert_linear(
        "html tags with new attributes",
        |n| {
            let tags: String = (0..n).map(|i| format!("<html h{i}=x>")).collect();
            format!("<html><p>text</p>{tags}")
        },
        4_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn many_sibling_buttons_grow_linearly() {
    assert_linear(
        "sibling buttons",
        |n| "<button>b</button><div>x</div>".repeat(n),
        2_500,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn long_class_lists_grow_linearly() {
    assert_linear(
        "long class lists",
        |n| {
            let words = |prefix: char| {
                (0..n)
                    .map(|i| format!("{prefix}{i}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            format!(
                "<div><div class=\"{}\"><p>{}</p></div><div class=\"{}\"><p>x</p></div></div>",
                words('w'),
                "A paragraph with enough words in it to count as the prose of the page. "
                    .repeat(20),
                words('z')
            )
        },
        5_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn streamed_boundaries_without_ends_grow_linearly() {
    assert_linear(
        "streamed boundaries without ends",
        |n| {
            let templates: String = (0..n)
                .map(|i| format!("<template id=\"B:{i}\"></template>"))
                .collect();
            let segments: String = (0..n)
                .map(|i| format!("<div hidden id=\"S:{i}\">x</div>"))
                .collect();
            format!("<p>Some text here.</p>{templates}{segments}")
        },
        2_500,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn foreign_elements_named_like_table_parts_grow_linearly() {
    assert_linear(
        "foreign elements named like table parts",
        |n| format!("<p>Some text.</p><svg>{}x", "<td></x>".repeat(n)),
        2_500,
    );
    assert_linear(
        "foreign templates",
        |n| format!("<p>Some text.</p><math>{}x", "<template></x>".repeat(n)),
        2_500,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn nested_noscripts_grow_linearly() {
    assert_linear(
        "nested noscripts with blocks",
        |n| format!("<p>Some text here.</p>{}x", "<noscript><div>".repeat(n)),
        2_500,
    );
    assert_linear(
        "noscripts after empty elements",
        |n| format!("{}words", "<span></span><noscript>".repeat(n)),
        2_500,
    );
    assert_linear(
        "noscript images after empty elements",
        |n| "<div></div><noscript><img src=/a.png>".repeat(n),
        2_500,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn deeply_nested_lists_grow_linearly() {
    assert_linear(
        "deeply nested lists of wide numbers",
        |n| "<ol start=999999990><li>".repeat(32) + &"a<br>".repeat(n),
        5_000,
    );
    assert_linear(
        "deeply nested quotes",
        |n| "<blockquote>".repeat(32) + &"<p>a".repeat(n),
        5_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn many_articles_and_mains_deep_in_the_page_grow_linearly() {
    // The depth and the number of elements grow together: work per element that climbs to the
    // root would grow with their product.
    assert_linear(
        "articles deep in the page",
        |n| "<div>".repeat(n) + &"<article>x</article>".repeat(n * 50),
        60,
    );
    assert_linear(
        "mains deep in the page",
        |n| "<div>".repeat(n) + &"<main>x</main>".repeat(n * 50),
        60,
    );
    assert_linear(
        "articles with text deep in the page",
        |n| "<div>".repeat(n) + &"<article><p>some text here</p></article>".repeat(n * 50),
        60,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn a_hidden_copy_beside_long_screen_reader_text_grows_linearly() {
    // Each word of one text is looked up among the other's words.
    assert_linear(
        "aria-hidden copy beside screen-reader text",
        |n| {
            let words = |prefix: char| {
                (0..n)
                    .map(|i| format!("{prefix}{i}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            format!(
                "<p>Some text.</p><a href=\"/x\"><span class=\"sr-only\">{}</span><span aria-hidden=\"true\">{}</span></a>",
                words('a'),
                words('b')
            )
        },
        2_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn nested_hidden_copies_around_one_long_text_cost_what_the_page_without_them_costs() {
    // Each hidden element reads its own text to compare it: the same long text, once per level.
    let page = |open: &str| {
        format!(
            "<p>Some text.</p>{}{}",
            open.repeat(500),
            "word ".repeat(400_000)
        )
    };
    let hidden = best_time(&page(
        "<div class=\"s\" aria-hidden=\"true\"><div class=\"s\"></div>",
    ));
    let plain = best_time(&page("<div class=\"s\"><div class=\"s\"></div>"));
    let ratio = hidden.as_secs_f64() / plain.as_secs_f64().max(1e-6);
    println!("nested hidden copies: {plain:?} -> {hidden:?} (x{ratio:.1})");
    // Each level reads only a bounded start of the text, so the cost stays under 10 times the
    // plain page's.
    assert!(ratio < 10.0, "nested hidden copies cost x{ratio:.1}");
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn self_closing_non_void_tags_grow_linearly() {
    // Each `<div/>` opens a div: the depth guard must count them as it counts `<div>`.
    assert_linear(
        "self-closing divs",
        |n| "<p>Text.</p>".to_owned() + &"<div/>".repeat(n) + "x",
        2_000,
    );
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn element_only_content_under_nested_superscripts_costs_what_one_superscript_costs() {
    // Each `<sup>` is checked for a reference marker: the check must not walk the same
    // element-only content again for every `<sup>` around it.
    let page = |depth: usize| {
        format!(
            "<p>Some text.</p>{}{}",
            "<sup>".repeat(depth),
            "<b></b>".repeat(200_000)
        )
    };
    let nested = best_time(&page(500));
    let flat = best_time(&page(1));
    let ratio = nested.as_secs_f64() / flat.as_secs_f64().max(1e-6);
    println!("nested superscripts: {flat:?} -> {nested:?} (x{ratio:.1})");
    assert!(ratio < 3.0, "nested superscripts cost x{ratio:.1}");
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn nested_one_line_code_blocks_cost_what_one_costs() {
    // Whether a code block in a cell or a code span, or a code element whose style keeps its
    // line breaks, has lines is read once: one of one line inside another is one line too, and
    // is not read again.
    let places = [
        (
            "<table><tr><th>A</th><th>B</th></tr><tr><td>a</td><td>",
            "</td></tr></table>",
        ),
        ("<div><code>", "</code></div>"),
        ("<div>", "</div>"),
    ];
    let blocks = [
        ("<pre>", "</pre>"),
        ("<code style=\"white-space:pre\">", "</code>"),
    ];
    for (place, close) in places {
        for (open, end) in blocks {
            let page = |depth: usize| {
                format!(
                    "<p>Some text.</p>{place}{}{}{}{close}",
                    open.repeat(depth),
                    "<b>x</b>".repeat(100_000),
                    end.repeat(depth),
                )
            };
            let nested = best_time(&page(400));
            let flat = best_time(&page(1));
            let ratio = nested.as_secs_f64() / flat.as_secs_f64().max(1e-6);
            println!("nested {open} in {place}: {flat:?} -> {nested:?} (x{ratio:.1})");
            assert!(ratio < 3.0, "nested {open} in {place} cost x{ratio:.1}");
        }
    }
}

#[test]
#[ignore = "measures wall-clock time; run with --ignored"]
fn hidden_parts_beside_their_controls_grow_linearly() {
    let text = "<p>A text longer than what is hidden on the page.</p>".repeat(100);
    let shapes: [Input; 4] = [
        (
            "hidden style sheets in a row",
            |n| "<style hidden></style>".repeat(n),
            10_000,
        ),
        (
            "style sheets between each control and its panel",
            |n| {
                format!(
                    "<button aria-expanded=\"false\">b</button>{}<div hidden>an answer</div>",
                    "<style></style>".repeat(20)
                )
                .repeat(n)
            },
            500,
        ),
        (
            "controls that name no panel of the page",
            |n| {
                (0..n)
                    .map(|i| {
                        format!(
                            "<button aria-expanded=\"false\" aria-controls=\"x{i}\">b{i}</button>\
                             <div id=\"p{i}\" aria-hidden=\"true\"><p>answer {i}</p></div>"
                        )
                    })
                    .collect()
            },
            5_000,
        ),
        (
            "tab panels with an open one between",
            |n| {
                "<div role=\"tabpanel\" hidden>a tab</div><div role=\"tabpanel\">open</div>"
                    .repeat(n)
            },
            10_000,
        ),
    ];
    for (name, make, small) in shapes {
        assert_linear(name, |n| format!("<main>{text}{}</main>", make(n)), small);
        // Alone, the closed texts join a page that is all content.
        assert_linear(&format!("{name}, alone"), make, small);
    }
    // Each hidden element is read to tell a text from a menu: not again and again when they are
    // nested around one long text.
    let page = |depth: usize| {
        format!(
            "<main>{text}{}{}</main>",
            "<button aria-expanded=\"false\">b</button><div hidden>".repeat(depth),
            "<b>x</b> ".repeat(100_000)
        )
    };
    let (flat, nested) = (best_time(&page(1)), best_time(&page(200)));
    let ratio = nested.as_secs_f64() / flat.as_secs_f64().max(1e-6);
    println!("nested hidden texts: {flat:?} -> {nested:?} (x{ratio:.1})");
    assert!(ratio < 3.0, "nested hidden texts cost x{ratio:.1}");
}
