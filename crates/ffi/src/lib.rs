//! The C library (`libhtm`) exporting the functions declared in `include/htm.h`.
//!
//! All conversion and view logic lives in `html-to-markdown-converter-ffi-core` so that this
//! crate builds only `cdylib` and `staticlib` artifacts with full LTO under `--profile dist`,
//! while `crates/jni` and Rust tests link the core crate as an `rlib`.

use htm_ffi_core::{HtmResult, HtmView};

/// Pins the C shared library on Windows when entered through the C interface.
#[inline]
fn pin_for_c_api() {
    #[cfg(test)]
    tests::record_pin();
    #[cfg(windows)]
    pin();
}

/// Keeps `htm.dll` loaded until the process ends, as `-z nodelete` does on Linux (see
/// `build.rs`): PHP without preloading frees it after each request, which would start the
/// process's state (the request limit, the HTTP client) again and leave its memory behind.
/// Lives only in this crate so `htmjni.dll` (which links `ffi-core` directly) stays unloadable
/// when a Java class loader is collected.
#[cfg(windows)]
fn pin() {
    /// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
    const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleExW(
            flags: u32,
            name: *const u16,
            module: *mut *mut std::ffi::c_void,
        ) -> i32;
    }
    static PINNED: std::sync::Once = std::sync::Once::new();
    PINNED.call_once(|| {
        let mut module = std::ptr::null_mut();
        // SAFETY: with FROM_ADDRESS, `name` is read as an address in the module to pin (this
        // function's), not as a string, and `module` is valid for one write. A failure leaves
        // the library as it was, which is no worse than not pinning it.
        unsafe { GetModuleHandleExW(PIN_FROM_ADDRESS, pin as *const u16, &raw mut module) };
    });
}

/// The version of the interface: 2.
#[unsafe(no_mangle)]
pub extern "C" fn htm_abi_version() -> u32 {
    pin_for_c_api();
    htm_ffi_core::htm_abi_version()
}

/// Converts HTML text, as the header describes.
///
/// # Safety
///
/// Each (pointer, length) pair is NULL with a length of 0, or points to that many readable
/// bytes that do not change during the call.
#[unsafe(no_mangle)]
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
    pin_for_c_api();
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_convert`.
    unsafe {
        htm_ffi_core::htm_convert(
            html,
            html_len,
            options_json,
            options_len,
            fallback_json,
            fallback_len,
            api_key,
            api_key_len,
        )
    }
}

/// Converts HTML bytes in any encoding, as the header describes.
///
/// # Safety
///
/// As [`htm_convert`].
#[unsafe(no_mangle)]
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
    pin_for_c_api();
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_convert_bytes`.
    unsafe {
        htm_ffi_core::htm_convert_bytes(
            html,
            html_len,
            options_json,
            options_len,
            fallback_json,
            fallback_len,
            api_key,
            api_key_len,
        )
    }
}

/// Fetches a URL through the Oxylabs Web API and converts it, as the header describes.
///
/// # Safety
///
/// As [`htm_convert`].
#[unsafe(no_mangle)]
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
    pin_for_c_api();
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_convert_url`.
    unsafe {
        htm_ffi_core::htm_convert_url(
            url,
            url_len,
            options_json,
            options_len,
            fallback_json,
            fallback_len,
            api_key,
            api_key_len,
        )
    }
}

/// `HTM_OK` for a result, else the error's status; `HTM_INVALID_ARGUMENT` for NULL.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not freed during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_status(result: *const HtmResult) -> i32 {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_status`.
    unsafe { htm_ffi_core::htm_result_status(result) }
}

/// The result of a successful conversion, read in place; NULL for an error or a NULL result.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not freed while the returned view is
/// used.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_view(result: *const HtmResult) -> *const HtmView {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_view`.
    unsafe { htm_ffi_core::htm_result_view(result) }
}

/// The result's canonical JSON, built on first request and cached; NULL for an error.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not freed while the returned text is
/// used; `out_len` is NULL or points to a writable `size_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_json(
    result: *const HtmResult,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_json`.
    unsafe { htm_ffi_core::htm_result_json(result, out_len) }
}

/// The error's stable code; NULL for a success.
///
/// # Safety
///
/// As [`htm_result_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_error_code(
    result: *const HtmResult,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_error_code`.
    unsafe { htm_ffi_core::htm_result_error_code(result, out_len) }
}

/// The error's message; NULL for a success.
///
/// # Safety
///
/// As [`htm_result_json`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_error_message(
    result: *const HtmResult,
    out_len: *mut usize,
) -> *const u8 {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_error_message`.
    unsafe { htm_ffi_core::htm_result_error_message(result, out_len) }
}

/// The HTTP status of an `oxylabs_api_error`; 0 for anything else.
///
/// # Safety
///
/// As [`htm_result_status`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_http_status(result: *const HtmResult) -> i32 {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_http_status`.
    unsafe { htm_ffi_core::htm_result_http_status(result) }
}

/// Frees a result; NULL is ignored.
///
/// # Safety
///
/// `result` is NULL or a result from this library that is not yet freed and that no other
/// thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn htm_result_free(result: *mut HtmResult) {
    // SAFETY: this function has the same contract as `htm_ffi_core::htm_result_free`.
    unsafe { htm_ffi_core::htm_result_free(result) }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::ptr;

    use htm_ffi_core::{HTM_INVALID_URL, HTM_OK, unpinned};

    use super::*;

    thread_local! {
        static PIN_CALLS: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn record_pin() {
        PIN_CALLS.with(|count| count.set(count.get() + 1));
    }

    fn take_pin_calls() -> usize {
        PIN_CALLS.with(|count| count.replace(0))
    }

    #[test]
    fn c_entry_points_pin_but_unpinned_entry_points_do_not() {
        take_pin_calls();
        assert_eq!(htm_abi_version(), 2);
        assert_eq!(take_pin_calls(), 1);

        let html = b"<p>Hi</p>";
        // SAFETY: live slices or NULL with length 0; handles are freed before returning.
        unsafe {
            let c_text = htm_convert(
                html.as_ptr(),
                html.len(),
                ptr::null(),
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
            );
            assert_eq!(take_pin_calls(), 1);
            assert_eq!(htm_result_status(c_text), HTM_OK);
            assert!(!htm_result_view(c_text).is_null());

            let c_bytes = htm_convert_bytes(
                html.as_ptr(),
                html.len(),
                ptr::null(),
                0,
                ptr::null(),
                0,
                ptr::null(),
                0,
            );
            assert_eq!(take_pin_calls(), 1);
            assert_eq!(htm_result_status(c_bytes), HTM_OK);

            let bad_url = b"https://example.com/\xe9";
            let key = b"ffi-test-key";
            let c_url = htm_convert_url(
                bad_url.as_ptr(),
                bad_url.len(),
                ptr::null(),
                0,
                ptr::null(),
                0,
                key.as_ptr(),
                key.len(),
            );
            assert_eq!(take_pin_calls(), 1);
            assert_eq!(htm_result_status(c_url), HTM_INVALID_URL);
            assert!(htm_result_view(c_url).is_null());
            assert_eq!(htm_result_http_status(c_url), 0);

            assert_eq!(unpinned::abi_version(), 2);
            assert_eq!(take_pin_calls(), 0);

            let u_text = unpinned::convert(html, b"{}", b"{}", None);
            assert_eq!(take_pin_calls(), 0);
            assert_eq!(htm_result_status(u_text), HTM_OK);

            let mut c_len = 0;
            let mut u_len = 0;
            let c_json = htm_result_json(c_text, &raw mut c_len);
            let u_json = htm_result_json(u_text, &raw mut u_len);
            assert_eq!(
                std::slice::from_raw_parts(c_json, c_len),
                std::slice::from_raw_parts(u_json, u_len),
            );

            let mut code_len = 0;
            let mut msg_len = 0;
            assert!(!htm_result_error_code(c_url, &raw mut code_len).is_null() && code_len > 0);
            assert!(!htm_result_error_message(c_url, &raw mut msg_len).is_null() && msg_len > 0);

            htm_result_free(c_text);
            htm_result_free(c_bytes);
            htm_result_free(c_url);
            htm_result_free(u_text);
        }
    }
}
