//! `llm` mode keeps the main content of pages whose markup looks like boilerplate: the cases
//! where leaving out consent panels, elements the stylesheet hides or widening the content to
//! a thread must not drop it, read from their fixtures.

use html_to_markdown_converter::{Mode, Options, convert};

/// A fixture of `fixtures/cases/llm-extraction`, text its `llm` Markdown must hold, and text
/// it must not.
type Case = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

const CASES: &[Case] = &[
    (
        "cookie-notice-beside-compare-checkboxes-kept",
        &[
            "A light shoe with a grippy sole",
            "An insulated boot with a deep tread",
        ],
        &["This site uses cookies to keep your basket"],
    ),
    (
        "cookie-recipe-with-checklist-kept",
        &[
            "These soft oatmeal cookies keep for a week",
            "200 g rolled oats",
            "1 egg",
            "Beat the butter and sugar until pale",
        ],
        &[],
    ),
    (
        "story-beside-consent-panel-in-one-wrapper-kept",
        &[
            "Library opens on Sundays",
            "The city library will open on Sundays",
        ],
        &["These remember choices you make"],
    ),
    (
        "thread-with-alternating-post-classes-kept-whole",
        &[
            "Thanks for writing this down so clearly",
            "We have updated the rules of the boards after the discussion last month, and this post sets out the full list",
            "Only new posts, as far as I know",
            "One thing I would add is a short guide to the spoiler tag itself, because many newer members do not know it exists",
            "Good idea",
            "Late to this, but I agree with all of it",
        ],
        &[],
    ),
    (
        "layout-rows-not-a-thread",
        &[
            "The council voted on Tuesday to extend the tram line",
            "The cost is estimated at three hundred million",
        ],
        &[
            "Get the stories that matter in your city",
            "New cycle lanes on the river road",
        ],
    ),
    (
        "thread-intro-beside-posts-kept",
        &[
            "This thread collects questions about the new rules",
            "We have updated the rules of the boards after the discussion last month, and this post sets out the full list",
            "Thanks for writing this down so clearly",
            "Only new posts, as far as I know",
            "One thing I would add is a short guide to the spoiler tag itself, because many newer members do not know it exists",
        ],
        &[],
    ),
    (
        "thread-with-short-longest-post-kept-whole",
        &[
            "We have updated the rules of the boards after the discussion last month, and this post sets out the full list",
            "Thanks for writing this down so clearly",
            "Only new posts, as far as I know",
            "One thing I would add is a short guide to the spoiler tag itself, because many newer members do not know it exists",
            "Good idea",
            "Late to this, but I agree with all of it",
            "I have read the new rules twice now and I think they cover everything that came up in the discussion",
            "Agreed with all of the above",
        ],
        &[
            "News and current affairs",
            "About this site and its editors",
        ],
    ),
    (
        "panel-hidden-by-stylesheet-removed",
        &[
            "Club agrees terms with new head coach",
            "The team sits fourth in the league",
        ],
        &["Choose below which kinds of storage this site may use"],
    ),
    (
        "element-shown-by-media-query-kept",
        &["The city library will open on Sundays from next month"],
        &[],
    ),
    (
        "element-shown-by-class-rule-kept",
        &["The reading rooms and the children's floor will be open"],
        &[],
    ),
    (
        "page-hidden-until-script-runs-kept",
        &[
            "Library opens on Sundays",
            "The reading rooms and the children's floor will be open",
        ],
        &[],
    ),
    (
        "utility-class-naming-cookie-kept",
        &[
            "Library opens on Sundays",
            "The reading rooms and the children's floor will be open",
        ],
        &[],
    ),
    (
        "cookie-choice-list-with-button-removed",
        &["The reading rooms and the children's floor will be open"],
        &["Counting visits", "Save my choices"],
    ),
    (
        "consent-panel-with-switches-beside-story",
        &[
            "Club agrees terms with new head coach",
            "The club's president said on Sunday",
        ],
        &["These let the website remember choices you make"],
    ),
    (
        "consent-panel-longer-than-main",
        &[
            "Library opens on Sundays",
            "The city library will open on Sundays",
        ],
        &["These remember choices you make"],
    ),
    (
        "cookie-switches-in-a-long-article-kept",
        &[
            "Tram line to reach the new hospital",
            "The council voted on Tuesday to extend the tram line",
            "The opposition voted for the extension",
        ],
        &[],
    ),
    (
        "code-comments-kept",
        &[
            "// milliseconds before the first retry",
            "/* Double the delay after each failure,\n   up to a ceiling of ten seconds. */",
            "`# retries`",
        ],
        &["javascript"],
    ),
];

#[test]
fn llm_mode_keeps_the_content_of_pages_that_look_like_boilerplate() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/cases/llm-extraction/"
    );
    let mut failures = Vec::new();
    for &(id, keep, leave_out) in CASES {
        let html = std::fs::read_to_string(format!("{root}{id}/input.html")).unwrap_or_default();
        let markdown = convert(&html, &Options::new().with_mode(Mode::Llm))
            .map(|conversion| conversion.markdown().to_owned())
            .unwrap_or_default();
        failures.extend(
            keep.iter()
                .filter(|text| !markdown.contains(**text))
                .map(|text| format!("{id}: lost {text:?}")),
        );
        failures.extend(
            leave_out
                .iter()
                .filter(|text| markdown.contains(**text))
                .map(|text| format!("{id}: kept {text:?}")),
        );
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A page whose text is all in parts `llm` mode leaves out: the result is empty, and a shown
/// warning says why and that `full` mode keeps it. Pages without text, or that are not the
/// page's content, have their verdict to say so.
#[test]
fn llm_says_when_it_keeps_nothing_of_a_page_with_text() {
    use html_to_markdown_converter::WarningCode;
    let text = "Opening hours and prices for the new wing of the museum. ".repeat(20);
    for wrapper in ["header", "footer", "nav", "aside"] {
        let html = format!("<title>Museum</title><{wrapper}><p>{text}</p></{wrapper}>");
        let llm = convert(&html, &Options::new()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(llm.markdown(), "", "{wrapper}");
        let warning = llm
            .warnings()
            .iter()
            .find(|warning| warning.code() == WarningCode::NoMainContent);
        assert!(
            warning.is_some_and(
                |warning| warning.code().is_shown() && warning.message().contains("full mode")
            ),
            "{wrapper}: {:?}",
            llm.warnings()
        );
        let full = convert(&html, &Options::new().with_mode(Mode::Full))
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(full.markdown().contains("Opening hours"), "{wrapper}");
        assert!(
            full.warnings()
                .iter()
                .all(|warning| warning.code() != WarningCode::NoMainContent)
        );
    }
    for html in [
        "",
        "<p></p>",
        "<nav><a href=/>Home</a></nav><div id=app></div><script src=app.js></script>",
        &format!("<main><p>{text}</p></main><footer><p>Contact</p></footer>"),
    ] {
        let llm = convert(html, &Options::new()).unwrap_or_else(|error| panic!("{error}"));
        assert!(
            llm.warnings()
                .iter()
                .all(|warning| warning.code() != WarningCode::NoMainContent),
            "{html}: {:?}",
            llm.warnings()
        );
    }
}
