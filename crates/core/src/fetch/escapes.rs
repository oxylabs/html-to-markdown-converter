//! The Web API's HTML of a page that is not in UTF-8.
//!
//! The Web API reads every page as UTF-8 and writes each byte that is not part of valid UTF-8
//! as the four characters `\xNN` (lower-case hexadecimal, `\x80` to `\xff`), as Python's
//! `backslashreplace` does. Undoing that gives back the page's own bytes, which the converter
//! then reads in their encoding.
//!
//! A backslash on the page is not escaped, and scripts often write letters as `\xNN` (as in
//! `"Espa\xf1ol"`), so escapes alone prove nothing: they are undone only for a page that
//! declares another encoding than UTF-8, or when the caller names one.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

/// How many bytes are searched for an encoding declaration, as the HTML prescan does.
const PRESCAN_BYTES: usize = 1024;

/// The page's bytes when `html` has the Web API's escapes of a page in another encoding than
/// UTF-8: by `charset` (the caller's WHATWG label, which wins) or else by the page's first
/// declaration in a `<meta>` or an XML declaration. `None` when `html` is read as it is.
pub(crate) fn page_bytes(html: &str, charset: Option<&str>) -> Option<Vec<u8>> {
    if !html.contains("\\x") {
        return None;
    }
    let encoding = match charset {
        Some(label) => Encoding::for_label(label.as_bytes()),
        None => declared(html.as_bytes()),
    };
    if encoding.is_none_or(|encoding| [UTF_8, UTF_16BE, UTF_16LE].contains(&encoding)) {
        return None;
    }
    let bytes = unescape(html.as_bytes());
    // Escapes that undo into UTF-8 were written on the page.
    std::str::from_utf8(&bytes).is_err().then_some(bytes)
}

/// `text` with each `\x80` to `\xff` replaced by that byte.
fn unescape(text: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&first, after)) = rest.split_first() {
        if let [b'\\', b'x', high, low, tail @ ..] = rest
            && let (Some(high @ 8..), Some(low)) = (hex(*high), hex(*low))
        {
            bytes.push(high << 4 | low);
            rest = tail;
            continue;
        }
        bytes.push(first);
        rest = after;
    }
    bytes
}

/// The value of a lower-case hexadecimal digit.
fn hex(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

/// The page's first declaration of an encoding in a `<meta>` or an XML declaration, among its
/// first bytes.
fn declared(bytes: &[u8]) -> Option<&'static Encoding> {
    declarations(bytes).next().flatten()
}

/// Each `charset=` or `encoding=` among the page's first bytes, in order: the encoding it
/// names, or `None` for a name that is no encoding.
fn declarations(bytes: &[u8]) -> impl Iterator<Item = Option<&'static Encoding>> {
    let start = bytes
        .get(..PRESCAN_BYTES)
        .unwrap_or(bytes)
        .to_ascii_lowercase();
    let labels: Vec<Vec<u8>> = (0..start.len())
        .filter_map(|at| {
            let rest = start.get(at..).unwrap_or_default();
            let after_name = rest
                .strip_prefix(b"charset")
                .or_else(|| rest.strip_prefix(b"encoding"))?;
            let value = after_name.trim_ascii_start().strip_prefix(b"=")?;
            let value = value.trim_ascii_start();
            let value = value
                .strip_prefix(b"\"")
                .or_else(|| value.strip_prefix(b"'"))
                .unwrap_or(value);
            let end = value
                .iter()
                .position(|&byte| {
                    matches!(byte, b'"' | b'\'' | b';' | b'>' | b'/' | b'?')
                        || byte.is_ascii_whitespace()
                })
                .unwrap_or(value.len());
            value.get(..end).map(<[u8]>::to_vec)
        })
        .collect();
    labels.into_iter().map(|label| Encoding::for_label(&label))
}

/// The bytes of a page the Web API gave as text, to read it the same way again: UTF-8, behind a
/// byte-order mark when the caller's `charset` or a declaration among the page's first bytes
/// names another encoding, since a byte-order mark wins over both.
pub(crate) fn text_bytes(html: String, charset: Option<&str>) -> Vec<u8> {
    let other = |encoding: Option<&'static Encoding>| encoding.is_some_and(|e| e != UTF_8);
    let named = match charset {
        Some(label) => other(Encoding::for_label(label.as_bytes())),
        None => declarations(html.as_bytes()).any(other),
    };
    if !named || html.starts_with('\u{feff}') {
        return html.into_bytes();
    }
    let mut bytes = Vec::with_capacity(html.len().saturating_add(3));
    bytes.extend_from_slice(b"\xEF\xBB\xBF");
    bytes.extend_from_slice(html.as_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use proptest::strategy::Strategy as _;

    use super::*;

    /// Python's `bytes.decode("utf-8", "backslashreplace")`, as the Web API writes pages.
    fn escaped(bytes: &[u8]) -> String {
        let mut text = String::new();
        for chunk in bytes.utf8_chunks() {
            text.push_str(chunk.valid());
            for byte in chunk.invalid() {
                let _ = write!(text, "\\x{byte:02x}");
            }
        }
        text
    }

    #[test]
    fn undoing_the_escapes_gives_the_page_s_bytes() {
        for page in [
            // こころ and 夏目漱石 in Shift_JIS, and ソ, whose second byte is a backslash.
            &b"<?xml version=\"1.0\" encoding=\"Shift_JIS\"?><p>\x82\xb1\x82\xb1\x82\xeb \x89\xc4\x96\xda\x9f\xf9\x90\xce \x83\x5c\x83\x5c</p>"[..],
            b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=iso-8859-1\"><p>f\xfcr</p>",
            b"<META CHARSET=windows-1251><p>\xcf\xf0\xe8\xe2\xe5\xf2</p>",
        ] {
            let html = escaped(page);
            assert!(html.contains("\\x"), "{html}");
            assert_eq!(page_bytes(&html, None).as_deref(), Some(page), "{html}");
        }
        // C4 96 and DA 9F happen to be UTF-8, so the Web API keeps them as characters.
        assert!(escaped(b"\x89\xc4\x96\xda\x9f\xf9").contains("\\x89\u{116}\u{69f}\\xf9"));
    }

    #[test]
    fn escapes_on_a_page_not_declared_as_another_encoding_stay_as_written() {
        for html in [
            "<p>No escapes.</p>",
            // A script on a UTF-8 page that declares its encoding late or not at all.
            r#"<script>var name = "Espa\xf1ol", c = /[\x81\x8d]/;</script><p>Text</p>"#,
            r#"<meta charset="utf-8"><pre>b"\xff"</pre>"#,
            r#"<?xml version="1.0" encoding='UTF8'?><p>\xe9</p>"#,
            r#"<meta charset="utf-16"><p>\xe9</p>"#,
            r#"<meta charset="no-such-encoding"><p>\xe9</p>"#,
            // Lower bytes and upper-case digits are never the Web API's escapes.
            r#"<meta charset="windows-1252"><p>\x41\x7f \xE9</p>"#,
            // Undone, they are UTF-8: written on the page.
            r#"<meta charset="windows-1252"><p>The euro sign is \xe2\x82\xac in UTF-8.</p>"#,
        ] {
            assert_eq!(page_bytes(html, None), None, "{html}");
        }
    }

    #[test]
    fn the_charset_option_wins_over_the_declaration() {
        let html = r#"<meta charset="utf-8"><p>Caf\xe9</p>"#;
        assert_eq!(
            page_bytes(html, Some("windows-1252")).as_deref(),
            Some(&b"<meta charset=\"utf-8\"><p>Caf\xe9</p>"[..])
        );
        let html = r#"<meta charset="windows-1252"><p>Caf\xe9</p>"#;
        assert_eq!(page_bytes(html, Some(" UTF-8 ")), None);
    }

    proptest::proptest! {
        #[test]
        fn any_page_without_backslashes_comes_back_byte_for_byte(
            body in proptest::collection::vec(proptest::num::u8::ANY.prop_filter("no backslash", |b| *b != b'\\'), 0..400),
        ) {
            let mut page = b"<meta charset=windows-1252>".to_vec();
            page.extend(body);
            let html = escaped(&page);
            let expected = std::str::from_utf8(&page).is_err().then(|| page.clone());
            proptest::prop_assert_eq!(page_bytes(&html, None), expected);
        }

        #[test]
        fn no_text_panics(html in ".{0,1200}", charset in proptest::option::of("[a-z0-9-]{0,12}")) {
            let _ = page_bytes(&html, charset.as_deref());
            let _ = page_bytes(&format!("<meta charset=shift_jis>{html}"), None);
        }
    }

    #[test]
    fn the_first_declaration_in_the_first_bytes_counts() {
        assert_eq!(
            declared(b"<meta charset=shift_jis>"),
            Some(encoding_rs::SHIFT_JIS)
        );
        assert_eq!(
            declared(b"<meta charset='EUC-JP'/>"),
            Some(encoding_rs::EUC_JP)
        );
        assert_eq!(
            declared(b"<meta charset=utf-8><meta charset=windows-1252>"),
            Some(UTF_8)
        );
        assert_eq!(declared(b"<p>charset utf-8</p>"), None);
        let late = format!("{}<meta charset=shift_jis>", " ".repeat(PRESCAN_BYTES));
        assert_eq!(declared(late.as_bytes()), None);
    }
}
