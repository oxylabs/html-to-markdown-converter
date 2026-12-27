//! The exported functions called as C calls them. Tests that convert are too slow for Miri,
//! which runs the rest (the unsafe helpers, the handle's life, misuse and panics).

use std::cell::Cell;
use std::collections::HashMap;
use std::ptr;
use std::sync::{Mutex, OnceLock};

use html_to_markdown_converter::{Options, convert};
use serde_json::Value;

use super::*;

/// Prefix on inputs whose execution thread is recorded by tests.
const THREAD_PROBE_PREFIX: &[u8] = b"https://example.invalid/__htm_thread_probe_";

thread_local! {
    static ON_CALLING_THREAD: Cell<bool> = const { Cell::new(false) };
}

fn thread_probes() -> &'static Mutex<HashMap<Vec<u8>, bool>> {
    static PROBES: OnceLock<Mutex<HashMap<Vec<u8>, bool>>> = OnceLock::new();
    PROBES.get_or_init(Mutex::default)
}

/// Records whether a probed input ran on the caller's own thread.
pub(crate) fn record_thread(input: &[u8]) {
    if input.starts_with(THREAD_PROBE_PREFIX) {
        let on_caller = ON_CALLING_THREAD.with(Cell::get);
        thread_probes()
            .lock()
            .unwrap()
            .insert(input.to_vec(), on_caller);
    }
}

/// Calls `function` with a probed input and returns `(result, ran_on_calling_thread)`.
fn call_and_check_thread(
    function: Convert,
    tag: &str,
    options: Option<&[u8]>,
    fallback: Option<&[u8]>,
) -> (Owned, bool) {
    let mut input = THREAD_PROBE_PREFIX.to_vec();
    input.extend_from_slice(tag.as_bytes());
    ON_CALLING_THREAD.with(|flag| flag.set(true));
    let result = call(function, Some(&input), options, fallback, None);
    ON_CALLING_THREAD.with(|flag| flag.set(false));
    let on_caller = thread_probes()
        .lock()
        .unwrap()
        .remove(&input)
        .expect("probe was recorded");
    (result, on_caller)
}

/// HTML that makes the conversion panic, in test builds only.
const PANIC: &str = "<p>panic in a test build</p>";
/// HTML whose panic payload panics again when dropped, in test builds only.
const PANIC_TWICE: &str = "<p>panic twice in a test build</p>";

/// A payload whose drop panics.
struct PanicsWhenDropped;

impl Drop for PanicsWhenDropped {
    fn drop(&mut self) {
        panic!("the payload's drop panics");
    }
}

/// Panics for the test inputs above; called by every conversion of a test build.
pub(crate) fn panic_on_request(html: &[u8]) {
    if html == PANIC.as_bytes() {
        panic!("a panic forced by a test");
    }
    if html == PANIC_TWICE.as_bytes() {
        panic::panic_any(PanicsWhenDropped);
    }
}

/// A result, freed when dropped.
struct Owned(*mut HtmResult);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the result came from this library and is freed once.
        unsafe { htm_result_free(self.0) };
    }
}

impl Owned {
    fn status(&self) -> i32 {
        // SAFETY: the result is live.
        unsafe { htm_result_status(self.0) }
    }

    fn http_status(&self) -> i32 {
        // SAFETY: the result is live.
        unsafe { htm_result_http_status(self.0) }
    }

    fn view(&self) -> *const HtmView {
        // SAFETY: the result is live.
        unsafe { htm_result_view(self.0) }
    }

    fn json(&self) -> Option<String> {
        read(self.0, htm_result_json)
    }

    fn code(&self) -> Option<String> {
        read(self.0, htm_result_error_code)
    }

    fn message(&self) -> String {
        read(self.0, htm_result_error_message).unwrap_or_default()
    }

    fn markdown(&self) -> String {
        let json: Value = serde_json::from_str(&self.json().unwrap()).unwrap();
        json["markdown"].as_str().unwrap().to_owned()
    }
}

type Accessor = unsafe extern "C" fn(*const HtmResult, *mut usize) -> *const u8;

/// A text the accessor gives, copied.
fn read(result: *const HtmResult, accessor: Accessor) -> Option<String> {
    let mut len = usize::MAX;
    // SAFETY: `result` is live or NULL, and `len` is writable.
    let start = unsafe { accessor(result, &raw mut len) };
    if start.is_null() {
        assert_eq!(len, 0);
        return None;
    }
    // SAFETY: the accessor returned `len` bytes that live as long as the result.
    let bytes = unsafe { std::slice::from_raw_parts(start, len) };
    Some(String::from_utf8(bytes.to_vec()).unwrap())
}

type Convert = unsafe extern "C" fn(
    *const u8,
    usize,
    *const u8,
    usize,
    *const u8,
    usize,
    *const u8,
    usize,
) -> *mut HtmResult;

/// A buffer as C passes it: (pointer, length), NULL for `None`.
fn buffer(bytes: Option<&[u8]>) -> Buffer {
    bytes.map_or((ptr::null(), 0), |bytes| (bytes.as_ptr(), bytes.len()))
}

/// Calls `function` with these buffers.
fn call(
    function: Convert,
    input: Option<&[u8]>,
    options: Option<&[u8]>,
    fallback: Option<&[u8]>,
    key: Option<&[u8]>,
) -> Owned {
    let ((input, input_len), (options, options_len)) = (buffer(input), buffer(options));
    let ((fallback, fallback_len), (key, key_len)) = (buffer(fallback), buffer(key));
    // SAFETY: every buffer is NULL with length 0 or a live slice.
    let result = unsafe {
        function(
            input,
            input_len,
            options,
            options_len,
            fallback,
            fallback_len,
            key,
            key_len,
        )
    };
    assert!(!result.is_null());
    Owned(result)
}

/// `htm_convert` of `html` with these settings and no key.
fn text(html: &str, options: &str, fallback: &str) -> Owned {
    call(
        htm_convert,
        Some(html.as_bytes()),
        Some(options.as_bytes()),
        Some(fallback.as_bytes()),
        None,
    )
}

fn failed(result: &Owned, status: i32, code: &str) -> String {
    assert_eq!(
        (result.status(), result.code().as_deref()),
        (status, Some(code)),
        "{} {:?}",
        result.message(),
        result.json()
    );
    assert_eq!(result.json(), None);
    assert!(result.view().is_null());
    assert_eq!(result.http_status(), 0);
    result.message()
}

/// A page whose HTML is not its content, so that refetching asks for a client.
const CHALLENGE: &str = "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body><div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">example.com</h1><p>Verifying you are human. This may take a few seconds.</p></div></div><script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script></body></html>";

#[test]
fn the_abi_version_is_2() {
    assert_eq!(htm_abi_version(), 2);
}

#[test]
fn view_helpers_handle_absent_empty_and_token_count_states() {
    let absent = view::optional_str(None);
    assert!(absent.ptr.is_null() && absent.len == 0);

    let empty = view::optional_str(Some(""));
    assert!(!empty.ptr.is_null() && empty.len == 0);

    let present = view::present_str("hello");
    assert_eq!(present.ptr, "hello".as_ptr());
    assert_eq!(present.len, 5);

    assert_eq!(view::token_count_fields(None), (0, 0));
    assert_eq!(view::token_count_fields(Some(0)), (1, 0));
    assert_eq!(view::token_count_fields(Some(42)), (1, 42));
}

#[test]
fn view_lifecycle_for_empty_and_error_is_sound_under_miri() {
    // SAFETY: NULL is permitted.
    assert!(unsafe { htm_result_view(ptr::null()) }.is_null());

    // Error result returns NULL view.
    let err = text("<p>", "{", "{}");
    assert_eq!(err.status(), HTM_INVALID_OPTION);
    assert!(err.view().is_null());

    // Present empty HTML runs fast enough under Miri to exercise the full Converted lifecycle:
    // HtmView creation, reading view fields, lazy OnceLock JSON caching, and drop order.
    let ok = call(htm_convert, None, None, None, None);
    assert_eq!(ok.status(), HTM_OK);
    let view_ptr = ok.view();
    assert!(!view_ptr.is_null());
    // SAFETY: `ok` is live and `view_ptr` points to its `HtmView`.
    let v = unsafe { &*view_ptr };
    assert_eq!(v.schema_version, 1);
    assert!(!v.markdown.ptr.is_null() && v.markdown.len == 0);
    assert!(v.title.ptr.is_null() && v.title.len == 0);
    assert!(v.open_graph.is_null() && v.open_graph_len == 0);
    assert!(v.json_ld.is_null() && v.json_ld_len == 0);
    assert_eq!(v.has_token_count, 1);
    assert_eq!(v.token_count, 0);
    let json1 = ok.json().unwrap();
    let json2 = ok.json().unwrap();
    assert_eq!(json1, json2);
    assert_eq!(ok.view(), view_ptr);
}

#[test]
fn view_with_arrays_and_concurrent_reads_is_sound_under_miri() {
    let html = concat!(
        "<html><head><title>T</title>",
        "<meta property=\"og:title\" content=\"OG\">",
        "<meta property=\"og:image\" content=\"https://example.com/1.png\">",
        "<meta property=\"og:image\" content=\"https://example.com/2.png\">",
        "<script type=\"application/ld+json\">{\"a\":1}</script>",
        "<script type=\"application/ld+json\">{bad</script>",
        "</head><body><p>hi</p></body></html>",
    );
    let ok = text(html, "{}", "{}");
    assert_eq!(ok.status(), HTM_OK);

    // SAFETY: `ok` stays live across the thread scope.
    let shared: &HtmResult = unsafe { &*ok.0 };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let raw = ptr::from_ref(shared);
                // SAFETY: `raw` is live for the scope.
                let vp = unsafe { htm_result_view(raw) };
                assert!(!vp.is_null());
                // SAFETY: `vp` points to `shared`'s immutable view.
                let v = unsafe { &*vp };
                // SAFETY: all slices and strings live as long as `shared`.
                unsafe {
                    let og = std::slice::from_raw_parts(v.open_graph, v.open_graph_len);
                    assert_eq!(og.len(), 2);
                    for prop in og {
                        let _ = std::slice::from_raw_parts(prop.name.ptr, prop.name.len);
                        let vals = std::slice::from_raw_parts(prop.values, prop.values_len);
                        for val in vals {
                            let _ = std::slice::from_raw_parts(val.ptr, val.len);
                        }
                    }
                    let ld = std::slice::from_raw_parts(v.json_ld, v.json_ld_len);
                    assert_eq!(ld.len(), 1);
                    let _ = std::slice::from_raw_parts(ld[0].ptr, ld[0].len);
                    let reasons = std::slice::from_raw_parts(v.reasons, v.reasons_len);
                    assert!(!reasons.is_empty());
                    let _ = std::slice::from_raw_parts(reasons[0].code.ptr, reasons[0].code.len);
                    let warnings = std::slice::from_raw_parts(v.warnings, v.warnings_len);
                    assert!(!warnings.is_empty());
                    let _ = std::slice::from_raw_parts(
                        warnings[0].message.ptr,
                        warnings[0].message.len,
                    );
                }
                let mut len = 0;
                // SAFETY: `raw` is live and `len` is writable.
                let jp = unsafe { htm_result_json(raw, &raw mut len) };
                assert!(!jp.is_null() && len > 0);
                // SAFETY: `jp` points to `len` readable bytes owned by `shared`.
                let _ = unsafe { std::slice::from_raw_parts(jp, len) };
            });
        }
    });
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn a_conversion_gives_the_same_json_as_the_other_languages() {
    let html = "<html><head><title>T</title></head><body><h1>Hi</h1><p>Text.</p></body></html>";
    let options = r#"{"mode":"full","url":"https://example.com/"}"#;
    let result = text(html, options, r#"{"js_render":true}"#);
    assert_eq!(result.status(), HTM_OK);
    assert_eq!((result.code(), result.message()), (None, String::new()));
    let expected = convert(html, &serde_json::from_str::<Options>(options).unwrap()).unwrap();
    assert_eq!(
        result.json().unwrap(),
        serde_json::to_string(&expected).unwrap()
    );
    let json: Value = serde_json::from_str(&result.json().unwrap()).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(result.markdown(), expected.markdown());
    // Bytes in another encoding, named or detected.
    let bytes = b"<html><head><meta charset=windows-1252></head><body><p>caf\xe9</p></body></html>";
    let result = call(htm_convert_bytes, Some(bytes), None, None, None);
    assert_eq!(result.markdown(), "café\n");
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn empty_buffers_are_empty_input_and_default_settings() {
    for empty in [None, Some(&b""[..])] {
        for function in [htm_convert as Convert, htm_convert_bytes] {
            let result = call(function, empty, empty, empty, None);
            assert_eq!(result.status(), HTM_OK, "{}", result.message());
            assert_eq!(result.markdown(), "");
        }
    }
}

#[test]
fn null_with_a_length_is_a_misuse() {
    let named = [
        (
            0,
            "html is NULL with a length of 3; NULL needs a length of 0",
        ),
        (
            1,
            "options_json is NULL with a length of 3; NULL needs a length of 0",
        ),
        (
            2,
            "fallback_json is NULL with a length of 3; NULL needs a length of 0",
        ),
        (
            3,
            "api_key is NULL with a length of 3; NULL needs a length of 0",
        ),
    ];
    for (which, message) in named {
        let mut buffers = [(b"{}".as_ptr(), 2); 4];
        buffers[0] = (b"<p>".as_ptr(), 3);
        buffers[which] = (ptr::null(), 3);
        let [html, options, fallback, key] = buffers;
        for (function, name) in [
            (htm_convert as Convert, "html"),
            (htm_convert_bytes, "html"),
            (htm_convert_url, "url"),
        ] {
            // SAFETY: the buffers are live slices, except the NULL one under test.
            let result = Owned(unsafe {
                function(
                    html.0, html.1, options.0, options.1, fallback.0, fallback.1, key.0, key.1,
                )
            });
            let got = failed(&result, HTM_INVALID_ARGUMENT, "invalid_argument");
            assert_eq!(got, message.replace("html", name));
        }
    }
    let huge = Owned(
        // SAFETY: the library refuses the length before reading anything.
        unsafe {
            htm_convert(
                b"x".as_ptr(),
                usize::MAX,
                ptr::null(),
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
            )
        },
    );
    let message = failed(&huge, HTM_INVALID_ARGUMENT, "invalid_argument");
    assert!(
        message.contains("more than any buffer can hold"),
        "{message}"
    );
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn text_that_is_not_utf8_is_broken_html() {
    let broken: &[u8] = b"<p>caf\xe9 \xf0\x9f\x98 cr\xc3\xa8me</p>";
    let lossy = String::from_utf8_lossy(broken);
    assert_eq!(lossy, "<p>caf\u{fffd} \u{fffd} crème</p>");
    let result = call(htm_convert, Some(broken), None, None, None);
    assert_eq!(result.status(), HTM_OK);
    let expected = convert(&lossy, &Options::new()).unwrap();
    assert_eq!(
        result.json().unwrap(),
        serde_json::to_string(&expected).unwrap()
    );
    assert_eq!(result.markdown(), "caf\u{fffd} \u{fffd} crème\n");
}

#[test]
fn utf8_lossy_matches_std_across_simd_boundaries() {
    use std::borrow::Cow;

    let long_ascii = "a".repeat(257);
    let long_utf8 = format!("{}café 日本語 🌍{}", "x".repeat(63), "y".repeat(129));
    for valid in ["", "hi", long_ascii.as_str(), long_utf8.as_str()] {
        let got = utf8_lossy(valid.as_bytes());
        assert!(
            matches!(got, Cow::Borrowed(_)),
            "expected borrowed for valid UTF-8"
        );
        assert_eq!(got.as_ref(), valid);
    }

    let cases: &[&[u8]] = &[
        b"\xff",
        b"\x80",
        b"\xc0\xaf",
        b"\xed\xa0\x80",
        b"\xf4\x90\x80\x80",
        b"\xf0\x9f\x98",
        b"<p>caf\xe9 \xf0\x9f\x98 cr\xc3\xa8me</p>",
    ];
    for &bad in cases {
        for pad in [0usize, 15, 16, 31, 32, 63, 64, 128] {
            let mut buf = vec![b'a'; pad];
            buf.extend_from_slice(bad);
            buf.extend_from_slice(&[b'z'; 70]);
            let got = utf8_lossy(&buf);
            assert!(matches!(got, Cow::Owned(_)));
            assert_eq!(got.as_ref(), String::from_utf8_lossy(&buf).as_ref());
        }
    }
}

#[test]
fn the_input_limit_counts_the_bytes_given_before_any_becomes_u_fffd() {
    // 100 invalid bytes would be 300 bytes of U+FFFD.
    let broken = [0xff_u8; 100];
    let result = call(
        htm_convert,
        Some(&broken),
        Some(br#"{"max_input_bytes":50}"#),
        None,
        None,
    );
    let message = failed(&result, HTM_INPUT_TOO_LARGE, "input_too_large");
    assert!(
        message.starts_with("the input is 100 bytes, more than max_input_bytes (50)"),
        "{message}"
    );
    let result = call(
        htm_convert,
        Some(&broken),
        Some(br#"{"max_input_bytes":0}"#),
        None,
        None,
    );
    let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
    assert!(message.starts_with("invalid max_input_bytes"), "{message}");
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn input_within_the_limit_is_converted_though_u_fffd_makes_it_longer() {
    // 20 invalid bytes are 60 bytes of U+FFFD, more than the limit of the 20 bytes given.
    let result = call(
        htm_convert,
        Some(&[0xff_u8; 20]),
        Some(br#"{"max_input_bytes":50}"#),
        None,
        None,
    );
    assert_eq!(result.status(), HTM_OK, "{}", result.message());
    assert_eq!(result.markdown(), format!("{}\n", "\u{fffd}".repeat(20)));
}

#[test]
fn the_fetch_options_are_checked_before_the_input_size() {
    for function in [htm_convert as Convert, htm_convert_bytes] {
        let result = call(
            function,
            Some(b"more than ten bytes"),
            Some(br#"{"max_input_bytes":10}"#),
            Some(br#"{"max_requests":9}"#),
            None,
        );
        let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
        assert!(message.starts_with("invalid max_requests"), "{message}");
    }
}

#[test]
fn a_url_that_is_not_utf8_is_refused_before_any_request() {
    let result = call(
        htm_convert_url,
        Some(b"https://user:pw@example.com/caf\xe9"),
        None,
        None,
        Some(b"ffi-test-key"),
    );
    let message = failed(&result, HTM_INVALID_URL, "invalid_url");
    assert_eq!(
        message,
        "cannot fetch \"https://***@example.com/caf\u{fffd}\": it is not valid UTF-8"
    );
}

#[test]
fn a_url_that_is_not_utf8_never_shows_its_user_name_or_password() {
    // The core's own table of credentials that end the authority early or follow a mistyped
    // scheme, each with a byte that is not UTF-8.
    for url in [
        "https://user:s3/cret@example.com/caf",
        "https://user:s3?cret@example.com/caf",
        "https://user:s3#cret@example.com/caf",
        "https://user:s3\\cret@example.com/caf",
        "https://user:p://s3cret@example.com/caf",
        "https:///user:s3cret@example.com/caf",
        "https:/user:s3cret@example.com/caf",
        "https:user:s3cret@example.com/caf",
        "https:user:p://s3cret@example.com/caf",
        "https:\\\\user:s3cret@example.com/caf",
        "https//user:s3cret@example.com/caf",
        "user:s3cret@example.com/caf",
        "user:p://s3cret@example.com/caf",
        "1http://user:s3cret@example.com/caf",
        "://user:s3cret@example.com/caf",
        "https://user:s3cret@example.com/caf",
    ] {
        let mut bytes = url.as_bytes().to_vec();
        bytes.push(0xe9);
        let result = call(
            htm_convert_url,
            Some(&bytes),
            None,
            None,
            Some(b"ffi-test-key"),
        );
        let message = failed(&result, HTM_INVALID_URL, "invalid_url");
        assert!(
            !message.contains("user") && !message.contains("s3"),
            "{url}: {message}"
        );
        assert!(
            message.ends_with("***@example.com/caf\u{fffd}\": it is not valid UTF-8"),
            "{url}: {message}"
        );
    }

    // Valid RFC 3986 schemes are kept; invalid prefixes before `://` are not.
    let valid_scheme = call(
        htm_convert_url,
        Some(b"custom+1.0-a://user:p://s3cret@example.com/caf\xe9"),
        None,
        None,
        Some(b"ffi-test-key"),
    );
    assert_eq!(
        failed(&valid_scheme, HTM_INVALID_URL, "invalid_url"),
        "cannot fetch \"custom+1.0-a://***@example.com/caf\u{fffd}\": it is not valid UTF-8"
    );
    let bad_scheme = call(
        htm_convert_url,
        Some(b"user:p://s3cret@example.com/caf\xe9"),
        None,
        None,
        Some(b"ffi-test-key"),
    );
    assert_eq!(
        failed(&bad_scheme, HTM_INVALID_URL, "invalid_url"),
        "cannot fetch \"***@example.com/caf\u{fffd}\": it is not valid UTF-8"
    );
}

#[test]
fn settings_are_json_objects() {
    for (options, fallback, start) in [
        ("[]", "{}", "invalid options: expected a JSON object"),
        (
            r#"["full"]"#,
            "{}",
            "invalid options: expected a JSON object",
        ),
        (
            "{}",
            "[]",
            "invalid fallback options: expected a JSON object",
        ),
        (
            "{}",
            "[false,true]",
            "invalid fallback options: expected a JSON object",
        ),
        (
            "{}",
            r#"{"names":["S","U"]}"#,
            "invalid fallback options: invalid type: sequence",
        ),
    ] {
        let result = text("<p>", options, fallback);
        let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
        assert!(
            message.starts_with(start),
            "{options} {fallback}: {message}"
        );
    }
}

#[test]
fn settings_that_are_not_utf8_are_invalid_options() {
    let result = call(
        htm_convert,
        Some(b"<p>"),
        Some(b"{\"url\":\"\xff\"}"),
        None,
        None,
    );
    let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
    assert!(
        message.starts_with("invalid options: invalid utf-8"),
        "{message}"
    );
    let result = call(
        htm_convert_url,
        Some(b"https://example.com/"),
        None,
        Some(b"\xfe"),
        None,
    );
    let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
    assert!(
        message.starts_with("invalid fallback options: invalid utf-8"),
        "{message}"
    );
}

#[test]
fn a_value_of_the_wrong_type_or_range_is_named_with_what_is_accepted() {
    for (options, fallback, message) in [
        (
            r#"{"max_depth":-1}"#,
            "{}",
            "invalid max_depth \"-1\": expected an integer from 1 to 1024",
        ),
        (
            r#"{"max_depth":5.5}"#,
            "{}",
            "invalid max_depth \"5.5\": expected an integer from 1 to 1024",
        ),
        (
            r#"{"max_depth":"5"}"#,
            "{}",
            "invalid max_depth \"5\": expected an integer from 1 to 1024",
        ),
        (
            r#"{"http_status":70000}"#,
            "{}",
            "invalid http_status \"70000\": expected an HTTP status code from 100 to 599",
        ),
        (
            r#"{"max_tokens":-1}"#,
            "{}",
            "invalid max_tokens \"-1\": expected an integer of at least 1",
        ),
        (
            r#"{"max_tokens":1180591620717411303424}"#,
            "{}",
            "invalid max_tokens \"1180591620717411303424\": expected an integer of at least 1",
        ),
        (
            r#"{"max_input_bytes":-5}"#,
            "{}",
            "invalid max_input_bytes \"-5\": expected an integer from 1 to 1073741824",
        ),
        (
            r#"{"mode":5}"#,
            "{}",
            "invalid mode \"5\": expected llm or full",
        ),
        (
            r#"{"links":"none"}"#,
            "{}",
            "invalid links \"none\": expected keep, clean or text",
        ),
        (
            r#"{"images":true}"#,
            "{}",
            "invalid images \"true\": expected keep, with_alt, alt or drop",
        ),
        (
            r#"{"metadata_header":"yes"}"#,
            "{}",
            "invalid metadata_header \"yes\": expected true or false",
        ),
        (
            r#"{"charset":7}"#,
            "{}",
            "invalid charset \"7\": expected a WHATWG encoding label, such as utf-8 or windows-1252",
        ),
        // A URL is never shown: it may hold a password.
        (
            r#"{"url":["https://user:secret@example.com/"]}"#,
            "{}",
            "invalid url: expected an absolute http or https URL",
        ),
        (
            r#"{"url":"https://user:secret@example.com/\ud800"}"#,
            "{}",
            "invalid url: expected an absolute http or https URL",
        ),
        // A long value is shortened.
        (
            &format!(r#"{{"charset":[{}0]}}"#, "0,".repeat(100)),
            "{}",
            &format!(
                "invalid charset \"[{}0…\": expected a WHATWG encoding label, such as utf-8 or windows-1252",
                "0,".repeat(31)
            ),
        ),
        (
            r#"{"mode":"full","max_depth":2,"max_tokens":-1}"#,
            "{}",
            "invalid max_tokens \"-1\": expected an integer of at least 1",
        ),
        (
            "{}",
            r#"{"max_requests":-1}"#,
            "invalid max_requests \"-1\": expected a number of requests from 1 to 3",
        ),
        (
            "{}",
            r#"{"js_render":"yes"}"#,
            "invalid js_render \"yes\": expected true or false",
        ),
        (
            "{}",
            r#"{"location":1}"#,
            "invalid location \"1\": expected a two-letter country code such as DE",
        ),
    ] {
        let result = text("<p>", options, fallback);
        let shown = failed(&result, HTM_INVALID_OPTION, "invalid_option");
        assert_eq!(shown, *message, "{options} {fallback}");
    }
}

#[test]
fn what_a_wrong_value_is_told_to_be_matches_the_cores_checks() {
    // Values each type holds that the core refuses: its message ends as this crate's does.
    for (options, fallback, name) in [
        (r#"{"http_status":0}"#, "{}", "http_status"),
        (r#"{"max_input_bytes":0}"#, "{}", "max_input_bytes"),
        (r#"{"max_depth":0}"#, "{}", "max_depth"),
        (r#"{"max_tokens":0}"#, "{}", "max_tokens"),
        (r#"{"url":"x"}"#, "{}", "url"),
        (r#"{"charset":"nope"}"#, "{}", "charset"),
        ("{}", r#"{"max_requests":0}"#, "max_requests"),
        ("{}", r#"{"location":"Germany"}"#, "location"),
    ] {
        let (_, accepted) = crate::settings::OPTIONS_ACCEPTED
            .iter()
            .chain(&crate::settings::FALLBACK_ACCEPTED)
            .find(|(option, _)| *option == name)
            .unwrap();
        let result = text("<p>", options, fallback);
        let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
        assert!(
            message.ends_with(&format!(": expected {accepted}")),
            "{name}: {message}"
        );
    }
}

#[test]
fn invalid_settings_are_invalid_options() {
    for (options, fallback, start) in [
        ("{", "{}", "invalid options: "),
        (
            r#"{"mode":"short"}"#,
            "{}",
            "invalid mode \"short\": expected llm or full",
        ),
        (
            r#"{"colour":"red"}"#,
            "{}",
            "invalid options: unknown field `colour`",
        ),
        (
            "{}",
            r#"{"key":"k"}"#,
            "invalid fallback options: unknown field `key`",
        ),
        (
            "{}",
            r#"{"refetch":1}"#,
            "invalid refetch \"1\": expected true or false",
        ),
        (
            "{}",
            r#"{"names":{"switch":"","url":"URL"}}"#,
            "invalid fallback options: invalid names.switch \"\": expected 1 to 64 bytes without control characters",
        ),
        (
            "{}",
            r#"{"names":{"switch":"Refetch: true","url":"U\tRL"}}"#,
            "invalid fallback options: invalid names.url \"U\\tRL\"",
        ),
        (
            "{}",
            r#"{"names":{"switch":"Refetch: true","url":"URL","flag":"x"}}"#,
            "invalid fallback options: unknown field `flag`",
        ),
        (
            "{}",
            r#"{"names":{"switch":"Refetch: true","url":"URL","flag":1}}"#,
            "invalid fallback options: unknown field `flag`",
        ),
        (
            "{}",
            r#"{"names":{"switch":"Refetch: true"}}"#,
            "invalid fallback options: missing field `url`",
        ),
    ] {
        for function in [htm_convert as Convert, htm_convert_bytes, htm_convert_url] {
            let result = call(
                function,
                Some(b"https://example.com/"),
                Some(options.as_bytes()),
                Some(fallback.as_bytes()),
                Some(b"ffi-test-key"),
            );
            let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
            assert!(
                message.starts_with(start),
                "{options} {fallback}: {message}"
            );
        }
    }
    let long = format!(
        r#"{{"names":{{"switch":"{}","url":"url"}}}}"#,
        "s".repeat(65)
    );
    let result = text("<p>", "{}", &long);
    let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
    assert!(message.contains("invalid names.switch"), "{message}");
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn the_conversions_errors_have_their_statuses() {
    let result = text("<p>", "{}", r#"{"max_requests":4}"#);
    let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
    assert!(
        message.starts_with("invalid max_requests \"4\""),
        "{message}"
    );
    let result = text("<p>long enough</p>", r#"{"max_input_bytes":1}"#, "{}");
    failed(&result, HTM_INPUT_TOO_LARGE, "input_too_large");
    let result = text("%PDF-1.4 not a page", "{}", "{}");
    let message = failed(&result, HTM_BINARY_INPUT, "binary_input");
    assert!(message.contains("pass the page's raw HTML"), "{message}");
    let result = call(
        htm_convert_url,
        Some(b"ftp://example.com/"),
        None,
        None,
        Some(b"ffi-test-key"),
    );
    let message = failed(&result, HTM_INVALID_URL, "invalid_url");
    assert!(
        message.starts_with("cannot fetch \"ftp://example.com/\""),
        "{message}"
    );
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn a_key_that_cannot_be_sent_is_refused_and_never_shown() {
    let refetch = br#"{"refetch":true}"#;
    let options = br#"{"url":"https://example.com/"}"#;
    for key in [&b"two words"[..], b"caf\xe9-key", b"", b"tab\tkey"] {
        let result = call(
            htm_convert,
            Some(CHALLENGE.as_bytes()),
            Some(options),
            Some(refetch),
            Some(key),
        );
        let message = failed(&result, HTM_INVALID_OPTION, "invalid_option");
        assert!(
            message.starts_with("invalid oxylabs_api_key \"***\""),
            "{message}"
        );
        assert!(
            !message.contains("words") && !message.contains("key\""),
            "{message}"
        );
    }
    // Without refetching, the key is never read.
    let result = call(
        htm_convert,
        Some(CHALLENGE.as_bytes()),
        Some(options),
        None,
        Some(b"two words"),
    );
    assert_eq!(result.status(), HTM_OK);
}

#[test]
fn every_documented_code_has_its_status() {
    for (code, value) in [
        ("invalid_option", HTM_INVALID_OPTION),
        ("input_too_large", HTM_INPUT_TOO_LARGE),
        ("invalid_url", HTM_INVALID_URL),
        ("oxylabs_api_error", HTM_OXYLABS_API_ERROR),
        ("oxylabs_timeout", HTM_OXYLABS_TIMEOUT),
        ("network_error", HTM_NETWORK_ERROR),
        ("fallback_not_configured", HTM_FALLBACK_NOT_CONFIGURED),
        ("request_limit_reached", HTM_REQUEST_LIMIT_REACHED),
        ("internal_error", HTM_INTERNAL_ERROR),
        ("invalid_argument", HTM_INVALID_ARGUMENT),
        ("binary_input", HTM_BINARY_INPUT),
    ] {
        assert_eq!(status(code), value, "{code}");
    }
    assert_eq!(status("a_code_from_a_newer_core"), HTM_INTERNAL_ERROR);
    let codes = [
        Error::NotConfigured.code(),
        Error::Timeout { seconds: 1 }.code(),
        Error::Network {
            cause: String::new(),
        }
        .code(),
        Error::RequestLimit {
            limit: String::new(),
        }
        .code(),
    ];
    assert_eq!(
        codes.map(status),
        [
            HTM_FALLBACK_NOT_CONFIGURED,
            HTM_OXYLABS_TIMEOUT,
            HTM_NETWORK_ERROR,
            HTM_REQUEST_LIMIT_REACHED
        ]
    );
}

#[test]
fn a_panic_becomes_an_internal_error() {
    for (function, fallback) in [
        (htm_convert as Convert, None),
        (htm_convert_bytes, None),
        (htm_convert, Some(&br#"{"refetch":true}"#[..])),
        (htm_convert_bytes, Some(&br#"{"refetch":true}"#[..])),
        (htm_convert_url, None),
    ] {
        let result = call(function, Some(PANIC.as_bytes()), None, fallback, None);
        let message = failed(&result, HTM_INTERNAL_ERROR, "internal_error");
        assert_eq!(message, PANICKED);
    }
    assert_eq!(guard(|| -> i32 { panic!("in an accessor") }), None);
    assert_eq!(guard(|| 7), Some(7));
}

#[test]
#[cfg_attr(
    miri,
    ignore = "the second payload is leaked by design, which Miri reports"
)]
fn a_payload_that_panics_when_dropped_does_not_abort() {
    for (function, fallback) in [
        (htm_convert as Convert, None),
        (htm_convert_bytes, None),
        (htm_convert, Some(&br#"{"refetch":true}"#[..])),
        (htm_convert_url, None),
    ] {
        let result = call(function, Some(PANIC_TWICE.as_bytes()), None, fallback, None);
        let message = failed(&result, HTM_INTERNAL_ERROR, "internal_error");
        assert_eq!(message, PANICKED);
    }
    assert_eq!(guard(|| panic::panic_any(PanicsWhenDropped)), None::<()>);
}

#[test]
fn null_results_and_lengths_are_handled() {
    assert_eq!(read(ptr::null(), htm_result_json), None);
    assert_eq!(read(ptr::null(), htm_result_error_code), None);
    assert_eq!(read(ptr::null(), htm_result_error_message), None);
    // SAFETY: NULL is allowed for every result argument and `out_len`.
    unsafe {
        assert_eq!(htm_result_status(ptr::null()), HTM_INVALID_ARGUMENT);
        assert!(htm_result_view(ptr::null()).is_null());
        assert_eq!(htm_result_http_status(ptr::null()), 0);
        htm_result_free(ptr::null_mut());
    }
    // A result's texts with a NULL `out_len`: NULL, on success and on failure.
    let failed = text("<p>", "{", "{}");
    let converted = call(htm_convert, None, None, None, None);
    assert_eq!(converted.status(), HTM_OK);
    // SAFETY: both results are live, and NULL is allowed for `out_len`.
    unsafe {
        for result in [&failed, &converted] {
            assert!(htm_result_json(result.0, ptr::null_mut()).is_null());
            assert!(htm_result_error_code(result.0, ptr::null_mut()).is_null());
            assert!(htm_result_error_message(result.0, ptr::null_mut()).is_null());
        }
    }
}

#[test]
fn the_helpers_read_and_write_the_callers_memory() {
    let text = *b"abc";
    // SAFETY: each pointer is NULL, or valid for the length given.
    unsafe {
        assert_eq!(raw::bytes(text.as_ptr(), 3), Some(&b"abc"[..]));
        assert_eq!(raw::bytes(ptr::null(), 0), Some(&b""[..]));
        assert_eq!(raw::bytes(text.as_ptr(), 0), Some(&b""[..]));
        assert_eq!(raw::bytes(ptr::null(), 1), None);
        assert_eq!(raw::bytes(text.as_ptr(), usize::MAX), None);
        let mut len = 9;
        assert_eq!(raw::out_str(Some("xy"), &raw mut len), "xy".as_ptr());
        assert_eq!(len, 2);
        assert!(raw::out_str(None, &raw mut len).is_null());
        assert_eq!(len, 0);
        assert!(raw::out_str(Some("xy"), ptr::null_mut()).is_null());
        // The length is written, never read: the caller's size_t may be uninitialized.
        let mut unset = std::mem::MaybeUninit::<usize>::uninit();
        assert_eq!(
            raw::out_str(Some("xyz"), unset.as_mut_ptr()),
            "xyz".as_ptr()
        );
        assert_eq!(unset.assume_init(), 3);
        assert!(raw::result(ptr::null()).is_none());
        raw::free(ptr::null_mut());
        let result = Box::into_raw(HtmResult::failed("internal_error", "m".into()));
        assert_eq!(
            raw::result(result).map(HtmResult::status),
            Some(HTM_INTERNAL_ERROR)
        );
        raw::free(result);
    }
}

#[test]
fn many_threads_read_one_result() {
    let result = text("<p>", "{", "{}");
    // SAFETY: the result lives until `result` is dropped, after every thread has ended.
    let shared: &HtmResult = unsafe { &*result.0 };
    std::thread::scope(|scope| {
        for _ in 0..64 {
            scope.spawn(move || {
                let result = ptr::from_ref(shared);
                for _ in 0..10 {
                    // SAFETY: the result is live.
                    assert_eq!(unsafe { htm_result_status(result) }, HTM_INVALID_OPTION);
                    assert_eq!(
                        read(result, htm_result_error_code).as_deref(),
                        Some("invalid_option")
                    );
                    let message = read(result, htm_result_error_message).unwrap();
                    assert!(message.starts_with("invalid options: "), "{message}");
                }
            });
        }
    });
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn many_threads_convert_at_once() {
    std::thread::scope(|scope| {
        for thread in 0..64 {
            scope.spawn(move || {
                let html = format!("<h1>Thread {thread}</h1>");
                let result = text(&html, r#"{"mode":"full"}"#, "{}");
                assert_eq!(result.markdown(), format!("# Thread {thread}\n"));
            });
        }
    });
}

#[test]
#[cfg_attr(miri, ignore = "converts")]
fn non_fetching_conversions_run_on_the_calling_thread_and_fetches_use_own_stack() {
    for (tag, function, fallback) in [
        ("text_none", htm_convert as Convert, None),
        ("text_empty", htm_convert, Some(&b"{}"[..])),
        (
            "text_false",
            htm_convert,
            Some(&br#"{"refetch":false}"#[..]),
        ),
        ("bytes_none", htm_convert_bytes, None),
        (
            "bytes_false",
            htm_convert_bytes,
            Some(&br#"{"refetch":false}"#[..]),
        ),
    ] {
        let (result, on_caller) = call_and_check_thread(function, tag, None, fallback);
        assert_eq!(result.status(), HTM_OK, "{tag}: {}", result.message());
        assert!(on_caller, "{tag} should run on the calling thread");
    }
    for (tag, function, fallback) in [
        (
            "text_refetch",
            htm_convert as Convert,
            Some(&br#"{"refetch":true}"#[..]),
        ),
        (
            "bytes_refetch",
            htm_convert_bytes,
            Some(&br#"{"refetch":true}"#[..]),
        ),
        ("url_none", htm_convert_url, None),
        (
            "url_false",
            htm_convert_url,
            Some(&br#"{"refetch":false}"#[..]),
        ),
    ] {
        let (_result, on_caller) = call_and_check_thread(function, tag, None, fallback);
        assert!(!on_caller, "{tag} should run on a library-owned thread");
    }
}

/// The stack size to ask for so that the code a new thread runs gets `usable` bytes. On Windows,
/// Rust's standard library keeps part of each thread's stack back for its stack overflow
/// message (`SetThreadStackGuarantee`), which a C caller's thread does not lose, so that part is
/// added. Windows also reserves stacks in 64 KiB steps, which makes the check coarser there.
#[cfg(windows)]
fn stack_for(usable: usize) -> usize {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadStackGuarantee(size: *mut u32) -> i32;
    }
    let kept = std::thread::spawn(|| {
        let mut size = 0;
        // SAFETY: `size` is valid for a read and a write; 0 asks for the current guarantee
        // without changing it.
        assert_ne!(unsafe { SetThreadStackGuarantee(&raw mut size) }, 0);
        size
    })
    .join()
    .unwrap();
    usable + usize::try_from(kept).unwrap()
}

/// The stack size to ask for so that the code a new thread runs gets `usable` bytes.
#[cfg(not(windows))]
fn stack_for(usable: usize) -> usize {
    usable
}

/// The inputs that need the most stack (see the header's "Stack" line): nesting at the depth
/// limit and far beyond, deep lists, nested complex tables, long inline runs, deeply nested
/// JSON-LD and adversarial settings JSON, in both modes, with and without the metadata header.
/// Runs on a thread that leaves the conversion exactly the 64 KiB of stack `include/htm.h`
/// promises.
#[test]
#[cfg_attr(miri, ignore = "converts")]
fn the_worst_case_inputs_convert_on_a_64_kib_stack() {
    // Build all inputs on the caller's thread so the 64 KiB thread spends its stack only on
    // `htm_convert` / `htm_convert_bytes`.
    let opens = [
        "<details><summary>s</summary>",
        "<ul><li>",
        "<ol><li>",
        "<dl><dt>t</dt><dd>",
        "<blockquote>",
        "<table><tr><td>",
        "<table><caption>c</caption><thead><tr><th colspan=\"2\" rowspan=\"2\">h</th></tr></thead><tbody><tr><td>",
        "<div>",
        "<b>",
    ];
    let mut cases: Vec<(String, String, &'static str)> = Vec::new();
    for open in opens {
        for depth in [1024, 20_000] {
            if open.contains("colspan") && depth > 1024 {
                continue;
            }
            let html = format!(
                "<!DOCTYPE html><html><head><title>t</title></head><body>{}deep <a href=\"/x\">text</a></body></html>",
                open.repeat(depth)
            );
            cases.push((format!("{open} {depth}"), html, "deep"));
        }
    }
    // Long inline run and delimiter stress case.
    cases.push((
        "long inline run".to_owned(),
        format!(
            "<!DOCTYPE html><html><body><p>{}deep</p></body></html>",
            "<b>a</b><i>b</i><code>c</code><a href=\"/u\">d</a> ".repeat(5_000)
        ),
        "deep",
    ));
    // 64-level nested JSON-LD object (at the core's JSON-LD depth cap) — in unoptimized dev
    // builds `serde_json::Value` uses ~59 KiB, whereas optimized builds use ~28 KiB.
    let deep_jsonld = format!(
        "<!DOCTYPE html><html><head><title>t</title><script type=\"application/ld+json\">{}1{}</script></head><body><p>deep</p></body></html>",
        "{\"a\":".repeat(64),
        "}".repeat(64),
    );
    if !cfg!(debug_assertions) {
        cases.push(("json-ld depth 64".to_owned(), deep_jsonld.clone(), "deep"));
    }
    let adv_fallback = format!(
        r#"{{"names":{{"switch":{}1{},"url":"u"}}}}"#,
        "{\"a\":".repeat(128),
        "}".repeat(128),
    );
    let adv_options = format!(r#"{{"mode":{}1{}}}"#, "[".repeat(128), "]".repeat(128),);
    let options_list = [
        r#"{"mode":"full","max_depth":1024,"metadata_header":true}"#,
        r#"{"mode":"full","max_depth":1024,"metadata_header":false}"#,
        r#"{"mode":"llm","max_depth":1024,"metadata_header":true}"#,
        r#"{"mode":"llm","max_depth":1024,"metadata_header":false}"#,
    ];

    // `htm_convert_bytes` adds charset detection and decoding; unoptimized, its frames need
    // more than 64 KiB on some targets (Linux x86_64 in CI), so the bytes entry point runs
    // here only in optimized builds, the stack the header's promise is about.
    let functions: &[Convert] = if cfg!(debug_assertions) {
        &[htm_convert]
    } else {
        &[htm_convert, htm_convert_bytes]
    };

    std::thread::Builder::new()
        .stack_size(stack_for(64 * 1024))
        .spawn(move || {
            for (label, html, needle) in &cases {
                for &function in functions {
                    for options in options_list {
                        let result = call(
                            function,
                            Some(html.as_bytes()),
                            Some(options.as_bytes()),
                            Some(b"{}"),
                            None,
                        );
                        assert_eq!(result.status(), HTM_OK, "{label} {options}");
                        let json = result.json().unwrap();
                        assert!(json.contains(needle), "{label} {options}");
                    }
                }
            }
            // Adversarial deeply nested options / fallback JSON stay bounded too.
            let bad_fb = text("<p>x</p>", "{}", &adv_fallback);
            assert_eq!(bad_fb.status(), HTM_INVALID_OPTION);
            let bad_opt = text("<p>x</p>", &adv_options, "{}");
            assert_eq!(bad_opt.status(), HTM_INVALID_OPTION);
        })
        .unwrap()
        .join()
        .unwrap();

    // 64-level JSON-LD with a non-ASCII tail, through both entry points, also on musl's 128 KiB
    // default thread stack: the only check of it in debug builds, where unoptimized
    // `serde_json` needs more than 64 KiB.
    let mut sjis = deep_jsonld.into_bytes();
    sjis.extend_from_slice(&[0x82, 0xa0, 0x82, 0xa2]);
    std::thread::Builder::new()
        .stack_size(stack_for(128 * 1024))
        .spawn(move || {
            for function in [htm_convert as Convert, htm_convert_bytes] {
                for options in options_list {
                    let result = call(
                        function,
                        Some(&sjis),
                        Some(options.as_bytes()),
                        Some(b"{}"),
                        None,
                    );
                    assert_eq!(result.status(), HTM_OK, "{options}: {}", result.message());
                    assert!(result.json().unwrap().contains("deep"));
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn unpinned_entry_points_match_c_entry_points() {
    assert_eq!(unpinned::abi_version(), 2);

    let c_text = text("<p>Hi</p>", "{}", "{}");
    let u_text = Owned(unpinned::convert(b"<p>Hi</p>", b"{}", b"{}", None));
    assert_eq!(u_text.status(), HTM_OK);
    assert_eq!(u_text.json(), c_text.json());

    let c_bytes = call(htm_convert_bytes, Some(b"<p>Hi</p>"), None, None, None);
    let u_bytes = Owned(unpinned::convert_bytes(b"<p>Hi</p>", b"", b"", None));
    assert_eq!(u_bytes.status(), HTM_OK);
    assert_eq!(u_bytes.json(), c_bytes.json());

    let c_url = call(
        htm_convert_url,
        Some(b"https://example.com/\xe9"),
        None,
        None,
        Some(b"ffi-test-key"),
    );
    let u_url = Owned(unpinned::convert_url(
        b"https://example.com/\xe9",
        b"",
        b"",
        Some(b"ffi-test-key"),
    ));
    assert_eq!(u_url.status(), HTM_INVALID_URL);
    assert_eq!(u_url.message(), c_url.message());
}
