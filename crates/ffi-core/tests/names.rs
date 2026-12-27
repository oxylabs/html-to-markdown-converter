//! The message names a process may give, in a process of their own: the library keeps each for
//! the life of the process.

#![cfg(not(miri))]

use htm_ffi_core::*;

/// The status and message of a conversion of `<p>x</p>` with `fallback`.
fn convert(fallback: &str) -> (i32, String) {
    let html = b"<p>x</p>";
    // SAFETY: every buffer is valid for its length during the call, and the result is freed
    // once its message is copied.
    unsafe {
        let result = htm_convert(
            html.as_ptr(),
            html.len(),
            std::ptr::null(),
            0,
            fallback.as_ptr(),
            fallback.len(),
            std::ptr::null(),
            0,
        );
        let status = htm_result_status(result);
        let mut len = 0;
        let message = htm_result_error_message(result, &raw mut len);
        let message = if message.is_null() {
            String::new()
        } else {
            String::from_utf8_lossy(std::slice::from_raw_parts(message, len)).into_owned()
        };
        htm_result_free(result);
        (status, message)
    }
}

fn names(switch: &str) -> String {
    format!(r#"{{"names":{{"switch":"{switch}","url":"URL"}}}}"#)
}

#[test]
fn a_process_may_give_64_different_names() {
    // Names refused with the rest of their settings take no place.
    for n in 0..100 {
        let refused = [
            format!(r#"{{"names":{{"switch":"refused {n}","url":""}}}}"#),
            format!(r#"{{"names":{{"switch":"refused {n}","url":"u"}},"max_requests":-1}}"#),
            format!(r#"{{"names":{{"switch":"refused {n}","url":"u"}},"other":1}}"#),
        ];
        for fallback in refused {
            assert_eq!(convert(&fallback).0, HTM_INVALID_OPTION, "{fallback}");
        }
    }
    // "URL" and 63 switches fill the 64.
    for n in 0..63 {
        assert_eq!(
            convert(&names(&format!("switch {n}"))),
            (HTM_OK, String::new())
        );
    }
    // Names given before are still taken, as often as a package gives them.
    for _ in 0..1000 {
        assert_eq!(convert(&names("switch 7")).0, HTM_OK);
    }
    let (status, message) = convert(&names("one more"));
    assert_eq!(status, HTM_INVALID_OPTION);
    assert!(
        message.starts_with(
            "invalid fallback options: invalid names.switch \"one more\": expected one of at most 64 different names in a process"
        ),
        "{message}"
    );
}
