//! The metadata header of `llm` output: YAML front matter with the page's title, description
//! and URL, the values double-quoted so that any text is valid YAML.

use std::fmt::Write as _;

/// The front matter for the given values, with a blank line after it; empty when every value
/// is missing or empty.
pub(crate) fn front_matter(
    title: Option<&str>,
    description: Option<&str>,
    source: Option<&str>,
) -> String {
    let mut out = String::new();
    for (key, value) in [
        ("title", title),
        ("description", description),
        ("source", source),
    ] {
        let Some(value) = value.filter(|value| !value.is_empty()) else {
            continue;
        };
        out.push_str(key);
        out.push_str(": \"");
        quote(&mut out, value);
        out.push_str("\"\n");
    }
    if out.is_empty() {
        return out;
    }
    format!("---\n{out}---\n\n")
}

/// Writes `value` as the inside of a YAML double-quoted scalar: `\` and `"` escaped, tabs as
/// `\t`, and other control characters, U+2028, U+2029 and U+FEFF as `\uXXXX` (YAML 1.1
/// parsers treat U+2028 and U+2029 as line breaks).
fn quote(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\t' => out.push_str("\\t"),
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{feff}' => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            _ => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_quoted_and_escaped() {
        assert_eq!(
            front_matter(Some("A \"b\" \\ c"), None, Some("https://ex.com/")),
            "---\ntitle: \"A \\\"b\\\" \\\\ c\"\nsource: \"https://ex.com/\"\n---\n\n"
        );
        assert_eq!(
            front_matter(Some("a\tb\u{2028}c\u{7}"), None, None),
            "---\ntitle: \"a\\tb\\u2028c\\u0007\"\n---\n\n"
        );
    }

    #[test]
    fn empty_values_are_left_out() {
        assert_eq!(front_matter(Some(""), None, None), "");
    }
}
