//! Bytes → text: the HTML encoding-detection order, then decoding with replacement.
//!
//! Order: a byte-order mark; the `charset` option; a prescan of the first 1024 bytes for a
//! `<meta>` declaration (or an XML declaration); and finally UTF-8 if the bytes are valid UTF-8,
//! otherwise the guess of `chardetng` (Mozilla's detector for legacy encodings). The HTML spec
//! leaves the last step to implementations; this is the choice. The encoding is decided once,
//! before parsing.

use encoding_rs::{
    DecoderResult, Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252, X_USER_DEFINED,
};

/// How many bytes the prescan looks at.
const PRESCAN_BYTES: usize = 1024;

/// How the encoding was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EncodingSource {
    ByteOrderMark,
    CharsetOption,
    Prescan,
    Utf8,
    Detected,
}

/// Decoded input.
pub(crate) struct Decoded {
    pub(crate) text: String,
    pub(crate) encoding: &'static Encoding,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "read by the tests that check the detection order")
    )]
    pub(crate) source: EncodingSource,
    /// Byte sequences that were not valid in the encoding, each replaced with U+FFFD.
    pub(crate) replacements: u64,
}

/// The encoding a WHATWG label names, such as `windows-1252` or `latin1`.
pub(crate) fn encoding_for_label(label: &str) -> Option<&'static Encoding> {
    Encoding::for_label(label.as_bytes())
}

/// Chooses the encoding and decodes. `charset` is the caller's (already resolved) label; `tld`,
/// the top-level domain of the page's host in lower-case ASCII without a period, helps the guess.
pub(crate) fn decode(
    bytes: &[u8],
    charset: Option<&'static Encoding>,
    tld: Option<&str>,
) -> Decoded {
    let (encoding, source, bom_length) = choose(bytes, charset, tld);
    let body = bytes.get(bom_length..).unwrap_or_default();
    let (text, replacements) = decode_counting(encoding, body);
    Decoded {
        text,
        encoding,
        source,
        replacements,
    }
}

/// [`decode`], taking the bytes: text that is already what decoding would give (valid UTF-8,
/// or ASCII in an encoding that keeps ASCII as it is) becomes the text without a copy, and
/// otherwise the bytes are freed as soon as they are decoded.
#[cfg(any(feature = "cli", test))]
pub(crate) fn decode_owned(
    mut bytes: Vec<u8>,
    charset: Option<&'static Encoding>,
    tld: Option<&str>,
) -> Decoded {
    let (encoding, source, bom_length) = choose(&bytes, charset, tld);
    let body = bytes.get(bom_length..).unwrap_or_default();
    if encoding == UTF_8 || (encoding.is_ascii_compatible() && body.is_ascii()) {
        bytes.drain(..bom_length.min(bytes.len()));
        match String::from_utf8(bytes) {
            Ok(text) => {
                return Decoded {
                    text,
                    encoding,
                    source,
                    replacements: 0,
                };
            }
            Err(error) => bytes = error.into_bytes(),
        }
        let (text, replacements) = decode_counting(encoding, &bytes);
        return Decoded {
            text,
            encoding,
            source,
            replacements,
        };
    }
    let (text, replacements) = decode_counting(encoding, body);
    Decoded {
        text,
        encoding,
        source,
        replacements,
    }
}

/// The encoding and what decided it, with the length of the byte-order mark to skip: a
/// byte-order mark, the `charset` option, a `<meta>` in the first bytes, UTF-8 when the bytes
/// are valid UTF-8, then a guess.
fn choose(
    bytes: &[u8],
    charset: Option<&'static Encoding>,
    tld: Option<&str>,
) -> (&'static Encoding, EncodingSource, usize) {
    if let Some((encoding, length)) = Encoding::for_bom(bytes) {
        return (encoding, EncodingSource::ByteOrderMark, length);
    }
    if let Some(encoding) = charset {
        return (encoding, EncodingSource::CharsetOption, 0);
    }
    if let Some(encoding) = prescan(bytes.get(..PRESCAN_BYTES).unwrap_or(bytes)) {
        return (encoding, EncodingSource::Prescan, 0);
    }
    if std::str::from_utf8(bytes).is_ok() {
        return (UTF_8, EncodingSource::Utf8, 0);
    }
    // ISO-2022-JP is not guessed (chardetng advises this for pages that can run scripts), and
    // neither is UTF-8 (the bytes are not valid UTF-8). chardetng panics on a top-level domain
    // with non-ASCII, a period or an upper-case letter, so only a domain of lower-case ASCII
    // letters, digits and hyphens is passed on.
    let tld = tld.filter(|tld| {
        tld.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    });
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    (
        detector.guess(tld.map(str::as_bytes), chardetng::Utf8Detection::Deny),
        EncodingSource::Detected,
        0,
    )
}

/// Decodes `bytes`, replacing each malformed sequence with U+FFFD and counting them.
fn decode_counting(encoding: &'static Encoding, bytes: &[u8]) -> (String, u64) {
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut text = String::with_capacity(bytes.len().saturating_add(16));
    let mut replacements = 0u64;
    let mut rest = bytes;
    loop {
        let (result, read) = decoder.decode_to_string_without_replacement(rest, &mut text, true);
        rest = rest.get(read..).unwrap_or_default();
        match result {
            DecoderResult::InputEmpty => return (text, replacements),
            DecoderResult::OutputFull => text.reserve(rest.len().saturating_add(16)),
            DecoderResult::Malformed(_, _) => {
                text.push('\u{fffd}');
                replacements = replacements.saturating_add(1);
            }
        }
    }
}

const HTML_SPACE: [u8; 5] = [0x09, 0x0A, 0x0C, 0x0D, 0x20];

/// The HTML spec's "prescan a byte stream to determine its encoding", over `bytes` (the first
/// 1024 bytes). When it runs out of bytes, the XML declaration decides, if there is one.
fn prescan(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.starts_with(&[0x3C, 0x00, 0x3F, 0x00, 0x78, 0x00]) {
        return Some(UTF_16LE);
    }
    if bytes.starts_with(&[0x00, 0x3C, 0x00, 0x3F, 0x00, 0x78]) {
        return Some(UTF_16BE);
    }
    match (Prescan { bytes, pos: 0 }).run() {
        Ok(encoding) => Some(encoding),
        Err(OutOfBytes) => xml_encoding(bytes),
    }
}

/// The prescan ran past the end of the bytes it may look at.
struct OutOfBytes;

/// What a `<meta>` element's `charset` was set to.
enum Charset {
    Unset,
    Unknown,
    Known(&'static Encoding),
}

/// An attribute as "get an attribute" reads it: name and value with ASCII letters lowercased.
struct Attribute {
    name: Vec<u8>,
    value: Vec<u8>,
}

struct Prescan<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Prescan<'_> {
    fn byte(&self, pos: usize) -> Result<u8, OutOfBytes> {
        self.bytes.get(pos).copied().ok_or(OutOfBytes)
    }

    fn at(&self, pattern: &[u8]) -> bool {
        self.bytes
            .get(self.pos..)
            .is_some_and(|rest| rest.starts_with(pattern))
    }

    fn at_ignore_ascii_case(&self, pattern: &[u8]) -> bool {
        self.bytes
            .get(self.pos..self.pos.saturating_add(pattern.len()))
            .is_some_and(|window| window.eq_ignore_ascii_case(pattern))
    }

    /// Moves to the first `byte` at or after `from`.
    fn find_from(&mut self, from: usize, byte: u8) -> Result<(), OutOfBytes> {
        let offset = self
            .bytes
            .get(from..)
            .and_then(|rest| rest.iter().position(|&b| b == byte))
            .ok_or(OutOfBytes)?;
        self.pos = from + offset;
        Ok(())
    }

    /// Scans for a `<meta>` that declares an encoding, skipping comments and other tags.
    fn run(&mut self) -> Result<&'static Encoding, OutOfBytes> {
        loop {
            if self.at(b"<!--") {
                // To the `>` of the first `-->`; its dashes may be those of `<!--`.
                let start = self.pos + 2;
                let offset = self
                    .bytes
                    .get(start..)
                    .and_then(|rest| rest.windows(3).position(|w| w == b"-->"))
                    .ok_or(OutOfBytes)?;
                self.pos = start + offset + 2;
            } else if self.at_ignore_ascii_case(b"<meta")
                && matches!(
                    self.byte(self.pos + 5)?,
                    0x09 | 0x0A | 0x0C | 0x0D | 0x20 | b'/'
                )
            {
                self.pos += 5;
                if let Some(encoding) = self.meta()? {
                    return Ok(encoding);
                }
            } else if self.at(b"<")
                && (self.byte(self.pos + 1)?.is_ascii_alphabetic()
                    || (self.byte(self.pos + 1)? == b'/'
                        && self.byte(self.pos + 2)?.is_ascii_alphabetic()))
            {
                while !matches!(
                    self.byte(self.pos)?,
                    0x09 | 0x0A | 0x0C | 0x0D | 0x20 | b'>'
                ) {
                    self.pos += 1;
                }
                while self.attribute()?.is_some() {}
            } else if self.at(b"<!") || self.at(b"</") || self.at(b"<?") {
                self.find_from(self.pos + 1, b'>')?;
            }
            self.byte(self.pos)?;
            self.pos += 1;
        }
    }

    /// The attributes of a `<meta>` element; returns its encoding declaration, if it makes one.
    fn meta(&mut self) -> Result<Option<&'static Encoding>, OutOfBytes> {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        let mut got_pragma = false;
        let mut need_pragma = None;
        let mut charset = Charset::Unset;
        while let Some(Attribute { name, value }) = self.attribute()? {
            if seen.contains(&name) {
                continue;
            }
            match name.as_slice() {
                b"http-equiv" => got_pragma |= value == b"content-type",
                b"content" => {
                    if let (Some(encoding), Charset::Unset) =
                        (encoding_from_meta_content(&value), &charset)
                    {
                        charset = Charset::Known(encoding);
                        need_pragma = Some(true);
                    }
                }
                b"charset" => {
                    charset = Encoding::for_label(&value).map_or(Charset::Unknown, Charset::Known);
                    need_pragma = Some(false);
                }
                _ => {}
            }
            seen.push(name);
        }
        // No declaration, or a `content` charset without `http-equiv="content-type"`.
        match need_pragma {
            None => return Ok(None),
            Some(true) if !got_pragma => return Ok(None),
            Some(_) => {}
        }
        let Charset::Known(declared) = charset else {
            return Ok(None);
        };
        Ok(Some(if declared == UTF_16BE || declared == UTF_16LE {
            UTF_8
        } else if declared == X_USER_DEFINED {
            WINDOWS_1252
        } else {
            declared
        }))
    }

    /// The HTML spec's "get an attribute": the next attribute, or `None` at `>`.
    fn attribute(&mut self) -> Result<Option<Attribute>, OutOfBytes> {
        while matches!(
            self.byte(self.pos)?,
            0x09 | 0x0A | 0x0C | 0x0D | 0x20 | b'/'
        ) {
            self.pos += 1;
        }
        if self.byte(self.pos)? == b'>' {
            return Ok(None);
        }
        let mut name = Vec::new();
        loop {
            let b = self.byte(self.pos)?;
            if b == b'=' && !name.is_empty() {
                self.pos += 1;
                break;
            }
            if HTML_SPACE.contains(&b) {
                while HTML_SPACE.contains(&self.byte(self.pos)?) {
                    self.pos += 1;
                }
                if self.byte(self.pos)? != b'=' {
                    return Ok(Some(Attribute {
                        name,
                        value: Vec::new(),
                    }));
                }
                self.pos += 1;
                break;
            }
            if b == b'/' || b == b'>' {
                return Ok(Some(Attribute {
                    name,
                    value: Vec::new(),
                }));
            }
            name.push(b.to_ascii_lowercase());
            self.pos += 1;
        }
        while HTML_SPACE.contains(&self.byte(self.pos)?) {
            self.pos += 1;
        }
        let mut value = Vec::new();
        let first = self.byte(self.pos)?;
        if first == b'"' || first == b'\'' {
            loop {
                self.pos += 1;
                let b = self.byte(self.pos)?;
                if b == first {
                    self.pos += 1;
                    return Ok(Some(Attribute { name, value }));
                }
                value.push(b.to_ascii_lowercase());
            }
        }
        if first == b'>' {
            return Ok(Some(Attribute { name, value }));
        }
        loop {
            let b = self.byte(self.pos)?;
            if HTML_SPACE.contains(&b) || b == b'>' {
                return Ok(Some(Attribute { name, value }));
            }
            value.push(b.to_ascii_lowercase());
            self.pos += 1;
        }
    }
}

/// The HTML spec's "algorithm for extracting a character encoding from a meta element", for the
/// `content` attribute of `<meta http-equiv="Content-Type">`.
fn encoding_from_meta_content(content: &[u8]) -> Option<&'static Encoding> {
    let is_space = |b: &u8| HTML_SPACE.contains(b);
    let mut pos = 0;
    loop {
        let found = content
            .get(pos..)?
            .windows(7)
            .position(|w| w.eq_ignore_ascii_case(b"charset"))?;
        pos += found + 7;
        while content.get(pos).is_some_and(is_space) {
            pos += 1;
        }
        if content.get(pos) != Some(&b'=') {
            continue;
        }
        pos += 1;
        while content.get(pos).is_some_and(is_space) {
            pos += 1;
        }
        let rest = content.get(pos..)?;
        return match rest.first()? {
            quote @ (b'"' | b'\'') => {
                let inner = rest.get(1..)?;
                let end = inner.iter().position(|b| b == quote)?;
                Encoding::for_label(inner.get(..end)?)
            }
            _ => {
                let end = rest
                    .iter()
                    .position(|b| is_space(b) || *b == b';')
                    .unwrap_or(rest.len());
                Encoding::for_label(rest.get(..end)?)
            }
        };
    }
}

/// The HTML spec's "get an XML encoding": the encoding of a leading `<?xml … encoding="…"?>`.
fn xml_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    if !bytes.starts_with(b"<?xml") {
        return None;
    }
    let end = bytes.iter().position(|&b| b == b'>')?;
    let declaration = bytes.get(..end)?;
    let mut pos = declaration.windows(8).position(|w| w == b"encoding")? + 8;
    while declaration.get(pos).is_some_and(|&b| b <= 0x20) {
        pos += 1;
    }
    if declaration.get(pos) != Some(&b'=') {
        return None;
    }
    pos += 1;
    while declaration.get(pos).is_some_and(|&b| b <= 0x20) {
        pos += 1;
    }
    let quote = *declaration.get(pos)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let value_start = pos + 1;
    let value_len = bytes.get(value_start..)?.iter().position(|&b| b == quote)?;
    let value = bytes.get(value_start..value_start + value_len)?;
    if value.iter().any(|&b| b <= 0x20) {
        return None;
    }
    let encoding = Encoding::for_label(value)?;
    Some(if encoding == UTF_16BE || encoding == UTF_16LE {
        UTF_8
    } else {
        encoding
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(bytes: &[u8], charset: Option<&str>) -> (&'static str, EncodingSource) {
        let decoded = decode(bytes, charset.and_then(encoding_for_label), None);
        (decoded.encoding.name(), decoded.source)
    }

    #[test]
    fn taking_the_bytes_decodes_them_the_same() {
        let inputs: [(&[u8], Option<&str>); 12] = [
            (b"<p>plain ASCII</p>", None),
            ("<p>caf\u{e9} \u{1F600}</p>".as_bytes(), None),
            (b"\xef\xbb\xbf<p>after a byte-order mark</p>", None),
            (b"\xef\xbb\xbf", None),
            (b"", None),
            (b"<p>bad \xff\xfe UTF-8 \xc3</p>", Some("utf-8")),
            (b"<meta charset=windows-1252><p>ASCII only</p>", None),
            (b"<meta charset=windows-1252><p>caf\xe9 \x80</p>", None),
            (b"<meta charset=utf-8><p>caf\xe9</p>", None),
            (b"\xff\xfe<\x00p\x00>\x00", None),
            (b"<meta charset=shift_jis><p>\x82\xa0 ASCII \\ ~</p>", None),
            (b"<p>caf\xe9 without a declaration</p>", Some("iso-8859-2")),
        ];
        for (bytes, charset) in inputs {
            let charset = charset.and_then(encoding_for_label);
            let borrowed = decode(bytes, charset, Some("de"));
            let owned = decode_owned(bytes.to_vec(), charset, Some("de"));
            assert_eq!(borrowed.text, owned.text, "{bytes:?}");
            assert_eq!(borrowed.encoding, owned.encoding, "{bytes:?}");
            assert_eq!(borrowed.source, owned.source, "{bytes:?}");
            assert_eq!(borrowed.replacements, owned.replacements, "{bytes:?}");
        }
    }

    #[test]
    fn the_detection_order_is_bom_option_prescan_utf8_detector() {
        assert_eq!(
            chosen(b"\xef\xbb\xbf<meta charset=latin1>x", Some("windows-1251")),
            ("UTF-8", EncodingSource::ByteOrderMark)
        );
        assert_eq!(
            chosen(b"<meta charset=latin1>x", Some("windows-1251")),
            ("windows-1251", EncodingSource::CharsetOption)
        );
        assert_eq!(
            chosen(b"<meta charset=latin1>x", None),
            ("windows-1252", EncodingSource::Prescan)
        );
        assert_eq!(
            chosen("<p>café naïve</p>".as_bytes(), None),
            ("UTF-8", EncodingSource::Utf8)
        );
        assert_eq!(
            chosen(b"<p>caf\xe9 au lait, cr\xe8me br\xfbl\xe9e</p>", None),
            ("windows-1252", EncodingSource::Detected)
        );
    }

    #[test]
    fn prescan_reads_meta_charset_and_http_equiv() {
        assert_eq!(
            prescan(b"<meta charset=\"koi8-r\">").map(Encoding::name),
            Some("KOI8-R")
        );
        assert_eq!(
            prescan(b"<META CHARSET='Shift_JIS'>").map(Encoding::name),
            Some("Shift_JIS")
        );
        assert_eq!(
            prescan(
                b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=ISO-8859-2\">"
            )
            .map(Encoding::name),
            Some("ISO-8859-2")
        );
        // A content charset without http-equiv="content-type" does not count.
        assert_eq!(
            prescan(b"<meta content=\"text/html; charset=iso-8859-2\">x"),
            None
        );
        // UTF-16 in a meta means UTF-8; x-user-defined means windows-1252.
        assert_eq!(
            prescan(b"<meta charset=utf-16le>").map(Encoding::name),
            Some("UTF-8")
        );
        assert_eq!(
            prescan(b"<meta charset=x-user-defined>").map(Encoding::name),
            Some("windows-1252")
        );
    }

    #[test]
    fn prescan_skips_comments_and_other_tags_and_unknown_labels() {
        assert_eq!(
            prescan(b"<!-- <meta charset=koi8-r> --><meta charset=windows-1251>")
                .map(Encoding::name),
            Some("windows-1251")
        );
        assert_eq!(
            prescan(b"<p title=\"<meta charset=koi8-r>\"><meta charset=gbk>").map(Encoding::name),
            Some("GBK")
        );
        assert_eq!(
            prescan(b"<meta charset=no-such-thing><meta charset=big5>").map(Encoding::name),
            Some("Big5")
        );
        assert_eq!(
            prescan(b"<!-->x<meta charset=euc-kr>").map(Encoding::name),
            Some("EUC-KR")
        );
        // Only a `meta` element declares: not another element with a charset attribute, nor
        // one whose name only starts with `meta`.
        for html in [
            &b"<span charset=koi8-r><meta charset=gbk>"[..],
            b"<metal charset=koi8-r><meta charset=gbk>",
        ] {
            assert_eq!(prescan(html).map(Encoding::name), Some("GBK"));
        }
    }

    #[test]
    fn xml_declarations_are_read_when_no_meta_is_found() {
        assert_eq!(
            prescan(b"<?xml version=\"1.0\" encoding=\"windows-1250\"?><p>x").map(Encoding::name),
            Some("windows-1250")
        );
        assert_eq!(
            prescan(b"<?xml version='1.0' encoding='utf-16'?>").map(Encoding::name),
            Some("UTF-8")
        );
        assert_eq!(
            prescan(&[0x3C, 0x00, 0x3F, 0x00, 0x78, 0x00]).map(Encoding::name),
            Some("UTF-16LE")
        );
    }

    #[test]
    fn the_top_level_domain_informs_the_guess() {
        let guess = |tld| {
            decode(b"<p>\xcf\xf0\xe8\xe2\xe5\xf2</p>", None, tld)
                .encoding
                .name()
        };
        assert_eq!(guess(None), "windows-1251");
        assert_eq!(guess(Some("gr")), "ISO-8859-7");
        // Anything chardetng would panic on is left out.
        assert_eq!(guess(Some("GR")), "windows-1251");
        assert_eq!(guess(Some("co.gr")), "windows-1251");
        assert_eq!(guess(Some("ελ")), "windows-1251");
    }

    #[test]
    fn replacements_are_counted() {
        let decoded = decode(b"<meta charset=utf-8>a\xffb\xfe\xfdc", None, None);
        assert_eq!(decoded.replacements, 3);
        assert!(decoded.text.ends_with("a\u{fffd}b\u{fffd}\u{fffd}c"));
    }

    /// One encoding per kind of decoder, the replacement encoding included.
    const ENCODINGS: [&Encoding; 16] = [
        UTF_8,
        UTF_16LE,
        UTF_16BE,
        WINDOWS_1252,
        encoding_rs::WINDOWS_1251,
        encoding_rs::KOI8_R,
        encoding_rs::ISO_8859_2,
        encoding_rs::SHIFT_JIS,
        encoding_rs::EUC_JP,
        encoding_rs::ISO_2022_JP,
        encoding_rs::GB18030,
        encoding_rs::GBK,
        encoding_rs::BIG5,
        encoding_rs::EUC_KR,
        encoding_rs::REPLACEMENT,
        X_USER_DEFINED,
    ];

    proptest::proptest! {
        #[test]
        fn counting_decodes_as_decoding_with_replacement(
            bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..256),
            encoding in proptest::sample::select(ENCODINGS.to_vec()),
        ) {
            let (text, replacements) = decode_counting(encoding, &bytes);
            let (expected, had_errors) = encoding.decode_without_bom_handling(&bytes);
            proptest::prop_assert_eq!(&text, &expected);
            proptest::prop_assert_eq!(replacements > 0, had_errors);
        }
    }
}
