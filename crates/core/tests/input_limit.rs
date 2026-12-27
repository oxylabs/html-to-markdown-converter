//! `max_input_bytes` has an upper bound: decoding can make text up to three times its bytes, and
//! the parser holds the decoded text in buffers whose length must fit in 32 bits.

use html_to_markdown_converter::{MAX_INPUT_BYTES_LIMIT, Options, convert, convert_bytes};

#[test]
fn the_limit_is_one_gibibyte() {
    assert_eq!(MAX_INPUT_BYTES_LIMIT, 1024 * 1024 * 1024);
    // Three times the limit, the most decoding can make of it, still fits in 32 bits.
    assert!(MAX_INPUT_BYTES_LIMIT * 3 < u64::from(u32::MAX));
}

#[test]
fn a_limit_above_it_is_invalid_option_naming_the_range() {
    // 0 would refuse every input, so it is refused at once as an invalid option.
    for limit in [
        0,
        MAX_INPUT_BYTES_LIMIT + 1,
        4 * 1024 * 1024 * 1024,
        u64::MAX,
    ] {
        let options = Options::new().with_max_input_bytes(limit);
        for error in [
            convert("<p>a</p>", &options).expect_err("refused"),
            convert_bytes(b"<p>a</p>", &options).expect_err("refused"),
        ] {
            assert_eq!(error.code(), "invalid_option", "{limit}: {error}");
            let message = error.to_string();
            assert!(message.contains("max_input_bytes"), "{message}");
            assert!(
                message.contains("expected an integer from 1 to 1073741824"),
                "{message}"
            );
        }
    }
}

#[test]
fn a_limit_up_to_it_converts() {
    for limit in [1, 8, MAX_INPUT_BYTES_LIMIT] {
        let options = Options::new().with_max_input_bytes(limit);
        let result = convert("<p>a</p>", &options);
        if limit < 8 {
            assert_eq!(result.expect_err("too large").code(), "input_too_large");
        } else {
            result.expect("converts");
        }
    }
}
