//! The Web API's JSON: the scrape request, its answer, and error answers (problem details).

use std::fmt;

use serde::de::{Deserializer as _, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use crate::fetch::error::{ApiError, FieldError};

/// The body of `POST /v1/scrape`: the raw HTML of `url`, rendered with JavaScript and fetched
/// from a country when asked.
pub(crate) fn scrape_body(url: &str, run_js: bool, location: Option<&str>) -> String {
    let mut body = Map::new();
    body.insert("url".into(), json!(url));
    body.insert("output".into(), json!(["html"]));
    if run_js {
        body.insert("run_js".into(), json!(true));
    }
    if let Some(location) = location {
        body.insert("location".into(), json!(location));
    }
    Value::Object(body).to_string()
}

/// What a successful answer carries.
pub(crate) struct Scraped {
    /// `results[0].html`; a format that is null counts as an empty page.
    pub(crate) html: String,
    /// `results[0].metadata.url`, the page's URL after redirects.
    pub(crate) final_url: Option<String>,
    /// The status the page's server answered with: `results[0].metadata.statuses.http_request.code`
    /// (or `results[0].status_code`, `results[0].metadata.status_code`).
    pub(crate) status_code: Option<u16>,
    pub(crate) request_id: Option<String>,
}

/// Reads a successful answer; `None` if it is not the expected JSON. Only the members used are
/// read: the others, and the results after the first, are skipped without being built, so an
/// answer costs little more memory than the page it holds.
pub(crate) fn scraped(body: &str) -> Option<Scraped> {
    let [results, answer_meta] = members(body, ["results", "metadata"])?;
    let [html, status_code, result_meta] = members(
        first_item(results?.get())?.get(),
        ["html", "status_code", "metadata"],
    )?;
    let html = match html.map(|raw| raw.get().trim()) {
        Some("null") | None => String::new(),
        Some(raw) if raw.starts_with('"') => serde_json::from_str(raw).ok()?,
        Some(_) => return None,
    };
    let [url, meta_status, statuses, meta_request_id] = meta_members(
        result_meta,
        ["url", "status_code", "statuses", "request_id"],
    );
    // The Web API reports the page's status as `metadata.statuses.http_request.code`.
    let [http_request] = meta_members(statuses, ["http_request"]);
    let [request_code] = meta_members(http_request, ["code"]);
    let [request_id] = meta_members(answer_meta, ["request_id"]);
    Some(Scraped {
        html,
        final_url: string(url),
        status_code: status_code
            .or(meta_status)
            .or(request_code)
            .and_then(|raw| serde_json::from_str::<u64>(raw.get()).ok())
            .and_then(|code| u16::try_from(code).ok())
            .filter(|code| (100..600).contains(code)),
        request_id: string(request_id).or_else(|| string(meta_request_id)),
    })
}

/// The members `names` of the JSON object `json`, as written (the last of each name, as in
/// any JSON object); the others are skipped without being built. `None` if it is not an
/// object.
fn members<'a, const N: usize>(
    json: &'a str,
    names: [&str; N],
) -> Option<[Option<&'a RawValue>; N]> {
    struct Pick<'n, const N: usize>([&'n str; N]);
    impl<'de, const N: usize> Visitor<'de> for Pick<'_, N> {
        type Value = [Option<&'de RawValue>; N];
        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("an object")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut found = [None; N];
            while let Some(key) = map.next_key::<String>()? {
                match self.0.iter().position(|name| *name == key) {
                    Some(index) => {
                        let value = map.next_value::<&'de RawValue>()?;
                        if let Some(slot) = found.get_mut(index) {
                            *slot = Some(value);
                        }
                    }
                    None => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok(found)
        }
    }
    let mut reader = serde_json::Deserializer::from_str(json);
    let found = reader.deserialize_map(Pick(names)).ok()?;
    reader.end().ok()?;
    Some(found)
}

/// The first item of the JSON array `json`, as written; the others are skipped without being
/// built. `None` if it is not an array or is empty.
fn first_item(json: &str) -> Option<&RawValue> {
    struct First;
    impl<'de> Visitor<'de> for First {
        type Value = Option<&'de RawValue>;
        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("an array")
        }
        fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
            let first = seq.next_element::<&'de RawValue>()?;
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(first)
        }
    }
    let mut reader = serde_json::Deserializer::from_str(json);
    let first = reader.deserialize_seq(First).ok()?;
    reader.end().ok()?;
    first
}

/// The members `names` of an optional metadata object; none when it is missing or not an
/// object.
fn meta_members<'a, const N: usize>(
    meta: Option<&'a RawValue>,
    names: [&str; N],
) -> [Option<&'a RawValue>; N] {
    meta.and_then(|meta| members(meta.get(), names))
        .unwrap_or([None; N])
}

/// A non-empty string value, as written; none for anything else.
fn string(raw: Option<&RawValue>) -> Option<String> {
    let raw = raw?.get().trim();
    if !raw.starts_with('"') {
        return None;
    }
    serde_json::from_str::<String>(raw)
        .ok()
        .filter(|text| !text.is_empty())
}

/// Bodies that are not problem details are kept up to this many bytes.
const EXCERPT_BYTES: usize = 500;

/// Error answers larger than this are not read as problem details, which are a few hundred
/// bytes: only their start is shown, and no JSON tree is built for them.
const PROBLEM_BYTES: usize = 1024 * 1024;

/// The forms of the key that a server echoing the request may write: as sent, escaped in JSON
/// (also with `\/` for `/`), and percent-encoded with upper- or lower-case digits. Each of
/// them also for the key with its character references decoded, as a page's title and
/// description are (and then written quoted in the front matter).
pub(crate) fn key_forms(key: &str) -> Vec<String> {
    let mut forms = Vec::new();
    for base in std::iter::once(key.to_owned()).chain(crate::metadata::decoded_forms(key)) {
        let json = serde_json::to_string(&base).unwrap_or_default();
        let json = json
            .get(1..json.len().saturating_sub(1))
            .unwrap_or_default()
            .to_owned();
        let (mut upper, mut lower) = (String::new(), String::new());
        for byte in base.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                upper.push(char::from(byte));
                lower.push(char::from(byte));
            } else {
                upper.push_str(&format!("%{byte:02X}"));
                lower.push_str(&format!("%{byte:02x}"));
            }
        }
        forms.extend([json.replace('/', "\\/"), json, upper, lower, base]);
    }
    forms.retain(|form| !form.is_empty());
    // Longer forms first, so that a form inside another does not leave part of it.
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    forms.dedup();
    forms
}

/// The character references the Markdown writer puts in place of a character, and that
/// character.
const REFERENCES: [(&[u8], u8); 5] = [
    (b"&amp;", b'&'),
    (b"&lt;", b'<'),
    (b"&gt;", b'>'),
    (b"&quot;", b'"'),
    (b"&#92;", b'\\'),
];

/// A byte as [`written_forms`] compares it: links write a backslash as a slash, and host names
/// in lower case.
fn compared(byte: u8) -> u8 {
    match byte {
        b'\\' => b'/',
        _ => byte.to_ascii_lowercase(),
    }
}

/// `text` with what Markdown and links may have done to a character undone: a backslash
/// before ASCII punctuation, the character references of [`REFERENCES`], and a percent-encoded
/// ASCII byte; then each byte [`compared`]. Each character so written becomes one byte, so with
/// `shifts` given, it gets the byte of the result where that happens and how many bytes of
/// `text` were left out up to there.
fn unescaped(text: &str, mut shifts: Option<&mut Vec<(usize, usize)>>) -> Option<String> {
    let hex = |byte: u8| char::from(byte).to_digit(16);
    let bytes = text.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let mut left_out = 0;
    while let Some(rest) = bytes.get(at..).filter(|rest| !rest.is_empty()) {
        let (byte, length) = match rest {
            [b'\\', next, ..] if next.is_ascii_punctuation() => (*next, 2),
            [b'&', ..] => REFERENCES
                .iter()
                .find(|(reference, _)| rest.starts_with(reference))
                .map_or((b'&', 1), |&(reference, byte)| (byte, reference.len())),
            [b'%', high, low, ..] => match (hex(*high), hex(*low)) {
                (Some(high), Some(low)) if high < 8 => {
                    (u8::try_from(high * 16 + low).unwrap_or(b'%'), 3)
                }
                _ => (b'%', 1),
            },
            [byte, ..] => (*byte, 1),
            [] => break,
        };
        if length > 1 {
            left_out += length - 1;
            if let Some(shifts) = shifts.as_deref_mut() {
                shifts.push((plain.len(), left_out));
            }
        }
        plain.push(compared(byte));
        at += length;
    }
    // Only ASCII bytes are joined or changed, so the result is UTF-8 as `text` is.
    String::from_utf8(plain).ok()
}

/// `key` as [`unescaped`] text is compared with it.
fn compared_key(key: &str) -> String {
    key.bytes().map(|byte| char::from(compared(byte))).collect()
}

/// Whether `text` holds `key` as Markdown or a link may have written it: with backslashes
/// before its punctuation, characters as references or percent-encoded, a backslash as a
/// slash, or in another case (for the MCP server).
#[cfg(feature = "cli")]
pub(crate) fn holds_written(text: &str, key: &str) -> bool {
    unescaped(text, None).is_some_and(|plain| plain.contains(&compared_key(key)))
}

/// The byte ranges of `text` that hold `key` as [`holds_written`] finds it.
pub(crate) fn written_forms(text: &str, key: &str) -> Vec<std::ops::Range<usize>> {
    let key = compared_key(key);
    let mut shifts = Vec::new();
    let Some(plain) = unescaped(text, Some(&mut shifts)).filter(|plain| plain.contains(&key))
    else {
        return Vec::new();
    };
    // The bytes of `text` left out before byte `at` of `plain`.
    let before = |at: usize| {
        let index = shifts.partition_point(|&(byte, _)| byte < at);
        index
            .checked_sub(1)
            .and_then(|index| shifts.get(index))
            .map_or(0, |&(_, left_out)| left_out)
    };
    plain
        .match_indices(&key)
        .map(|(start, found)| {
            let end = start + found.len();
            start + before(start)..end + before(end)
        })
        .collect()
}

/// `text` with every form of `key` replaced by `***`: as the Markdown writer may have written
/// it, then each form of [`key_forms`].
pub(crate) fn redact(text: &str, key: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut written = 0;
    for range in written_forms(text, key) {
        clean.push_str(text.get(written..range.start).unwrap_or_default());
        clean.push_str("***");
        written = range.end;
    }
    clean.push_str(text.get(written..).unwrap_or_default());
    key_forms(key)
        .iter()
        .fold(clean, |text, form| text.replace(form.as_str(), "***"))
}

/// The error of an answer with `status`. The key, in each form a server may echo it in, is
/// removed from anything the server sent.
pub(crate) fn api_error(status: u16, body: &str, key: &str) -> ApiError {
    let forms = key_forms(key);
    let clean = |text: String| {
        forms
            .iter()
            .fold(text, |text, form| text.replace(form.as_str(), "***"))
    };
    let problem: Option<Value> = (body.len() <= PROBLEM_BYTES)
        .then(|| serde_json::from_str(body).ok())
        .flatten()
        // Problem details say what went wrong; other JSON is shown as its text.
        .filter(|value: &Value| {
            ["title", "detail", "errors"]
                .iter()
                .any(|name| value.get(name).is_some())
        });
    match problem {
        Some(problem) => {
            let errors = match problem.get("errors") {
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|item| {
                        FieldError::new(
                            text(Some(item), "pointer").map(clean),
                            text(Some(item), "detail").map(clean),
                        )
                    })
                    .collect(),
                _ => Vec::new(),
            };
            ApiError::new(
                status,
                text(Some(&problem), "title").map(clean),
                text(Some(&problem), "detail").map(clean),
                errors,
                text(problem.get("metadata"), "request_id")
                    .or_else(|| text(Some(&problem), "request_id"))
                    .map(clean),
                None,
            )
        }
        None => {
            let trimmed = body.trim();
            // The key goes before the text is cut, so a key across the cut cannot stay half.
            let excerpt = (!trimmed.is_empty()).then(|| excerpt(&clean(trimmed.to_owned())));
            ApiError::new(status, None, None, Vec::new(), None, excerpt)
        }
    }
}

/// The start of `text`, at most [`EXCERPT_BYTES`] bytes, cut at a character boundary.
fn excerpt(text: &str) -> String {
    if text.len() <= EXCERPT_BYTES {
        return text.to_owned();
    }
    let mut end = EXCERPT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", text.get(..end).unwrap_or_default())
}

/// A string member of an optional JSON object.
fn text(object: Option<&Value>, name: &str) -> Option<String> {
    match object?.get(name)? {
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_key_is_removed_in_every_form_markdown_and_links_write_it() {
        for (text, key, clean) in [
            ("a \\_k\\*e\\*y\\_ b", "_k*e*y_", "a *** b"),
            ("\\* \\* key \\[x\\]", "key", "\\* \\* *** \\[x\\]"),
            ("x/k%2Ae*y_ z", "k*e*y_", "x/*** z"),
            ("x/k%2ae%2Ay_ z", "k*e*y_", "x/*** z"),
            (
                "https://HOST-KEY.example/",
                "Host-Key",
                "https://***.example/",
            ),
            ("k&amp;y &lt;v&gt; &quot;q&#92;", "k&y <v> \"q\\", "***"),
            (
                "[a](https://x.example/fake-key_0006/)",
                "fake-key_0006\\",
                "[a](https://x.example/***)",
            ),
            (
                "caf\u{e9} \\#key\\# \u{1F600}",
                "#key#",
                "caf\u{e9} *** \u{1F600}",
            ),
            ("plain text", "key", "plain text"),
            ("100% %zz %4", "%zz", "100% *** %4"),
            // A title or description decodes the references a key holds once more.
            ("title: \"k&y <v>\"", "k&amp;y &lt;v&gt;", "title: \"***\""),
            ("title: \"a&b\"", "a&amp;amp;b", "title: \"***\""),
        ] {
            assert_eq!(redact(text, key), clean, "{text:?} {key:?}");
        }
    }

    use super::*;

    #[test]
    fn the_request_body_sends_only_what_is_set() {
        let parse = |body: String| serde_json::from_str::<Value>(&body).unwrap();
        assert_eq!(
            parse(scrape_body("https://example.com/", false, None)),
            json!({"url": "https://example.com/", "output": ["html"]})
        );
        assert_eq!(
            parse(scrape_body("https://example.de/", true, Some("DE"))),
            json!({"url": "https://example.de/", "output": ["html"], "run_js": true, "location": "DE"})
        );
    }

    #[test]
    fn a_successful_answer_gives_html_final_url_and_request_id() {
        let body = r#"{"status":200,"results":[{"html":"<p>Hi</p>","markdown":null,
            "metadata":{"url":"https://example.com/final"}}],"metadata":{"request_id":"r-1"}}"#;
        let scraped = scraped(body).unwrap();
        assert_eq!(scraped.html, "<p>Hi</p>");
        assert_eq!(
            scraped.final_url.as_deref(),
            Some("https://example.com/final")
        );
        assert_eq!(scraped.request_id.as_deref(), Some("r-1"));
    }

    #[test]
    fn null_html_is_an_empty_page_and_other_shapes_are_unreadable() {
        assert_eq!(scraped(r#"{"results":[{"html":null}]}"#).unwrap().html, "");
        assert!(scraped(r#"{"results":[]}"#).is_none());
        assert!(scraped(r#"{"results":[{"html":5}]}"#).is_none());
        assert!(scraped("not json").is_none());
    }

    #[test]
    fn the_page_status_is_read_where_the_web_api_reports_it() {
        // The shape of a real answer for a page that does not exist.
        let body = r#"{"state":"done","results":[{"html":"<title>Page not found</title>","metadata":{"page":1,"run_js":false,"url":"https://example.com/gone","statuses":{"http_request":{"code":404,"tag":"HTTP_NOT_FOUND"}}}}],"metadata":{"timestamp":1,"request_id":"r-2"}}"#;
        let read = scraped(body).unwrap();
        assert_eq!(read.status_code, Some(404));
        assert_eq!(read.request_id.as_deref(), Some("r-2"));
        // A status outside 100-599, or of another type, counts as none.
        for code in ["0", "600", "\"404\"", "null", "4.04"] {
            let body = format!(
                r#"{{"results":[{{"html":"","metadata":{{"statuses":{{"http_request":{{"code":{code}}}}}}}}}]}}"#
            );
            assert_eq!(scraped(&body).unwrap().status_code, None, "{code}");
        }
        // Statuses that are not objects are ignored.
        let body = r#"{"results":[{"html":"","metadata":{"statuses":[404]}}]}"#;
        assert_eq!(scraped(body).unwrap().status_code, None);
        let body = r#"{"results":[{"html":"","metadata":{"statuses":{"http_request":404}}}]}"#;
        assert_eq!(scraped(body).unwrap().status_code, None);
    }

    #[test]
    fn only_the_fields_used_are_read_from_a_large_answer() {
        // Members it does not use, and results after the first, are skipped unread.
        let extra = "0,".repeat(2_000_000);
        let results = r#"{"html":"<p>Later</p>"},"#.repeat(10_000);
        let body = format!(
            r#"{{"extra":[{extra}0],"results":[{{"html":"<p>Hi</p>","status_code":203,"metadata":{{"url":"https://example.com/final","x":[{extra}0]}}}},{results}{{}}],"metadata":{{"request_id":"r-1"}}}}"#
        );
        let read = scraped(&body).unwrap();
        assert_eq!(read.html, "<p>Hi</p>");
        assert_eq!(read.status_code, Some(203));
        assert_eq!(read.final_url.as_deref(), Some("https://example.com/final"));
        assert_eq!(read.request_id.as_deref(), Some("r-1"));
        // A later member of the same name wins, as in any JSON object.
        let twice = r#"{"results":[{"html":"first","html":"second"}]}"#;
        assert_eq!(scraped(twice).unwrap().html, "second");
    }

    #[test]
    fn a_large_error_answer_is_shown_as_its_start() {
        let body = format!(
            r#"{{"title":"T","detail":"{}"}}"#,
            "x".repeat(2 * 1024 * 1024)
        );
        let error = api_error(500, &body, "the-key").to_string();
        assert!(error.len() < 2_000, "{} bytes", error.len());
        assert!(error.contains(r#"{"title":"T""#), "{error}");
    }

    #[test]
    fn problem_details_are_read() {
        let body = r##"{"status":400,"title":"VALIDATION_ERROR","detail":"The request is invalid.",
            "errors":[{"pointer":"#/url","detail":"Value not supported."}],"metadata":{"request_id":"r-2"}}"##;
        let error = api_error(400, body, "key");
        assert_eq!(error.status(), 400);
        assert_eq!(error.title(), Some("VALIDATION_ERROR"));
        assert_eq!(error.errors().len(), 1);
        assert_eq!(error.errors()[0].pointer(), Some("#/url"));
        assert_eq!(
            error.to_string(),
            "the Oxylabs Web API answered 400 VALIDATION_ERROR: The request is invalid.; #/url: Value not supported. (request r-2)"
        );
    }

    #[test]
    fn other_bodies_are_kept_short_and_the_key_removed() {
        let page = format!("<html>Bad gateway {}</html>", "é".repeat(400));
        let error = api_error(502, &page, "key");
        let body = error.body().unwrap();
        assert!(
            body.len() <= EXCERPT_BYTES + "…".len() && body.ends_with('…'),
            "{}",
            body.len()
        );
        let echoed = api_error(500, "Authorization: Bearer sk-secret", "sk-secret");
        assert_eq!(echoed.body(), Some("Authorization: Bearer ***"));
        assert_eq!(api_error(401, "", "key").body(), None);
    }

    #[test]
    fn json_that_is_not_problem_details_is_kept_as_the_body() {
        let error = api_error(400, r#"{"message":"Request rejected: key"}"#, "key");
        assert_eq!(error.title(), None);
        assert_eq!(error.body(), Some(r#"{"message":"Request rejected: ***"}"#));
    }

    #[test]
    fn a_key_cut_by_the_excerpt_is_still_removed() {
        let key = "secret-key-0123456789";
        let body = format!("{}{key}{}", "x".repeat(EXCERPT_BYTES - 8), "y".repeat(600));
        let kept = api_error(500, &body, key)
            .body()
            .unwrap_or_default()
            .to_owned();
        assert!(!kept.contains(key.get(..8).unwrap_or(key)), "{kept}");
    }

    const KEY: &str = "pk-ABCDEFGH12345678";

    /// Whether `shown` holds 8 or more characters of the key in a row.
    fn shows_the_key(shown: &str) -> bool {
        (0..=KEY.len() - 8).any(|start| {
            KEY.get(start..start + 8)
                .is_some_and(|piece| shown.contains(piece))
        })
    }

    proptest::proptest! {
        #[test]
        fn no_answer_panics_or_shows_the_key(
            prefix in ".{0,600}",
            suffix in ".{0,600}",
            status in 100u16..600,
            json in proptest::bool::ANY,
        ) {
            let echoed = format!("{prefix}{KEY}{suffix}");
            let body = if json {
                json!({"title": echoed, "detail": echoed, "errors": [{"pointer": echoed, "detail": echoed}],
                    "metadata": {"request_id": echoed}}).to_string()
            } else {
                echoed
            };
            let _ = scraped(&body);
            let error = api_error(status, &body, KEY);
            let shown = format!("{error} {error:?} {:?}", error.body());
            proptest::prop_assert!(!shows_the_key(&shown), "{}", shown);
        }

        #[test]
        fn no_successful_answer_panics(body in ".{0,2000}") {
            let _ = scraped(&body);
            let _ = scraped(&format!("{{\"results\":[{{\"html\":{body:?},\"metadata\":{{\"url\":{body:?}}},\"status_code\":{}}}]}}", body.len()));
        }
    }

    #[test]
    fn a_401_without_details_says_what_to_check() {
        let text = api_error(401, "", "key").to_string();
        assert!(
            text.starts_with("the Oxylabs Web API answered 401: the key was not accepted"),
            "{text}"
        );
    }

    #[test]
    fn a_success_status_without_a_result_does_not_read_as_success() {
        let text = api_error(200, "<<<not json", "key").to_string();
        assert_eq!(
            text,
            "the Oxylabs Web API answered 200 without a page's result: <<<not json"
        );
    }
}
