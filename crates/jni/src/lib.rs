//! The Java package's native library, `htmjni`: the C library's functions (`crates/ffi-core`,
//! see `crates/ffi/include/htm.h`) as the native methods of the Java class
//! `com.oxylabs.htmltomarkdown.Native`.
//!
//! Arguments and results are copied in before a call and out after it (byte arrays via
//! `GetByteArrayRegion`, and HTML strings directly into UTF-8 via `GetStringRegion`), so the C
//! library's contract holds: its buffers do not change during a call. A result crosses as a
//! handle (the result's address in a `long`) that Java frees exactly once; `read` copies all of
//! a successful result's fields out of its view in one call. No function here throws: Java
//! throws its own exceptions from the result. The only exception a function can leave pending is
//! the JVM's own, when it cannot allocate an array; it then returns NULL or 0.

use std::panic::{self, AssertUnwindSafe};
use std::{ptr, slice};

use htm_ffi_core as htm;
use htm_ffi_core::{HtmResult, HtmStr, HtmView};
use jni_sys::{
    JNI_FALSE, JNIEnv, jbyteArray, jclass, jint, jlong, jlongArray, jobjectArray, jsize, jstring,
};

/// `source` of `convert`: HTML text (UTF-8).
const SOURCE_TEXT: jint = 0;
/// `source` of `convert`: HTML bytes in any encoding.
const SOURCE_BYTES: jint = 1;
/// `source` of `convert`: a URL.
const SOURCE_URL: jint = 2;

/// `which` of `text`: the result's JSON.
const TEXT_JSON: jint = 0;
/// `which` of `text`: the error's code.
const TEXT_CODE: jint = 1;
/// `which` of `text`: the error's message.
const TEXT_MESSAGE: jint = 2;

/// Stack buffer size (in UTF-16 code units) for reading Java strings via `GetStringRegion`.
const STRING_CHUNK: usize = 4096;

/// `work`'s value, or `fallback` if it panicked: no panic may unwind into the JVM.
fn guard<T>(fallback: T, work: impl FnOnce() -> T) -> T {
    panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        htm::discard(payload);
        fallback
    })
}

// An address fits in a `long`: the casts below lose nothing.
const _: () = assert!(size_of::<usize>() == size_of::<jlong>());

/// A result's handle.
fn handle(result: *mut HtmResult) -> jlong {
    result.expose_provenance() as jlong
}

/// The result a handle names; NULL for 0.
fn result(handle: jlong) -> *mut HtmResult {
    ptr::with_exposed_provenance_mut(handle as usize)
}

/// A copy of a Java byte array; `Ok(None)` for null, `Err(())` on allocation or JNI error.
///
/// # Safety
///
/// `env` is the calling thread's JNI environment, and `array` is null or a live `byte[]`.
unsafe fn bytes(env: *mut JNIEnv, array: jbyteArray) -> Result<Option<Vec<u8>>, ()> {
    if array.is_null() {
        return Ok(None);
    }
    // SAFETY: `env` is the thread's environment and `array` a live `byte[]`, by the contract.
    let v1_1 = unsafe { (**env).v1_1 };
    // SAFETY: every supported JVM (Java 17+) provides JNI 1.2+.
    let v1_2 = unsafe { (**env).v1_2 };
    // SAFETY: as above.
    let len = unsafe { (v1_1.GetArrayLength)(env, array) };
    let Ok(n) = usize::try_from(len) else {
        return Ok(Some(Vec::new()));
    };
    let mut copy: Vec<u8> = Vec::new();
    if n > 0 {
        copy.try_reserve_exact(n).map_err(|_| ())?;
        // SAFETY: `copy` has capacity >= `n`, and `GetByteArrayRegion` writes all `n` bytes for
        // `[0, len)` where `len == GetArrayLength(env, array)`. `ExceptionCheck` verifies no
        // exception interrupted the write before exposing the initialized bytes via `set_len`.
        unsafe {
            (v1_1.GetByteArrayRegion)(env, array, 0, len, copy.as_mut_ptr().cast());
            if (v1_2.ExceptionCheck)(env) != JNI_FALSE {
                return Err(());
            }
            copy.set_len(n);
        }
    }
    Ok(Some(copy))
}

/// Encodes a slice of UTF-16 code units as UTF-8, replacing any unpaired surrogate with U+FFFD.
/// Uses an 8-wide ASCII fast path for ASCII-dominant HTML and delegates non-ASCII runs to the
/// standard library's `char::decode_utf16` and `char::encode_utf8`.
fn encode_utf16(mut rest: &[u16], out: &mut Vec<u8>) -> Option<()> {
    let needed = rest.len().checked_mul(3)?;
    out.try_reserve(needed).ok()?;

    let mut utf8 = [0u8; 4];
    while !rest.is_empty() {
        while let Some((first8, after)) = rest.split_first_chunk::<8>() {
            let [u0, u1, u2, u3, u4, u5, u6, u7] = *first8;
            if (u0 | u1 | u2 | u3 | u4 | u5 | u6 | u7) >= 0x80 {
                break;
            }
            out.extend_from_slice(&[
                u0 as u8, u1 as u8, u2 as u8, u3 as u8, u4 as u8, u5 as u8, u6 as u8, u7 as u8,
            ]);
            rest = after;
        }
        while let Some((&unit, after)) = rest.split_first() {
            if unit >= 0x80 {
                break;
            }
            out.push(unit as u8);
            rest = after;
        }
        if rest.is_empty() {
            break;
        }
        let non_ascii = rest.iter().position(|&u| u < 0x80).unwrap_or(rest.len());
        let Some((segment, after)) = rest.split_at_checked(non_ascii) else {
            break;
        };
        for decoded in char::decode_utf16(segment.iter().copied()) {
            let ch = decoded.unwrap_or(char::REPLACEMENT_CHARACTER);
            out.extend_from_slice(ch.encode_utf8(&mut utf8).as_bytes());
        }
        rest = after;
    }
    Some(())
}

/// Number of units to consume from `slice` so a trailing high surrogate is left for the next
/// chunk when more units follow (`has_more`), ensuring a surrogate pair never splits across chunks.
fn chunk_consume_len(slice: &[u16], has_more: bool) -> usize {
    if has_more
        && slice.len() > 1
        && let Some(&last) = slice.last()
        && (0xD800..=0xDBFF).contains(&last)
    {
        slice.len() - 1
    } else {
        slice.len()
    }
}

/// Encodes a Java `String` directly to UTF-8 via `GetStringRegion`, replacing lone surrogates
/// with U+FFFD. Returns `None` for null, allocation failure, or JNI error.
///
/// # Safety
///
/// `env` is the calling thread's JNI environment, and `string` is null or a live `String`.
unsafe fn utf8_from_string(env: *mut JNIEnv, string: jstring) -> Option<Vec<u8>> {
    if string.is_null() {
        return None;
    }
    // SAFETY: `env` is the thread's environment and `string` a live `String`, by the contract.
    let v1_1 = unsafe { (**env).v1_1 };
    // SAFETY: every supported JVM (Java 17+) provides JNI 1.2+.
    let v1_2 = unsafe { (**env).v1_2 };
    // SAFETY: as above.
    let len = unsafe { (v1_1.GetStringLength)(env, string) };
    let Ok(total) = usize::try_from(len) else {
        return Some(Vec::new());
    };
    if total == 0 {
        return Some(Vec::new());
    }
    let init_cap = if total <= 64 {
        total * 3
    } else {
        total
            .saturating_add((total >> 3).min(65_536))
            .saturating_add(STRING_CHUNK * 3)
    };
    let mut out = Vec::new();
    if out.try_reserve(init_cap).is_err() {
        out.try_reserve(total).ok()?;
    }
    let mut chunk = [0u16; STRING_CHUNK];
    let mut off: jsize = 0;
    let chunk_limit = jsize::try_from(STRING_CHUNK).unwrap_or(jsize::MAX);
    while off < len {
        let take = (len - off).min(chunk_limit);
        let count = usize::try_from(take).ok()?;
        // SAFETY: `off >= 0`, `take >= 0`, `off + take <= len`, and `chunk` holds
        // `STRING_CHUNK >= count` units.
        unsafe {
            (v1_2.GetStringRegion)(env, string, off, take, chunk.as_mut_ptr());
            if (v1_2.ExceptionCheck)(env) != JNI_FALSE {
                return None;
            }
        }
        let slice = chunk.get(..count)?;
        let consume = chunk_consume_len(slice, off + take < len);
        encode_utf16(slice.get(..consume)?, &mut out)?;
        off += jsize::try_from(consume).ok()?;
    }
    Some(out)
}

/// A new Java byte array holding `len` bytes at `text`; null for no text, or when the array
/// cannot be made (the JVM's `OutOfMemoryError` is then pending).
///
/// # Safety
///
/// `env` is the calling thread's JNI environment, and `text` is NULL or points to `len` readable
/// bytes.
unsafe fn array(env: *mut JNIEnv, text: *const u8, len: usize) -> jbyteArray {
    let Ok(size) = jsize::try_from(len) else {
        return ptr::null_mut();
    };
    if text.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `env` is the thread's environment, by the contract.
    let functions = unsafe { (**env).v1_1 };
    // SAFETY: as above.
    let array = unsafe { (functions.NewByteArray)(env, size) };
    if !array.is_null() && size > 0 {
        // SAFETY: `array` was just made with `size` elements, and `text` points to `len` (equal
        // to `size`) readable bytes.
        unsafe { (functions.SetByteArrayRegion)(env, array, 0, size, text.cast()) };
    }
    array
}

/// The `len` items at `items`; none for NULL.
///
/// # Safety
///
/// `items` is NULL or points to `len` items that outlive `'a`.
unsafe fn items<'a, T>(items: *const T, len: usize) -> &'a [T] {
    if items.is_null() {
        return &[];
    }
    // SAFETY: by the contract.
    unsafe { slice::from_raw_parts(items, len) }
}

/// A view's fields in the order `Native.read` documents: its numbers, and for each text its
/// length (-1 when absent) in `longs` and its bytes in `texts`.
#[derive(Default)]
struct Fields<'a> {
    longs: Vec<jlong>,
    texts: Vec<&'a [u8]>,
    total: usize,
}

impl<'a> Fields<'a> {
    fn number(&mut self, value: u64) {
        self.longs
            .push(jlong::try_from(value).unwrap_or(jlong::MAX));
    }

    /// # Safety
    ///
    /// `text` is absent or readable for its length during `'a`.
    unsafe fn text(&mut self, text: &HtmStr) {
        if text.ptr.is_null() {
            self.longs.push(-1);
            return;
        }
        // SAFETY: by the contract.
        let bytes = unsafe { slice::from_raw_parts(text.ptr, text.len) };
        self.number(text.len as u64);
        self.total = self.total.saturating_add(bytes.len());
        self.texts.push(bytes);
    }

    /// # Safety
    ///
    /// `view` is a result's view that outlives `'a`.
    unsafe fn of(view: &'a HtmView) -> Fields<'a> {
        let mut fields = Fields::default();
        // SAFETY: every text and array of the view lives as long as the view, by the contract.
        unsafe {
            for number in [
                view.schema_version,
                view.refetch,
                view.visible_text_chars,
                view.truncated,
                view.source_requests,
                view.has_token_count,
                view.token_count,
            ] {
                fields.number(number);
            }
            for text in [
                &view.mode,
                &view.markdown,
                &view.title,
                &view.description,
                &view.language,
                &view.canonical_url,
                &view.url,
                &view.verdict,
                &view.source_kind,
                &view.source_final_url,
                &view.source_request_id,
                &view.tokenizer,
            ] {
                fields.text(text);
            }
            fields.number(view.open_graph_len as u64);
            for property in items(view.open_graph, view.open_graph_len) {
                fields.text(&property.name);
                fields.number(property.values_len as u64);
                for value in items(property.values, property.values_len) {
                    fields.text(value);
                }
            }
            fields.number(view.json_ld_len as u64);
            for block in items(view.json_ld, view.json_ld_len) {
                fields.text(block);
            }
            fields.number(view.reasons_len as u64);
            for reason in items(view.reasons, view.reasons_len) {
                fields.text(&reason.code);
                fields.text(&reason.detail);
            }
            fields.number(view.warnings_len as u64);
            for warning in items(view.warnings, view.warnings_len) {
                fields.text(&warning.code);
                fields.text(&warning.message);
                fields.number(warning.count);
            }
        }
        fields
    }
}

/// `int abiVersion()`: the C interface's version.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_abiVersion(
    _env: *mut JNIEnv,
    _class: jclass,
) -> jint {
    guard(0, || {
        jint::try_from(htm::unpinned::abi_version()).unwrap_or(jint::MAX)
    })
}

/// `long convert(int source, byte[] input, byte[] options, byte[] fallback, byte[] key)`: a
/// conversion's result handle, never 0 unless an array could not be read or `source` is unknown.
/// `key` is null for no key; the other arrays are never null.
///
/// # Safety
///
/// Called by the JVM: `env` is the calling thread's environment and the arrays are null or live
/// `byte[]`s.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_convert(
    env: *mut JNIEnv,
    _class: jclass,
    source: jint,
    input: jbyteArray,
    options: jbyteArray,
    fallback: jbyteArray,
    key: jbyteArray,
) -> jlong {
    guard(0, || {
        type Entry = fn(&[u8], &[u8], &[u8], Option<&[u8]>) -> *mut HtmResult;
        let entry: Entry = match source {
            SOURCE_TEXT => htm::unpinned::convert,
            SOURCE_BYTES => htm::unpinned::convert_bytes,
            SOURCE_URL => htm::unpinned::convert_url,
            _ => return 0,
        };
        // One read at a time: after a failed read an exception may be pending, and no other JNI
        // call may run then.
        // SAFETY (each read): the JVM keeps this function's contract.
        let Ok(input) = (unsafe { bytes(env, input) }) else {
            return 0;
        };
        let Ok(options) = (unsafe { bytes(env, options) }) else {
            return 0;
        };
        let Ok(fallback) = (unsafe { bytes(env, fallback) }) else {
            return 0;
        };
        let Ok(key) = (unsafe { bytes(env, key) }) else {
            return 0;
        };
        let (input, options, fallback) = (
            input.unwrap_or_default(),
            options.unwrap_or_default(),
            fallback.unwrap_or_default(),
        );
        handle(entry(&input, &options, &fallback, key.as_deref()))
    })
}

/// `long convertString(String input, byte[] options, byte[] fallback, byte[] key)`: encodes a
/// Java `String` directly into a Rust UTF-8 buffer via `GetStringRegion` (avoiding an intermediate
/// Java `byte[]` allocation and copy) and converts it as `htm_convert` does.
///
/// # Safety
///
/// Called by the JVM: `env` is the calling thread's environment, `input` is null or a live
/// `String`, and the arrays are null or live `byte[]`s.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_convertString(
    env: *mut JNIEnv,
    _class: jclass,
    input: jstring,
    options: jbyteArray,
    fallback: jbyteArray,
    key: jbyteArray,
) -> jlong {
    guard(0, || {
        // One read at a time, as in `convert`.
        // SAFETY (each read): the JVM keeps this function's contract.
        let Some(input) = (unsafe { utf8_from_string(env, input) }) else {
            return 0;
        };
        let Ok(options) = (unsafe { bytes(env, options) }) else {
            return 0;
        };
        let Ok(fallback) = (unsafe { bytes(env, fallback) }) else {
            return 0;
        };
        let Ok(key) = (unsafe { bytes(env, key) }) else {
            return 0;
        };
        handle(htm::unpinned::convert(
            &input,
            &options.unwrap_or_default(),
            &fallback.unwrap_or_default(),
            key.as_deref(),
        ))
    })
}

/// `int status(long result)`: `HTM_OK` (0) or the error's status.
///
/// # Safety
///
/// `result` is 0 or a handle from `convert` that is not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_status(
    _env: *mut JNIEnv,
    _class: jclass,
    handle: jlong,
) -> jint {
    // SAFETY: by the contract, the handle is 0 (NULL) or a live result.
    guard(htm::HTM_INTERNAL_ERROR, || unsafe {
        htm::htm_result_status(result(handle))
    })
}

/// `byte[] text(long result, int which)`: the result's JSON (`which` 0), the error's code (1)
/// or its message (2), as UTF-8; null when the result has no such text.
///
/// # Safety
///
/// `env` is the calling thread's environment; `result` is 0 or a handle from `convert` that is
/// not freed during the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_text(
    env: *mut JNIEnv,
    _class: jclass,
    handle: jlong,
    which: jint,
) -> jbyteArray {
    guard(ptr::null_mut(), || {
        let accessor = match which {
            TEXT_JSON => htm::htm_result_json,
            TEXT_CODE => htm::htm_result_error_code,
            TEXT_MESSAGE => htm::htm_result_error_message,
            _ => return ptr::null_mut(),
        };
        let mut len = 0;
        // SAFETY: by the contract, the handle is 0 (NULL) or a live result, and `len` is
        // writable. The text lives as long as the result, which outlives this call.
        unsafe {
            let text = accessor(result(handle), &raw mut len);
            array(env, text, len)
        }
    })
}

/// `long[] read(long result, byte[][] texts)`: a successful result's fields, in one call: the
/// numbers and text lengths that `Native.read` lists, with every text's UTF-8 bytes, one after
/// another, stored as a new array in `texts[0]`. Null for an error, a 0 handle, texts too large
/// for one Java array, or when an array cannot be made (the JVM's `OutOfMemoryError` is then
/// pending).
///
/// # Safety
///
/// `env` is the calling thread's environment; `result` is 0 or a handle from `convert` that is
/// not freed during the call; `texts` is a live `byte[][]` of at least one item.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_read(
    env: *mut JNIEnv,
    _class: jclass,
    handle: jlong,
    texts: jobjectArray,
) -> jlongArray {
    guard(ptr::null_mut(), || {
        // SAFETY: by the contract, the handle is 0 (NULL) or a live result; its view, when it
        // has one, lives as long as the result, which outlives this call.
        let Some(view) = (unsafe { htm::htm_result_view(result(handle)).as_ref() }) else {
            return ptr::null_mut();
        };
        // SAFETY: as above.
        let fields = unsafe { Fields::of(view) };
        let (Ok(count), Ok(total)) = (
            jsize::try_from(fields.longs.len()),
            jsize::try_from(fields.total),
        ) else {
            return ptr::null_mut();
        };
        // SAFETY: `env` is the thread's environment and `texts` a live `byte[][]`, by the
        // contract. Each array is checked before use, and no JNI function runs after one that
        // may leave an exception pending (an allocation, or storing into `texts`).
        unsafe {
            let functions = (**env).v1_1;
            let bytes = (functions.NewByteArray)(env, total);
            if bytes.is_null() {
                return ptr::null_mut();
            }
            let mut offset: jsize = 0;
            for text in &fields.texts {
                // Each length is at most `total`, which fits a `jsize`.
                let len = text.len() as jsize;
                if len > 0 {
                    (functions.SetByteArrayRegion)(env, bytes, offset, len, text.as_ptr().cast());
                    offset += len;
                }
            }
            (functions.SetObjectArrayElement)(env, texts, 0, bytes);
            if ((**env).v1_2.ExceptionCheck)(env) != JNI_FALSE {
                return ptr::null_mut();
            }
            let longs = (functions.NewLongArray)(env, count);
            if !longs.is_null() {
                (functions.SetLongArrayRegion)(env, longs, 0, count, fields.longs.as_ptr());
            }
            longs
        }
    })
}

/// `int httpStatus(long result)`: the HTTP status of an `oxylabs_api_error`; 0 otherwise.
///
/// # Safety
///
/// As `status`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_httpStatus(
    _env: *mut JNIEnv,
    _class: jclass,
    handle: jlong,
) -> jint {
    // SAFETY: by the contract, the handle is 0 (NULL) or a live result.
    guard(0, || unsafe { htm::htm_result_http_status(result(handle)) })
}

/// `void free(long result)`: frees a result; 0 is ignored.
///
/// # Safety
///
/// `result` is 0 or a handle from `convert` that is not yet freed and that no other thread
/// uses.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_oxylabs_htmltomarkdown_Native_free(
    _env: *mut JNIEnv,
    _class: jclass,
    handle: jlong,
) {
    // SAFETY: by the contract, the handle is 0 (NULL) or a live result freed only now.
    guard((), || unsafe { htm::htm_result_free(result(handle)) });
}

#[cfg(test)]
mod tests {
    use super::{STRING_CHUNK, chunk_consume_len, encode_utf16, guard};

    /// A panic payload whose `Drop` panics again.
    struct PanicsWhenDropped;

    impl Drop for PanicsWhenDropped {
        fn drop(&mut self) {
            panic!("dropped");
        }
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "the second payload is leaked by design, which Miri reports"
    )]
    fn a_payload_that_panics_when_dropped_gives_the_fallback() {
        assert_eq!(guard(7, || std::panic::panic_any(PanicsWhenDropped)), 7);
    }

    fn encode_chunked(units: &[u16], chunk_size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        let mut off = 0;
        while off < units.len() {
            let end = (off + chunk_size).min(units.len());
            let slice = &units[off..end];
            let consume = chunk_consume_len(slice, end < units.len());
            encode_utf16(&slice[..consume], &mut out).expect("encode_utf16");
            off += consume;
        }
        out
    }

    fn assert_matches_stdlib(units: &[u16]) {
        let expected = String::from_utf16_lossy(units);
        assert_eq!(expected.as_bytes(), encode_chunked(units, STRING_CHUNK));
        if units.len() <= 64 {
            assert_eq!(expected.as_bytes(), encode_chunked(units, 2));
            assert_eq!(expected.as_bytes(), encode_chunked(units, 3));
        }
    }

    #[test]
    fn empty_and_all_single_bmp_units_match_stdlib() {
        assert_matches_stdlib(&[]);
        for u in 0u16..=u16::MAX {
            assert_matches_stdlib(&[u]);
        }
    }

    #[test]
    fn surrogate_and_boundary_pairs_and_triples_match_stdlib() {
        let interesting: [u16; 13] = [
            0x0000,
            b'a' as u16,
            0x007F,
            0x0080,
            0x07FF,
            0x0800,
            0xD7FF,
            0xD800,
            0xDBFF,
            0xDC00,
            0xDFFF,
            0xE000,
            0xFFFF,
        ];
        for &a in &interesting {
            for &b in &interesting {
                assert_matches_stdlib(&[a, b]);
                for &c in &interesting {
                    assert_matches_stdlib(&[a, b, c]);
                }
            }
        }
    }

    #[test]
    fn chunk_boundaries_with_surrogates_match_stdlib() {
        let boundaries = [63, 64, 65, 4094, 4095, 4096, 4097, 8191, 8192, 8193];
        let tails: &[&[u16]] = &[
            &[0xD83D, 0xDE00],
            &[0xD83D, 0xDE00, b't' as u16],
            &[0xD800],
            &[0xD800, b'a' as u16],
            &[0xD800, 0xD800],
            &[0xD800, 0xD800, 0xDC00],
            &[0xD800, 0xDBFF, 0xDFFF],
            &[0xDC00, 0xD800],
            &[0xDC00, 0xD800, 0xDC00],
            &[0x00E9, 0x4E2D],
        ];
        for &prefix_len in &boundaries {
            for &fill in &[b'a' as u16, 0x4E2D] {
                for &tail in tails {
                    let mut buf = vec![fill; prefix_len];
                    buf.extend_from_slice(tail);
                    assert_matches_stdlib(&buf);
                }
            }
        }
        // All high surrogates across multiple chunk boundaries must still make progress.
        assert_matches_stdlib(&vec![0xD800; STRING_CHUNK * 2 + 5]);
    }

    #[test]
    fn random_and_very_long_inputs_match_stdlib() {
        let mut state: u64 = 0x5EED_CAFE_1234_9876;
        let mut next_u32 = || -> u32 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 32) as u32
        };
        let lengths = [1, 7, 15, 63, 64, 65, 1000, 4095, 4096, 4097, 10_000, 20_000];
        for &len in &lengths {
            for mode in 0..5 {
                let mut units = Vec::with_capacity(len + 2);
                for _ in 0..len {
                    match mode {
                        0 => units.push((next_u32() % 0x80) as u16),
                        1 => {
                            let r = next_u32() % 100;
                            if r < 90 {
                                units.push((next_u32() % 0x80) as u16);
                            } else if r < 94 {
                                units.push((0x80 + next_u32() % 0x780) as u16);
                            } else if r < 97 {
                                units.push((0xE000 + next_u32() % 0x2000) as u16);
                            } else if r < 99 {
                                let cp = 0x10000 + next_u32() % 0x100000;
                                let v = cp - 0x10000;
                                units.push((0xD800 + (v >> 10)) as u16);
                                units.push((0xDC00 + (v & 0x3FF)) as u16);
                            } else {
                                units.push((0xD800 + next_u32() % 0x800) as u16);
                            }
                        }
                        2 => units.push((0x4E00 + next_u32() % 0x5000) as u16),
                        3 => units.push((0xD800 + next_u32() % 0x800) as u16),
                        _ => units.push((next_u32() % 0x10000) as u16),
                    }
                }
                assert_matches_stdlib(&units);
            }
        }

        let ascii_long: Vec<u16> = "<p>Hello world</p>"
            .encode_utf16()
            .cycle()
            .take(250_000)
            .collect();
        assert_matches_stdlib(&ascii_long);
        let cjk_long = vec![0x65E5u16; 120_000];
        assert_matches_stdlib(&cjk_long);
        let mixed: Vec<u16> = [
            b'a' as u16,
            0x00E9,
            0x4E2D,
            0xD83D,
            0xDE00,
            0xD800,
            0xDC00,
            0xD800,
        ]
        .into_iter()
        .cycle()
        .take(160_000)
        .collect();
        assert_matches_stdlib(&mixed);
    }
}
