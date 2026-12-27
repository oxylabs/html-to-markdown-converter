//! Code blocks where a line is being written: in a data table's cell, and in a code span.

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::dom::{self, NodeKind};
use crate::{Mode, Options, WarningCode, convert};

fn markdown(html: &str, mode: Mode) -> String {
    convert(html, &Options::new().with_mode(mode))
        .unwrap()
        .into_markdown()
}

/// The Markdown in both modes, which must be the same.
fn both(html: &str) -> String {
    let full = markdown(html, Mode::Full);
    assert_eq!(markdown(html, Mode::Llm), full, "{html}");
    full
}

/// A table of a header row and one row: `1` and the cell.
fn table(cell: &str) -> String {
    format!("<table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>{cell}</td></tr></table>")
}

/// The HTML table [`table`] gives when its cell holds `cell`.
fn html_table(cell: &str) -> String {
    format!(
        "<table>\n<tbody>\n<tr><th>A</th><th>B</th></tr>\n<tr><td>1</td><td>{cell}</td></tr>\n</tbody>\n</table>\n"
    )
}

#[test]
fn code_of_several_lines_in_a_cell_keeps_them_and_makes_the_table_html() {
    // Exactly as reported: a Python function in a cell.
    let html = "<table><tr><th>Lang</th><th>Code</th></tr><tr><td>Python</td><td><pre>def hello():\n    print(\"hi\")\n    return True</pre></td></tr></table>";
    let expected = concat!(
        "<table>\n<tbody>\n<tr><th>Lang</th><th>Code</th></tr>\n",
        "<tr><td>Python</td><td><pre><code>def hello():\n    print(\"hi\")\n    return True</code></pre></td></tr>\n",
        "</tbody>\n</table>\n",
    );
    for mode in [Mode::Llm, Mode::Full] {
        let conversion = convert(html, &Options::new().with_mode(mode)).unwrap();
        assert_eq!(conversion.markdown(), expected, "{mode:?}");
        let codes: Vec<WarningCode> = conversion.warnings().iter().map(|w| w.code()).collect();
        assert_eq!(codes, [WarningCode::TableSimplified], "{mode:?}");
    }
}

#[test]
fn code_of_one_line_in_a_cell_stays_a_code_span() {
    let pipe = |code: &str| format!("| A | B |\n| --- | --- |\n| 1 | {code} |\n");
    // It keeps its spaces and tabs, but for those at its ends.
    for cell in [
        "<pre>x  y</pre>",
        "<pre>x  y\n</pre>",
        "<pre>\n\nx  y\n\n</pre>",
        "<pre>  x  y\t</pre>",
        "<pre><span>x</span>  <b>y</b></pre>",
        "<pre><pre>x  y</pre></pre>",
        "<code><pre>x  y</pre></code>",
    ] {
        assert_eq!(both(&table(cell)), pipe("`x  y`"), "{cell}");
    }
    assert_eq!(
        both(&table("<pre>s = \"a    b\"\tc</pre>")),
        pipe("`s = \"a    b\"\tc`")
    );
    // Text before and after it stays apart from it.
    assert_eq!(both(&table("a <pre>x  y</pre> b")), pipe("a `x  y` b"));
    assert_eq!(
        both(&table("<code>a<pre>x  y</pre>b</code>")),
        pipe("`a x  y b`")
    );
    // Nothing but whitespace is nothing.
    assert_eq!(both(&table("a<pre>   </pre>b")), pipe("a b"));
    // A text area is code in `full` mode and nothing in `llm` mode.
    let html = table("<textarea>typed  here</textarea>");
    assert_eq!(markdown(&html, Mode::Full), pipe("`typed  here`"));
    assert_eq!(markdown(&html, Mode::Llm), pipe(""));
}

#[test]
fn lines_come_from_newlines_line_breaks_and_blocks_but_not_line_numbers() {
    let expected = html_table("<pre><code>a\nb</code></pre>");
    for cell in [
        "<pre>a\nb</pre>",
        "<pre>a<br>b</pre>",
        "<pre><div>a</div><div>b</div></pre>",
        "<pre>a<p>b</p></pre>",
        "<pre>a\n<img src=\"x.png\" alt=\"pic\">b</pre>",
        "<pre><span class=\"lineno\">1 </span>a\n<span class=\"lineno\">2 </span>b</pre>",
        "<pre>a\nb\n\n\n</pre>",
        "<listing>a\nb</listing>",
        "<xmp>a\nb</xmp>",
    ] {
        assert_eq!(both(&table(cell)), expected, "{cell}");
    }
}

#[test]
fn blank_lines_in_cell_code_do_not_end_the_html_block() {
    // The parser drops the newline right after `<pre>`; the second one is the code's.
    let cell = "<pre>\n\nfirst\n\n  \n\tx\n</pre>";
    assert_eq!(
        both(&table(cell)),
        html_table("<pre><code>\nfirst&#10;&#10;  \n\tx</code></pre>")
    );
}

#[test]
fn cell_code_is_escaped_and_keeps_its_language() {
    let cell = "<pre class=\"language-rust\">a | b &amp; c\n&lt;/code&gt; `t` &lt;/table&gt;</pre>";
    assert_eq!(
        both(&table(cell)),
        html_table(
            "<pre><code class=\"language-rust\">a | b &amp; c\n&lt;/code&gt; `t` &lt;/table&gt;</code></pre>"
        )
    );
}

#[test]
fn a_text_area_of_several_lines_in_a_cell_is_code_in_full_mode_only() {
    let html = table("<textarea class=\"language-rust\">line 1\nline 2</textarea>");
    assert_eq!(
        markdown(&html, Mode::Full),
        html_table("<pre><code>line 1\nline 2</code></pre>")
    );
    assert_eq!(
        markdown(&html, Mode::Llm),
        "| A | B |\n| --- | --- |\n| 1 |  |\n"
    );
}

#[test]
fn llm_mode_drops_text_areas_in_headings_and_code_too() {
    let html =
        "<h2>Title <textarea>typed</textarea></h2><p><code>a<textarea>typed</textarea>b</code></p>";
    assert_eq!(markdown(html, Mode::Llm), "## Title\n\n`ab`\n");
    assert_eq!(
        markdown(html, Mode::Full),
        "## Title typed\n\n`a typed b`\n"
    );
}

#[test]
fn cell_code_stands_on_lines_of_its_own_among_the_cell_s_content() {
    let cell = "<code>foo <pre>a\nb</pre> bar</code>";
    assert_eq!(
        both(&table(cell)),
        html_table("<code>foo</code><br><pre><code>a\nb</code></pre><br><code>bar</code>")
    );
    let cell = "x<pre>a\nb</pre>y";
    assert_eq!(
        both(&table(cell)),
        html_table("x<br><pre><code>a\nb</code></pre><br>y")
    );
}

#[test]
fn a_code_block_in_a_code_element_keeps_its_lines() {
    // As one site builds code examples: the language on a `<code>` around the code block.
    let html = concat!(
        "<p>x</p><code class=\"language-cpp\"><div class=\"highlight\"><pre><span></span>",
        "int a;\nint b;</pre></div></code><p>y</p>",
    );
    assert_eq!(both(html), "x\n\n```cpp\nint a;\nint b;\n```\n\ny\n");
    let html = "<div><code>foo <pre>a\nb</pre> bar</code></div>";
    assert_eq!(both(html), "`foo`\n\n```\na\nb\n```\n\n`bar`\n");
    // One line stays part of the code span, its spaces kept.
    let html = "<div><code>foo <pre>a  b</pre> bar</code></div>";
    assert_eq!(both(html), "`foo a  b bar`\n");
    // A heading is one line.
    let html = "<h2><code><pre>a\nb</pre></code></h2>";
    assert_eq!(both(html), "## `a b`\n");
    // In a cell, the code element's language names the code.
    let cell = "<code class=\"language-cpp\"><div class=\"highlight\"><pre>int a;\nint b;</pre></div></code>";
    assert_eq!(
        both(&table(cell)),
        html_table("<pre><code class=\"language-cpp\">int a;\nint b;</code></pre>")
    );
}

#[test]
fn nested_code_blocks_of_one_line_stay_one_code_span() {
    let depth = 400;
    let cell = format!("{}x{}", "<pre>".repeat(depth), "</pre>".repeat(depth));
    assert_eq!(
        both(&table(&cell)),
        "| A | B |\n| --- | --- |\n| 1 | `x` |\n"
    );
}

/// The text of the first `<pre>` in a document.
fn pre_text(html: &str) -> Option<String> {
    let dom = dom::parse(html, 512).dom;
    let pre = dom.ids().find(|&id| {
        dom.element(id)
            .and_then(|element| element.html_name())
            .is_some_and(|name| &**name == "pre")
    })?;
    let mut text = String::new();
    let mut next = dom.next_in(pre, pre, true);
    while let Some(id) = next {
        if let NodeKind::Text(t) = &dom.node(id).kind {
            text.push_str(t);
        }
        next = dom.next_in(pre, id, true);
    }
    Some(text)
}

#[test]
fn a_renderer_reads_the_table_as_one_html_block_and_shows_the_code_exactly() {
    let codes = [
        "def hello():\n    print(\"hi\")\n    return True",
        "a\n\nb",
        "a\n \t \nb\n\n\n\nc",
        "\n\ntwo blank lines first\nthen this",
        "x\n  \ny\n  \n",
        "<b>not bold</b>\n&amp; </code></pre></td></tr></table>\n| a | b |\n---",
        "    indented four\n\tand a tab\n```\nfence",
        "- not a list\n> not a quote\n# not a heading",
    ];
    let escape = |code: &str| {
        code.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    for code in codes {
        // The parser drops one newline right after `<pre>`: one more keeps the code's own.
        let cell = format!("<pre>\n{}</pre>", escape(code));
        let table = table(&cell);
        let places = [
            table.clone(),
            format!("<ul><li>{table}</li></ul>"),
            format!("<ol><li><p>item</p><blockquote>{table}</blockquote></li></ol>"),
            format!("<blockquote><blockquote>{table}</blockquote></blockquote>"),
        ];
        for place in places {
            for mode in [Mode::Llm, Mode::Full] {
                let markdown = markdown(&place, mode);
                let arena = Arena::new();
                let options = comrak::Options::default();
                let root = parse_document(&arena, &markdown, &options);
                let mut html_blocks = 0;
                for node in root.descendants() {
                    match &node.data.borrow().value {
                        NodeValue::HtmlBlock(_) => html_blocks += 1,
                        NodeValue::CodeBlock(_) | NodeValue::Table(_) => {
                            panic!("{markdown:?} is read with a code block or a pipe table");
                        }
                        NodeValue::Paragraph => {
                            let text: String = node
                                .descendants()
                                .filter_map(|n| match &n.data.borrow().value {
                                    NodeValue::Text(t) => Some(t.to_string()),
                                    _ => None,
                                })
                                .collect();
                            assert_eq!(text, "item", "{markdown:?}");
                        }
                        _ => {}
                    }
                }
                assert_eq!(html_blocks, 1, "{markdown:?}");
                let mut render = comrak::Options::default();
                render.render.r#unsafe = true;
                let rendered = comrak::markdown_to_html(&markdown, &render);
                let shown = pre_text(&rendered).expect("a <pre>");
                assert_eq!(shown, code.trim_end_matches('\n'), "{markdown:?}");
            }
        }
    }
}

#[test]
fn links_in_and_around_cell_code_are_kept() {
    let options = |mode| {
        Options::new()
            .with_mode(mode)
            .with_url("https://ex.com/a/page")
            .with_metadata_header(false)
    };
    let convert = |html: &str, mode| convert(html, &options(mode)).unwrap();
    // A commit message, its pull request linked.
    let cell =
        "<pre>Reviewed-on: <a href=\"/pulls/1\">#1</a>\nReviewed-by: A &lt;a@ex.com&gt;</pre>";
    let expected = html_table(
        "<pre><code>Reviewed-on: <a href=\"https://ex.com/pulls/1\">#1</a>\nReviewed-by: A &lt;a@ex.com&gt;</code></pre>",
    );
    for mode in [Mode::Llm, Mode::Full] {
        assert_eq!(convert(&table(cell), mode).markdown(), expected, "{mode:?}");
    }
    // Across a blank line, and cut where the code's last newlines are.
    let cell = concat!(
        "<pre>a <a href=\"https://ex.com/x\">b\n\nc</a> d\ne\n",
        "<a href=\"https://ex.com/y\">f\n\n</a></pre>",
    );
    assert_eq!(
        convert(&table(cell), Mode::Full).markdown(),
        html_table(concat!(
            "<pre><code>a <a href=\"https://ex.com/x\">b&#10;\nc</a> d\ne\n",
            "<a href=\"https://ex.com/y\">f</a></code></pre>",
        ))
    );
    // A link around the code.
    let cell = "<a href=\"https://ex.com/u\"><pre>a\nb</pre></a>";
    assert_eq!(
        both(&table(cell)),
        html_table("<a href=\"https://ex.com/u\"><pre><code>a\nb</code></pre></a>")
    );
    // Unsafe links are text, and `llm` mode leaves out tracking parameters, as anywhere.
    let cell = concat!(
        "<pre><a href=\"javascript:run()\">run</a>\n",
        "<a href=\"https://ex.com/p?utm_source=x&amp;id=2\">p</a></pre>",
    );
    let full = convert(&table(cell), Mode::Full);
    assert_eq!(
        full.markdown(),
        html_table(
            "<pre><code>run\n<a href=\"https://ex.com/p?utm_source=x&amp;id=2\">p</a></code></pre>"
        )
    );
    let codes: Vec<WarningCode> = full.warnings().iter().map(|w| w.code()).collect();
    assert!(codes.contains(&WarningCode::UnsafeUrlRemoved), "{codes:?}");
    assert_eq!(
        convert(&table(cell), Mode::Llm).markdown(),
        html_table("<pre><code>run\n<a href=\"https://ex.com/p?id=2\">p</a></code></pre>")
    );
    // A renderer shows the code's text exactly, the links in it.
    let markdown = convert(
        &table("<pre>x <a href=\"https://ex.com/x\">y\n\nz</a></pre>"),
        Mode::Full,
    )
    .into_markdown();
    let mut render = comrak::Options::default();
    render.render.r#unsafe = true;
    let rendered = comrak::markdown_to_html(&markdown, &render);
    assert_eq!(
        pre_text(&rendered).as_deref(),
        Some("x y\n\nz"),
        "{markdown:?}"
    );
    assert!(
        rendered.contains("<a href=\"https://ex.com/x\">y"),
        "{rendered:?}"
    );
}

#[test]
fn code_of_several_lines_in_a_caption_in_a_cell_keeps_them() {
    let inner = |caption: &str| {
        table(&format!(
            "<table><caption>{caption}</caption><tr><th>X</th></tr><tr><td>Y</td></tr></table>"
        ))
    };
    let written = |caption: &str| {
        html_table(&format!(
            "<table>\n<caption>{caption}</caption>\n<tbody>\n<tr><th>X</th></tr>\n<tr><td>Y</td></tr>\n</tbody>\n</table>"
        ))
    };
    // A blank line would end the HTML block the table is in.
    assert_eq!(
        both(&inner(
            "<pre class=\"language-py\">def a():\n    return 1\n\ndef b():</pre>"
        )),
        written(
            "<pre><code class=\"language-py\">def a():\n    return 1&#10;\ndef b():</code></pre>"
        )
    );
    // One line stays code in the line.
    assert_eq!(
        both(&inner("Cap<pre>x  y</pre>")),
        written("Cap<br><code>x  y</code>")
    );
}

#[test]
fn a_carriage_return_in_code_is_a_space() {
    // As CSS Text 3 renders one: the HTML parser turns those written as such into newlines, but
    // not `&#13;`.
    assert_eq!(both("<pre>a&#13;b\nc</pre>"), "```\na b\nc\n```\n");
    assert_eq!(
        both(&table("<pre>s =&#13;\"a  b\"</pre>")),
        "| A | B |\n| --- | --- |\n| 1 | `s = \"a  b\"` |\n"
    );
}

#[test]
fn a_code_element_whose_style_keeps_line_breaks_keeps_its_lines() {
    // As a real page writes a program: no `<pre>`, the lines kept by the code's own style.
    let html = "<p>Before</p><code style=\"display:block; white-space:pre; padding:1em;\"># FizzBuzz\nvar n = 1;\n\nwhile (n &lt;= 100) {\n    n += 1;\n}</code><p>After</p>";
    assert_eq!(
        both(html),
        "Before\n\n```\n# FizzBuzz\nvar n = 1;\n\nwhile (n <= 100) {\n    n += 1;\n}\n```\n\nAfter\n"
    );
    for style in [
        "white-space: pre-wrap",
        "WHITE-SPACE:PRE-LINE",
        "white-space:break-spaces",
    ] {
        let html = format!(
            "<div><code class=\"language-sh\" style=\"{style}\">curl \\\n  -H x</code></div>"
        );
        assert_eq!(both(&html), "```sh\ncurl \\\n  -H x\n```\n", "{style}");
    }
    // In a cell, as a `<pre>` there.
    assert_eq!(
        both(&table("<code style=\"white-space:pre\">a\n  b</code>")),
        html_table("<pre><code>a\n  b</code></pre>")
    );
    // One line, or a style that joins lines, stays a code span.
    assert_eq!(
        both("<p>Run <code style=\"white-space:pre\">ls</code> now.</p>"),
        "Run `ls` now.\n"
    );
    assert_eq!(
        both("<p>Run <code style=\"white-space:nowrap\">ls\n-la</code> now.</p>"),
        "Run `ls -la` now.\n"
    );
}
