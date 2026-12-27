//! Any text with any options: an invalid option is an error, anything else converts to valid
//! Markdown, and the same input converts the same way twice.
#![no_main]

use arbitrary::Arbitrary;
use html_to_markdown_converter::{Mode, Options, convert};
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct Input<'a> {
    llm: bool,
    max_depth: u16,
    url: Option<&'a str>,
    html: &'a str,
}

fuzz_target!(|input: Input<'_>| {
    let mut options = Options::new()
        .with_mode(if input.llm { Mode::Llm } else { Mode::Full })
        .with_max_depth(u32::from(input.max_depth % 1024) + 1);
    if let Some(url) = input.url {
        options = options.with_url(url);
    }
    let first = convert(input.html, &options);
    if let Ok(conversion) = &first {
        html_to_markdown_converter_fuzz::check(conversion.markdown());
    }
    assert_eq!(first, convert(input.html, &options), "a second conversion differs");
});
