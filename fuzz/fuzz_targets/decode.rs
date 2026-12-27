//! Any bytes with any encoding label: an unknown label is an error, anything else converts.
#![no_main]

use arbitrary::Arbitrary;
use html_to_markdown_converter::{Mode, Options, convert_bytes};
use libfuzzer_sys::fuzz_target;

/// Labels of every kind of decoder, an unknown one among them.
const LABELS: [&str; 12] = [
    "utf-8", "utf-16le", "utf-16be", "windows-1252", "shift_jis", "euc-jp", "iso-2022-jp",
    "gb18030", "big5", "x-user-defined", "replacement", "no-such-label",
];

#[derive(Arbitrary, Debug)]
struct Input<'a> {
    label: Option<u8>,
    bytes: &'a [u8],
}

fuzz_target!(|input: Input<'_>| {
    let mut options = Options::new().with_mode(Mode::Full);
    let label = input
        .label
        .map(|n| LABELS[usize::from(n) % LABELS.len()]);
    if let Some(label) = label {
        options = options.with_charset(label);
    }
    match convert_bytes(input.bytes, &options) {
        Ok(conversion) => html_to_markdown_converter_fuzz::check(conversion.markdown()),
        Err(_) => assert_eq!(label, Some("no-such-label"), "only an unknown label fails"),
    }
});
