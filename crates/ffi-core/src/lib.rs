//! Shared Rust implementation of the converter's C (`libhtm`) and JNI (`htmjni`) interfaces.
//!
//! Options and fallback settings cross as canonical JSON; successful results are read natively
//! through [`htm_result_view`], and [`htm_result_json`] builds and caches the canonical result
//! JSON on demand. The C shared and static libraries (`crates/ffi`) re-export these functions
//! under `#[unsafe(no_mangle)]` and pin the DLL on Windows.
//!
//! Every function catches panics, so none crosses the interface. The state shared between calls
//! is the core's last Oxylabs client and the message names callers gave (see `settings`), each
//! behind a lock. Non-fetching conversions run on the calling thread; calls that may reach the
//! network run on a library-owned thread with its own 2 MiB stack.

use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;

use html_to_markdown_converter::Conversion;
use html_to_markdown_converter::fetch::Error;

use settings::Input;
use view::Converted;

pub use view::{HtmProperty, HtmReason, HtmStr, HtmView, HtmWarning};

mod raw;
mod settings;
#[cfg(test)]
mod tests;
mod view;

/// Success.
pub const HTM_OK: i32 = 0;
/// `invalid_option`: an option, fallback setting or key is invalid.
pub const HTM_INVALID_OPTION: i32 = 1;
/// `input_too_large`: input over `max_input_bytes`.
pub const HTM_INPUT_TOO_LARGE: i32 = 2;
/// `invalid_url`: a URL refused before any request.
pub const HTM_INVALID_URL: i32 = 3;
/// `oxylabs_api_error`: the Web API answered with an error.
pub const HTM_OXYLABS_API_ERROR: i32 = 4;
/// `oxylabs_timeout`: the Web API did not answer in time.
pub const HTM_OXYLABS_TIMEOUT: i32 = 5;
/// `network_error`: the Web API could not be reached.
pub const HTM_NETWORK_ERROR: i32 = 6;
/// `fallback_not_configured`: no key is set.
pub const HTM_FALLBACK_NOT_CONFIGURED: i32 = 7;
/// `request_limit_reached`: the process's limit of requests was reached.
pub const HTM_REQUEST_LIMIT_REACHED: i32 = 8;
/// `internal_error`: a bug.
pub const HTM_INTERNAL_ERROR: i32 = 9;
/// `invalid_argument`: a misuse of the interface.
pub const HTM_INVALID_ARGUMENT: i32 = 10;
/// `binary_input`: the input is binary data, not HTML; nothing was converted.
pub const HTM_BINARY_INPUT: i32 = 11;

/// The version of the interface `crates/ffi/include/htm.h` describes.
const ABI_VERSION: u32 = 2;

/// The message of a panic, as in the other languages.
const PANICKED: &str = "the conversion failed unexpectedly; please report this bug";

/// The result of one conversion, `htm_result` in C: a converted result (exposed via
/// [`htm_result_view`] and on-demand [`htm_result_json`]), or an error. Any number of threads
/// may read it at once.
#[derive(Debug)]
pub struct HtmResult(Outcome);

#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "HtmResult is always heap-allocated once via Box; keeping Converted inline avoids a second allocation on every successful conversion"
)]
enum Outcome {
    Converted(Converted),
    Failed {
        code: &'static str,
        message: String,
        http_status: i32,
    },
}

impl HtmResult {
    fn failed(code: &'static str, message: String) -> Box<HtmResult> {
        Box::new(HtmResult(Outcome::Failed {
            code,
            message,
            http_status: 0,
        }))
    }

    /// The result of a finished conversion: allocated once on the heap, with its [`HtmView`]
    /// initialized in place before returning.
    fn of(outcome: Result<Conversion, Error>) -> Box<HtmResult> {
        match outcome {
            Ok(conversion) => {
                let mut boxed =
                    Box::new(HtmResult(Outcome::Converted(Converted::uninit(conversion))));
                if let Outcome::Converted(converted) = &mut boxed.0 {
                    converted.init_view();
                }
                boxed
            }
            Err(error) => Box::new(HtmResult(Outcome::Failed {
                code: error.code(),
                message: error.to_string(),
                http_status: error.status().map_or(0, i32::from),
            })),
        }
    }

    fn status(&self) -> i32 {
        match &self.0 {
            Outcome::Converted(_) => HTM_OK,
            Outcome::Failed { code, .. } => status(code),
        }
    }
}

/// The status of an error code; an unknown code is an internal error.
fn status(code: &str) -> i32 {
    match code {
        "invalid_option" => HTM_INVALID_OPTION,
        "input_too_large" => HTM_INPUT_TOO_LARGE,
        "invalid_url" => HTM_INVALID_URL,
        "oxylabs_api_error" => HTM_OXYLABS_API_ERROR,
        "oxylabs_timeout" => HTM_OXYLABS_TIMEOUT,
        "network_error" => HTM_NETWORK_ERROR,
        "fallback_not_configured" => HTM_FALLBACK_NOT_CONFIGURED,
        "request_limit_reached" => HTM_REQUEST_LIMIT_REACHED,
        "invalid_argument" => HTM_INVALID_ARGUMENT,
        "binary_input" => HTM_BINARY_INPUT,
        _ => HTM_INTERNAL_ERROR,
    }
}

/// `work`'s value, or `None` if it panicked.
fn guard<T>(work: impl FnOnce() -> T) -> Option<T> {
    match panic::catch_unwind(AssertUnwindSafe(work)) {
        Ok(value) => Some(value),
        Err(payload) => {
            discard(payload);
            None
        }
    }
}

/// Drops a panic's payload. Dropping it may panic too, which outside `catch_unwind` would abort
/// the process; that second payload is leaked. The JNI library's own guard uses it too.
pub fn discard(payload: Box<dyn Any + Send>) {
    if let Err(again) = panic::catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        std::mem::forget(again);
    }
}

/// What a conversion starts from.
#[derive(Clone, Copy)]
enum Source {
    Text,
    Bytes,
    Url,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Source::Text | Source::Bytes => "html",
            Source::Url => "url",
        }
    }
}

/// A caller's (pointer, length) pair.
type Buffer = (*const u8, usize);

/// The stack of the library-owned thread used when a call may reach the network. Converting
/// stays well under 64 KiB on the calling thread, but a request through the Oxylabs Web API
/// needed about 62 KiB before its TLS handshake had even finished (with the system's certificate
/// verifier), and name resolution and verification differ between systems: too close to the
/// 128 KiB a thread of a musl program gets, so fetching calls run on a thread of their own.
/// 2 MiB is the stack of any thread Rust starts.
const STACK: usize = 2 * 1024 * 1024;

/// What a conversion reads: the input, the options and fallback settings, and the key (`None`
/// for NULL).
type Read<'a> = (&'a [u8], &'a [u8], &'a [u8], Option<&'a [u8]>);

/// Runs one conversion and hands its result to the caller.
///
/// # Safety
///
/// Each buffer is NULL with a length of 0, or points to that many readable bytes that do not
/// change during the call.
unsafe fn entry(
    source: Source,
    input: Buffer,
    options: Buffer,
    fallback: Buffer,
    key: Buffer,
) -> *mut HtmResult {
    let result = guard(|| {
        // SAFETY: the caller keeps this function's contract, and the buffers are read only
        // within the call.
        match unsafe { read(source, input, options, fallback, key) } {
            Ok(read) => converted(source, read),
            Err(misuse) => misuse,
        }
    })
    .unwrap_or_else(panicked);
    Box::into_raw(result)
}

/// Runs one conversion from Rust slices without pinning the enclosing DLL on Windows.
fn entry_slices(source: Source, read: Read<'_>) -> *mut HtmResult {
    let result = guard(|| converted(source, read)).unwrap_or_else(panicked);
    Box::into_raw(result)
}

/// Rust-only entry points taking slices directly. Used by `htmjni`, whose DLL must remain
/// unloadable when a Java class loader is collected.
pub mod unpinned {
    use super::{ABI_VERSION, HtmResult, Source, entry_slices, guard};

    /// The version of the interface: 2.
    #[must_use]
    pub fn abi_version() -> u32 {
        guard(|| ABI_VERSION).unwrap_or(ABI_VERSION)
    }

    /// Converts HTML text without pinning the library on Windows.
    #[must_use]
    pub fn convert(
        html: &[u8],
        options_json: &[u8],
        fallback_json: &[u8],
        api_key: Option<&[u8]>,
    ) -> *mut HtmResult {
        entry_slices(Source::Text, (html, options_json, fallback_json, api_key))
    }

    /// Converts HTML bytes in any encoding without pinning the library on Windows.
    #[must_use]
    pub fn convert_bytes(
        html: &[u8],
        options_json: &[u8],
        fallback_json: &[u8],
        api_key: Option<&[u8]>,
    ) -> *mut HtmResult {
        entry_slices(Source::Bytes, (html, options_json, fallback_json, api_key))
    }

    /// Fetches a URL through the Oxylabs Web API and converts it without pinning the library on
    /// Windows.
    #[must_use]
    pub fn convert_url(
        url: &[u8],
        options_json: &[u8],
        fallback_json: &[u8],
        api_key: Option<&[u8]>,
    ) -> *mut HtmResult {
        entry_slices(Source::Url, (url, options_json, fallback_json, api_key))
    }
}

/// The caller's buffers, or the misuse of one.
///
/// # Safety
///
/// As [`entry`], for as long as the slices live.
unsafe fn read<'a>(
    source: Source,
    input: Buffer,
    options: Buffer,
    fallback: Buffer,
    key: Buffer,
) -> Result<Read<'a>, Box<HtmResult>> {
    let read = |name: &str, (ptr, len): Buffer| {
        // SAFETY: the caller keeps `entry`'s contract for every buffer.
        unsafe { raw::bytes(ptr, len) }.ok_or_else(|| {
            HtmResult::failed(
                "invalid_argument",
                if ptr.is_null() {
                    format!("{name} is NULL with a length of {len}; NULL needs a length of 0")
                } else {
                    format!("{name} has a length of {len}, more than any buffer can hold")
                },
            )
        })
    };
    let key = match key {
        (key, 0) if key.is_null() => None,
        key => Some(read("api_key", key)?),
    };
    Ok((
        read(source.name(), input)?,
        read("options_json", options)?,
        read("fallback_json", fallback)?,
        key,
    ))
}

/// `work`'s result, from a thread of its own with a [`STACK`] large enough for it.
fn on_own_stack(work: impl FnOnce() -> Box<HtmResult> + Send) -> Box<HtmResult> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new()
            .name("htm".to_owned())
            .stack_size(STACK)
            .spawn_scoped(scope, || guard(work));
        match thread.map(std::thread::ScopedJoinHandle::join) {
            Ok(Ok(Some(result))) => result,
            Ok(Ok(None)) => panicked(),
            Ok(Err(payload)) => {
                discard(payload);
                panicked()
            }
            Err(error) => HtmResult::failed(
                "internal_error",
                format!("the conversion's thread could not be started: {error}"),
            ),
        }
    })
}

fn panicked() -> Box<HtmResult> {
    HtmResult::failed("internal_error", PANICKED.to_owned())
}

/// The result of one conversion. Options and fallback settings are parsed on the calling thread
/// first so non-fetching calls stay on it; calls that may reach the network run on a 2 MiB
/// thread of their own.
fn converted(source: Source, (input, options, fallback, key): Read<'_>) -> Box<HtmResult> {
    let (options, fallback) = match (json("options", options), json("fallback options", fallback)) {
        (Ok(options), Ok(fallback)) => (options, fallback),
        (Err(error), _) | (_, Err(error)) => return error,
    };
    let (options, fallback) = match settings::settings(options, fallback) {
        Ok(settings) => settings,
        Err(message) => return HtmResult::failed("invalid_option", message),
    };
    if matches!(source, Source::Url) || fallback.refetch() {
        on_own_stack(move || convert_parsed(source, input, &options, &fallback, key))
    } else {
        convert_parsed(source, input, &options, &fallback, key)
    }
}

/// Runs the conversion after `options` and `fallback` have been parsed.
fn convert_parsed(
    source: Source,
    input: &[u8],
    options: &html_to_markdown_converter::Options,
    fallback: &settings::Fallback,
    key: Option<&[u8]>,
) -> Box<HtmResult> {
    #[cfg(test)]
    tests::record_thread(input);
    #[cfg(test)]
    tests::panic_on_request(input);
    // A key that is not UTF-8 or not printable is refused as an invalid option, never shown.
    let key = key.map(String::from_utf8_lossy);
    HtmResult::of(match source {
        Source::Url => settings::convert_url(input, options, fallback, key.as_deref()),
        Source::Text | Source::Bytes => {
            // The fetch options first, as in every language, refetching or not.
            if let Err(error) = settings::check(fallback) {
                return HtmResult::of(Err(error));
            }
            // The limit counts the bytes given, checked before anything is copied (an invalid
            // byte would become three) and, as in the core, before a limit of 0 is refused.
            let (size, limit) = (input.len() as u64, options.max_input_bytes());
            if limit > 0 && size > limit {
                return HtmResult::of(Err(html_to_markdown_converter::Error::InputTooLarge {
                    size,
                    limit,
                }
                .into()));
            }
            // Text that is not UTF-8 is broken HTML, which is never an error: each invalid
            // sequence becomes U+FFFD, as in Rust's `String::from_utf8_lossy`.
            let input = match source {
                Source::Text => Input::Text(utf8_lossy(input)),
                _ => Input::Bytes(input),
            };
            settings::convert(&input, options, fallback, key.as_deref())
        }
    })
}

/// Validates `bytes` as UTF-8 with SIMD, falling back to `String::from_utf8_lossy` when invalid
/// so replacement output is identical.
fn utf8_lossy(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    match simdutf8::basic::from_utf8(bytes) {
        Ok(text) => std::borrow::Cow::Borrowed(text),
        Err(_) => String::from_utf8_lossy(bytes),
    }
}

/// Settings JSON as text: `{}` when empty; not UTF-8 is an invalid option.
fn json<'a>(what: &str, json: &'a [u8]) -> Result<&'a str, Box<HtmResult>> {
    match std::str::from_utf8(json) {
        Ok("") => Ok("{}"),
        Ok(json) => Ok(json),
        Err(error) => Err(HtmResult::failed(
            "invalid_option",
            format!("invalid {what}: {error}"),
        )),
    }
}

/// A text of a result for the caller, as `htm_result_json` and the error accessors return it.
///
/// # Safety
///
/// As the accessors' contract in the header.
unsafe fn text_of(
    result: *const HtmResult,
    out_len: *mut usize,
    pick: impl FnOnce(&Outcome) -> Option<&str>,
) -> *const u8 {
    guard(|| {
        // SAFETY: the caller passes a live result or NULL, and a valid `out_len` or NULL.
        unsafe {
            raw::out_str(
                raw::result(result).and_then(|result| pick(&result.0)),
                out_len,
            )
        }
    })
    .unwrap_or(ptr::null())
}

/// The version of the interface: 2.
pub extern "C" fn htm_abi_version() -> u32 {
    unpinned::abi_version()
}

/// Converts HTML text, as the header describes.
///
/// # Safety
///
/// Each (pointer, length) pair is NULL with a length of 0, or points to that many readable
/// bytes that do not change during the call.
pub unsafe extern "C" fn htm_convert(
    html: *const u8,
    html_len: usize,
    options_json: *const u8,
    options_len: usize,
    fallback_json: *const u8,
    fallback_len: usize,
    api_key: *const u8,
    api_key_len: usize,
) -> *mut HtmResult {
    // SAFETY: this function has the same contract as `entry`.
    unsafe {
        entry(
            Source::Text,
            (html, html_len),
            (options_json, options_len),
            (fallback_json, fallback_len),
            (api_key, api_key_len),
        )
    }
}

/// Converts HTML bytes in any encoding, as the header describes.
///
/// # Safety
///
/// As [`htm_convert`].
pub unsafe extern "C" fn htm_convert_bytes(
    html: *const u8,
    html_len: usize,
    options_json: *const u8,
    options_len: usize,
    fallback_json: *const u8,
    fallback_len: usize,
    api_key: *const u8,
    api_key_len: usize,
) -> *mut HtmResult {
    // SAFETY: this function has the same contract as `entry`.
    unsafe {
        entry(
            Source::Bytes,
            (html, html_len),
            (options_json, options_len),
            (fallback_json, fallback_len),
            (api_key, api_key_len),
        )
    }
}

/// Fetches a URL through the Oxylabs Web API and converts it, as the header describes.
///
/// # Safety
///
/// As [`htm_convert`].
pub unsafe extern "C" fn htm_convert_url(
    url: *const u8,
    url_len: usize,
    options_json: *const u8,
    options_len: usize,
    fallback_json: *const u8,
    fallback_len: usize,
    api_key: *const u8,
    api_key_len: usize,
) -> *mut HtmResult {
    // SAFETY: this function has the same contract as `entry`.
    unsafe {
        entry(
            Source::Url,
            (url, url_len),
            (options_json, options_len),
            (fallback_json, fallback_len),
            (api_key, api_key_len),
        )
    }
}

/// `HTM_OK` for a result, else the error's status; `HTM_INVALID_ARGUMENT` for NULL.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not freed during the call.
pub unsafe extern "C" fn htm_result_status(result: *const HtmResult) -> i32 {
    guard(|| {
        // SAFETY: the caller passes a live result or NULL.
        unsafe { raw::result(result) }.map_or(HTM_INVALID_ARGUMENT, HtmResult::status)
    })
    .unwrap_or(HTM_INTERNAL_ERROR)
}

/// The result of a successful conversion, read in place; NULL for an error or a NULL result.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not freed while the returned view is
/// used.
pub unsafe extern "C" fn htm_result_view(result: *const HtmResult) -> *const HtmView {
    guard(|| {
        // SAFETY: the caller passes a live result or NULL.
        match unsafe { raw::result(result) } {
            Some(HtmResult(Outcome::Converted(converted))) => converted.view_ptr(),
            _ => ptr::null(),
        }
    })
    .unwrap_or(ptr::null())
}

/// The result's canonical JSON, built on first request and cached; NULL for an error.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not freed while the returned text is
/// used; `out_len` is NULL or points to a writable `size_t`.
pub unsafe extern "C" fn htm_result_json(
    result: *const HtmResult,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: this function has the same contract as `text_of`.
    unsafe {
        text_of(result, out_len, |outcome| match outcome {
            Outcome::Converted(converted) => converted.json(),
            Outcome::Failed { .. } => None,
        })
    }
}

/// The error's stable code; NULL for a success.
///
/// # Safety
///
/// As [`htm_result_json`].
pub unsafe extern "C" fn htm_result_error_code(
    result: *const HtmResult,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: this function has the same contract as `text_of`.
    unsafe {
        text_of(result, out_len, |outcome| match outcome {
            Outcome::Failed { code, .. } => Some(code),
            Outcome::Converted(_) => None,
        })
    }
}

/// The error's message; NULL for a success.
///
/// # Safety
///
/// As [`htm_result_json`].
pub unsafe extern "C" fn htm_result_error_message(
    result: *const HtmResult,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: this function has the same contract as `text_of`.
    unsafe {
        text_of(result, out_len, |outcome| match outcome {
            Outcome::Failed { message, .. } => Some(message),
            Outcome::Converted(_) => None,
        })
    }
}

/// The HTTP status of an `oxylabs_api_error`; 0 for anything else.
///
/// # Safety
///
/// As [`htm_result_status`].
pub unsafe extern "C" fn htm_result_http_status(result: *const HtmResult) -> i32 {
    guard(|| {
        // SAFETY: the caller passes a live result or NULL.
        match unsafe { raw::result(result) } {
            Some(HtmResult(Outcome::Failed { http_status, .. })) => *http_status,
            _ => 0,
        }
    })
    .unwrap_or(0)
}

/// Frees a result; NULL is ignored.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not yet freed and that no other
/// thread uses.
pub unsafe extern "C" fn htm_result_free(result: *mut HtmResult) {
    // SAFETY: the caller hands over a live result or NULL.
    guard(|| unsafe { raw::free(result) });
}
