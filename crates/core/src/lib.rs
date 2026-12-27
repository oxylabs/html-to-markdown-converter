#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

// The repository README's Rust example runs as a test too.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct RepositoryReadme;

// So does the Oxylabs Web API guide's.
#[cfg(all(doctest, feature = "fetch"))]
#[doc = include_str!("../../../docs/fetch.md")]
struct FetchGuide;

mod binary;
mod decode;
mod detect;
mod dom;
mod error;
mod extract;
mod markdown;
mod metadata;
mod options;
mod pipeline;
mod result;
mod stop;
mod tokens;
mod urls;

#[cfg(feature = "cli")]
pub mod cli;
#[cfg(feature = "fetch")]
pub mod fetch;
#[cfg(feature = "cli")]
pub mod mcp;

pub use error::Error;
pub use options::{
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_INPUT_BYTES, Images, Links, MAX_DEPTH_LIMIT,
    MAX_INPUT_BYTES_LIMIT, Mode, Options,
};
pub use result::{
    Conversion, Metadata, Reason, Signals, Source, SourceKind, Verdict, Warning, WarningCode,
};

/// Single pipeline stages, for the benchmarks only (the `bench` feature). Not part of the API.
#[cfg(feature = "bench")]
#[doc(hidden)]
pub mod bench {
    /// Parses only, the first stage of a conversion; returns the number of nodes.
    pub fn parse(html: &str, max_depth: u32) -> usize {
        crate::dom::parse(html, max_depth).dom.len()
    }

    /// Parses only; returns the deepest element nesting the tree has (for calibrating limits).
    pub fn depth(html: &str, max_depth: u32) -> u32 {
        crate::dom::parse(html, max_depth).dom.max_depth()
    }
}

/// Converts an HTML document to Markdown.
///
/// Broken HTML is never an error: it is repaired the way browsers repair it.
///
/// # Errors
///
/// [`Error::InputTooLarge`] when the input is larger than `max_input_bytes`,
/// [`Error::InvalidOption`] when an option has a value it cannot take, and
/// [`Error::BinaryInput`] when the input is binary data, not text.
///
/// # Panics
///
/// Never.
pub fn convert(html: &str, options: &Options) -> Result<Conversion, Error> {
    let Ok(result) = convert_with(html, options, stop::Never);
    result
}

/// [`convert`], which ends early once `stop` asks it to: the outer `Err` is then the stop's.
pub(crate) fn convert_with<S: stop::Stop>(
    html: &str,
    options: &Options,
    stop: S,
) -> Result<Result<Conversion, Error>, S::Halt> {
    if let Err(error) = check_size(html.len(), options)
        .and_then(|()| options.validate())
        .and_then(|()| check_signature(html.as_bytes()))
        .and_then(|()| check_text(html))
    {
        return Ok(Err(error));
    }
    pipeline::convert_text(html, options, Vec::new(), stop).map(Ok)
}

/// Converts HTML bytes of unknown encoding to Markdown.
///
/// The encoding comes from, in order: a byte-order mark; the `charset` option; a `<meta>`
/// declaration in the first 1024 bytes; UTF-8 when the bytes are valid UTF-8; otherwise a guess
/// from the bytes. Byte sequences that are invalid in that encoding become U+FFFD, with an
/// `invalid_bytes_replaced` warning.
///
/// ```
/// use html_to_markdown_converter::{Mode, Options, convert_bytes};
///
/// let html = b"<meta charset=\"windows-1252\"><p>caf\xe9</p>";
/// let conversion = convert_bytes(html, &Options::new().with_mode(Mode::Full))?;
/// assert_eq!(conversion.markdown(), "caf\u{e9}\n");
/// # Ok::<(), html_to_markdown_converter::Error>(())
/// ```
///
/// # Errors
///
/// As [`convert`]; an unknown `charset` label is an [`Error::InvalidOption`].
///
/// # Panics
///
/// Never.
pub fn convert_bytes(html: &[u8], options: &Options) -> Result<Conversion, Error> {
    let Ok(result) = convert_bytes_with(html, options, stop::Never);
    result
}

/// [`convert_bytes`], which ends early once `stop` asks it to: the outer `Err` is then the
/// stop's.
pub(crate) fn convert_bytes_with<S: stop::Stop>(
    html: &[u8],
    options: &Options,
    stop: S,
) -> Result<Result<Conversion, Error>, S::Halt> {
    if let Err(error) = check_size(html.len(), options)
        .and_then(|()| options.validate())
        .and_then(|()| check_signature(html))
    {
        return Ok(Err(error));
    }
    convert_decoded(decoded(html, options), options, stop)
}

/// [`convert_bytes`], taking the bytes, so that they need not stay in memory beside their
/// decoded text: the CLI's input.
#[cfg(feature = "cli")]
pub(crate) fn convert_owned_bytes(html: Vec<u8>, options: &Options) -> Result<Conversion, Error> {
    check_size(html.len(), options)
        .and_then(|()| options.validate())
        .and_then(|()| check_signature(&html))?;
    let (charset, tld) = decoding_hints(options);
    let decoded = decode::decode_owned(html, charset, tld.as_deref());
    let Ok(result) = convert_decoded(decoded, options, stop::Never);
    result
}

/// Converts decoded input, with a warning for the bytes decoding replaced.
fn convert_decoded<S: stop::Stop>(
    decoded: decode::Decoded,
    options: &Options,
    stop: S,
) -> Result<Result<Conversion, Error>, S::Halt> {
    stop.check()?;
    if let Err(error) = check_text(&decoded.text) {
        return Ok(Err(error));
    }
    let mut warnings = Vec::new();
    if decoded.replacements > 0 {
        warnings.push(Warning::new(
            WarningCode::InvalidBytesReplaced,
            format!(
                "byte sequences that are not valid {} became U+FFFD; set charset if the page uses another encoding",
                decoded.encoding.name()
            ),
            decoded.replacements,
        ));
    }
    pipeline::convert_text(&decoded.text, options, warnings, stop).map(Ok)
}

/// `html` decoded as [`convert_bytes`] reads it with `options`.
pub(crate) fn decoded(html: &[u8], options: &Options) -> decode::Decoded {
    let (charset, tld) = decoding_hints(options);
    decode::decode(html, charset, tld.as_deref())
}

/// The encoding the `charset` option names, and the page URL's top-level domain, which helps
/// guess an encoding.
fn decoding_hints(options: &Options) -> (Option<&'static encoding_rs::Encoding>, Option<String>) {
    let charset = options.charset().and_then(decode::encoding_for_label);
    let page = options.url().and_then(urls::Base::parse);
    let tld = page.as_ref().and_then(urls::Base::top_level_domain);
    (charset, tld)
}

/// Refuses input that starts as a compressed file, an archive, an image or a PDF does.
fn check_signature(bytes: &[u8]) -> Result<(), Error> {
    if binary::has_signature(bytes) {
        return Err(Error::BinaryInput);
    }
    Ok(())
}

/// Refuses text with the control characters of binary data.
fn check_text(text: &str) -> Result<(), Error> {
    if binary::has_control_characters(text) {
        return Err(Error::BinaryInput);
    }
    Ok(())
}

/// The size check comes before anything else, except for a limit of 0, which the options' check
/// refuses as invalid.
fn check_size(size: usize, options: &Options) -> Result<(), Error> {
    let size = size as u64;
    if options.max_input_bytes() > 0 && size > options.max_input_bytes() {
        return Err(Error::InputTooLarge {
            size,
            limit: options.max_input_bytes(),
        });
    }
    Ok(())
}

// The public types can be shared between threads.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Options>();
    shared::<Conversion>();
    shared::<Error>();
};
