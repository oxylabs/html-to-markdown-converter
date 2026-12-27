//! Any bytes, converted in `full` mode, give valid Markdown, or are refused as binary data.
#![no_main]

use html_to_markdown_converter::{Error, Mode, Options, convert_bytes};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    match convert_bytes(data, &Options::new().with_mode(Mode::Full)) {
        Ok(conversion) => html_to_markdown_converter_fuzz::check(conversion.markdown()),
        Err(Error::BinaryInput) => {}
        Err(error) => panic!("bytes within the limits convert: {error}"),
    }
});
