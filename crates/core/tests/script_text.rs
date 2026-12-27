//! Script and style text never reaches the Markdown or the metadata, in HTML, SVG or MathML.

use html_to_markdown_converter::{Mode, Options, convert};

#[test]
fn script_and_style_text_is_left_out_in_every_namespace() {
    let pages = [
        "<p>Before.</p><svg><title>Chart<script>LEAK()</script><style>.LEAK{}</style></title></svg><p>After.</p>",
        "<p><math><semantics><mi>x</mi><annotation encoding=\"application/x-tex\">\\alpha<script>LEAK()</script><style>.LEAK{}</style></annotation></semantics></math></p>",
        "<p>Before.</p><p><math><mi>x</mi><script>LEAK()</script><style>.LEAK{}</style></math></p><p>After.</p>",
        "<p><math><mi>x</mi><mi><mglyph><script>LEAK</script></mglyph></mi><annotation><script>LEAK</script></annotation></math></p>",
        "<table><tr><td><math><script>LEAK</script></math></td><td colspan=2>b</td></tr></table>",
        "<p>Text.</p><svg><script><a>LEAK</a></script></svg>",
    ];
    for html in pages {
        for mode in [Mode::Full, Mode::Llm] {
            let conversion = convert(html, &Options::new().with_mode(mode)).expect("converts");
            assert!(
                !conversion.markdown().contains("LEAK"),
                "{html}: {}",
                conversion.markdown()
            );
        }
    }
}

#[test]
fn tex_annotations_are_kept() {
    let html = "<p><math><semantics><mi>x</mi><annotation encoding=\"application/x-tex\">\\alpha<script>s()</script></annotation></semantics></math></p>";
    let conversion = convert(html, &Options::new()).expect("converts");
    assert_eq!(conversion.markdown(), "`\\alpha`\n");
}

#[test]
fn a_heading_title_leaves_out_script_style_and_raw_text() {
    let pages = [
        "<h1>Head<svg><script>LEAK()</script><style>.LEAK{}</style></svg></h1><p>Body text.</p>",
        "<h1>Head<math><script>LEAK()</script></math></h1><p>Body text.</p>",
        "<h1>Head<iframe src=/f></h1><p>Body text of the page.</p><script>LEAK()</script>",
        "<h1>Head<noembed><script>LEAK()</script></noembed></h1><p>Body text.</p>",
        "<h1>Head<noframes>LEAK</noframes></h1><p>Body text.</p>",
    ];
    for html in pages {
        for mode in [Mode::Full, Mode::Llm] {
            let conversion = convert(html, &Options::new().with_mode(mode)).expect("converts");
            assert_eq!(conversion.metadata().title(), Some("Head"), "{html}");
            assert!(
                !conversion.markdown().contains("LEAK"),
                "{html}: {}",
                conversion.markdown()
            );
        }
    }
}
