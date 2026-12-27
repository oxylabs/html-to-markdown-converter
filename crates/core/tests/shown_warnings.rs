//! Which warnings a surface shows: those the user can act on, or that explain missing output.

use html_to_markdown_converter::{Mode, Options, WarningCode, convert};

fn codes(html: &str, options: &Options) -> Vec<(WarningCode, bool)> {
    convert(html, options)
        .map(|conversion| {
            conversion
                .warnings()
                .iter()
                .map(|warning| (warning.code(), warning.code().is_shown()))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn actionable_warnings_are_shown() {
    let shown = codes(
        "<p><a href=\"/a\">a</a></p>",
        &Options::new().with_mode(Mode::Full),
    );
    assert!(
        shown.contains(&(WarningCode::RelativeUrlsUnresolved, true)),
        "{shown:?}"
    );
    let shown = codes("", &Options::new());
    assert_eq!(shown, [(WarningCode::ContentUnusable, true)]);
}

#[test]
fn notes_about_details_are_not_shown() {
    let shown = codes(
        "<p><a href=\"javascript:go()\">go</a> and some text</p>",
        &Options::new().with_mode(Mode::Full),
    );
    assert!(
        shown.contains(&(WarningCode::UnsafeUrlRemoved, false)),
        "{shown:?}"
    );
}

#[test]
fn a_warning_counts_each_time_it_happened() {
    let html = r#"<p><a href="/a">a</a> <a href="/b">b</a> <img src="/c.png" alt="c"></p>"#;
    let conversion = convert(html, &Options::new().with_mode(Mode::Full)).expect("converts");
    let warning = conversion
        .warnings()
        .iter()
        .find(|warning| warning.code() == WarningCode::RelativeUrlsUnresolved)
        .expect("warned");
    assert_eq!(warning.count(), 3);
}
