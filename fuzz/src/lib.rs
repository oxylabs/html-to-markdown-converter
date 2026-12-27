//! What every fuzz target checks of a conversion's Markdown.

/// Panics unless the Markdown is valid output: no control characters but tab and line feed,
/// no carriage return, and empty or ending in exactly one line feed.
pub fn check(markdown: &str) {
    assert!(
        !markdown
            .chars()
            .any(|ch| ch.is_ascii_control() && ch != '\t' && ch != '\n'),
        "control character in {markdown:?}"
    );
    assert!(
        markdown.is_empty() || (markdown.ends_with('\n') && !markdown.ends_with("\n\n")),
        "bad ending in {markdown:?}"
    );
}
