//! Conversion options.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Error;

/// What a conversion keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Mode {
    /// Only the main content, for LLMs, RAG pipelines and agents. The default.
    #[default]
    Llm,
    /// The whole page, converted faithfully.
    Full,
}

impl Mode {
    /// The canonical name: `llm` or `full`.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Llm => "llm",
            Mode::Full => "full",
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What happens to links.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Links {
    /// Every link as it is. The `full` default.
    Keep,
    /// Links without tracking parameters (`utm_source`, `fbclid`, …). Links to a place on the
    /// same page are written as their text, and so are links to an image file that hold only an
    /// image, when images are alt text or dropped. The `llm` default.
    Clean,
    /// Every link as its text.
    Text,
}

/// What happens to images.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Images {
    /// Every image. The `full` default.
    Keep,
    /// Images that have alt text; the others are left out.
    WithAlt,
    /// Each image as its alt text, as plain text; images without alt text are left out. The
    /// `llm` default.
    Alt,
    /// No images.
    Drop,
}

/// The default `max_input_bytes`: 32 MiB.
///
/// On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size
/// in memory, and 14 times from 1 MiB up; smaller pages and crafted input can take more. Raise
/// the limit at your own risk, if the machine has the memory for it.
pub const DEFAULT_MAX_INPUT_BYTES: u64 = 32 * 1024 * 1024;

/// The largest `max_input_bytes` accepted: 1 GiB.
///
/// Decoding can make text up to three times the size of its bytes (an invalid byte becomes a
/// three-byte U+FFFD), and the parser keeps the text in buffers of at most 4 GiB.
pub const MAX_INPUT_BYTES_LIMIT: u64 = 1024 * 1024 * 1024;

/// The default `max_depth`: elements nested deeper than this are flattened.
pub const DEFAULT_MAX_DEPTH: u32 = 512;

/// The largest `max_depth` accepted: parsing takes time in proportion to the input's size times
/// this limit when the input nests that deep.
pub const MAX_DEPTH_LIMIT: u32 = 1024;

/// Options for [`convert`](crate::convert). Unset options take the mode's defaults.
///
/// The serialized form uses the canonical option names, the same in every language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schema",
    schemars(
        description = "Conversion options, by their canonical names. Unset options take the mode's defaults."
    )
)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct Options {
    /// What the conversion keeps: `llm` (the main content) or `full` (the whole page).
    #[serde(deserialize_with = "null_is_default")]
    mode: Mode,
    /// The page's URL, an absolute `http` or `https` URL: the base for relative links.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The encoding of byte input, as a WHATWG label; it wins over the page's declaration.
    #[serde(skip_serializing_if = "Option::is_none")]
    charset: Option<String>,
    /// The HTTP status the caller got when fetching the HTML (100 to 599): evidence for the
    /// verdict.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(range(min = 100, max = 599)))]
    http_status: Option<u16>,
    /// The largest input accepted, in bytes, at most 1 GiB (default 32 MiB). On 6,000 real test
    /// pages, a page of 256 KiB or more took at most 23 times its size in memory; raise it with
    /// care.
    #[cfg_attr(feature = "schema", schemars(range(min = 1, max = 1_073_741_824)))]
    #[serde(deserialize_with = "null_is_default_max_input_bytes")]
    max_input_bytes: u64,
    /// The deepest element nesting kept as structure, from 1 to 1024 (default 512); deeper
    /// content is flattened.
    #[cfg_attr(feature = "schema", schemars(range(min = 1, max = 1024)))]
    #[serde(deserialize_with = "null_is_default_max_depth")]
    max_depth: u32,
    /// What happens to links: `keep`, `clean` or `text` (default: `clean` in `llm`, `keep` in
    /// `full`).
    #[serde(skip_serializing_if = "Option::is_none")]
    links: Option<Links>,
    /// What happens to images: `keep`, `with_alt`, `alt` or `drop` (default: `alt` in `llm`,
    /// `keep` in `full`).
    #[serde(skip_serializing_if = "Option::is_none")]
    images: Option<Images>,
    /// Whether the Markdown starts with the page's title, description and URL, as YAML front
    /// matter (default: on in `llm`, off in `full`).
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata_header: Option<bool>,
    /// The most tokens the `llm` output may have (at least 1); longer output is cut after the
    /// last whole block that fits, or inside the first block if it alone is too long (a list or
    /// table that does not fit keeps its first whole items or rows), and the metadata header
    /// goes unless the whole first block fits after it. Unset: no limit. `full` output is never
    /// cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(range(min = 1)))]
    max_tokens: Option<u64>,
}

/// A value read from JSON, where `null` leaves the option at its default, as in every
/// language.
fn null_is_default<'de, D: serde::Deserializer<'de>, T: Deserialize<'de> + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// `max_input_bytes` read from JSON; `null` is the default.
fn null_is_default_max_input_bytes<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u64, D::Error> {
    Ok(Option::<u64>::deserialize(deserializer)?.unwrap_or(DEFAULT_MAX_INPUT_BYTES))
}

/// `max_depth` read from JSON; `null` is the default.
fn null_is_default_max_depth<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u32, D::Error> {
    Ok(Option::<u32>::deserialize(deserializer)?.unwrap_or(DEFAULT_MAX_DEPTH))
}

impl Default for Options {
    fn default() -> Options {
        Options {
            mode: Mode::default(),
            url: None,
            charset: None,
            http_status: None,
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_depth: DEFAULT_MAX_DEPTH,
            links: None,
            images: None,
            metadata_header: None,
            max_tokens: None,
        }
    }
}

impl Options {
    /// Options with every setting at its default (`llm` mode).
    pub fn new() -> Options {
        Options::default()
    }

    /// The conversion mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// These options with the given mode.
    #[must_use]
    pub fn with_mode(mut self, mode: Mode) -> Options {
        self.mode = mode;
        self
    }

    /// The page's URL, if known: the base for relative links.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// These options with the page's URL, an absolute `http` or `https` URL.
    #[must_use]
    pub fn with_url(mut self, url: impl Into<String>) -> Options {
        self.url = Some(url.into());
        self
    }

    /// The encoding of byte input, as a WHATWG label such as `windows-1252` (the charset of an
    /// HTTP `Content-Type`). It wins over the page's own declaration; text input ignores it.
    pub fn charset(&self) -> Option<&str> {
        self.charset.as_deref()
    }

    /// These options with the encoding of byte input.
    #[must_use]
    pub fn with_charset(mut self, label: impl Into<String>) -> Options {
        self.charset = Some(label.into());
        self
    }

    /// The HTTP status the caller got when fetching the HTML, if known.
    pub fn http_status(&self) -> Option<u16> {
        self.http_status
    }

    /// These options with the HTTP status the caller got when fetching the HTML (100 to 599).
    /// A 403, 429 or 404, for example, supports the verdict of a short page.
    #[must_use]
    pub fn with_http_status(mut self, status: u16) -> Options {
        self.http_status = Some(status);
        self
    }

    /// These options without an HTTP status, for HTML whose status is unknown.
    #[must_use]
    pub fn without_http_status(mut self) -> Options {
        self.http_status = None;
        self
    }

    /// The largest input accepted, in bytes. Larger input is an
    /// [`InputTooLarge`](Error::InputTooLarge) error.
    pub fn max_input_bytes(&self) -> u64 {
        self.max_input_bytes
    }

    /// These options with another input limit, in bytes, from 1 to [`MAX_INPUT_BYTES_LIMIT`].
    /// On 6,000 real test pages, a page of 256 KiB or more took at most 23 times its size in
    /// memory (see [`DEFAULT_MAX_INPUT_BYTES`]); raise it at your own risk.
    #[must_use]
    pub fn with_max_input_bytes(mut self, bytes: u64) -> Options {
        self.max_input_bytes = bytes;
        self
    }

    /// The deepest element nesting kept as structure. Deeper content joins its deepest kept
    /// ancestor, with a `depth_limit_flattened` warning.
    pub fn max_depth(&self) -> u32 {
        self.max_depth
    }

    /// These options with another nesting limit, from 1 to [`MAX_DEPTH_LIMIT`].
    #[must_use]
    pub fn with_max_depth(mut self, depth: u32) -> Options {
        self.max_depth = depth;
        self
    }

    /// What happens to links: the one set, else the mode's default.
    pub fn links(&self) -> Links {
        self.links.unwrap_or(match self.mode {
            Mode::Llm => Links::Clean,
            Mode::Full => Links::Keep,
        })
    }

    /// These options with links handled as `links` says, in either mode.
    #[must_use]
    pub fn with_links(mut self, links: Links) -> Options {
        self.links = Some(links);
        self
    }

    /// What happens to images: the one set, else the mode's default.
    pub fn images(&self) -> Images {
        self.images.unwrap_or(match self.mode {
            Mode::Llm => Images::Alt,
            Mode::Full => Images::Keep,
        })
    }

    /// These options with images handled as `images` says, in either mode.
    #[must_use]
    pub fn with_images(mut self, images: Images) -> Options {
        self.images = Some(images);
        self
    }

    /// Whether the Markdown starts with the metadata header: the one set, else on in `llm` and
    /// off in `full`.
    pub fn metadata_header(&self) -> bool {
        self.metadata_header.unwrap_or(self.mode == Mode::Llm)
    }

    /// These options with the metadata header on or off, in either mode.
    #[must_use]
    pub fn with_metadata_header(mut self, on: bool) -> Options {
        self.metadata_header = Some(on);
        self
    }

    /// The most tokens the `llm` output may have, if limited.
    pub fn max_tokens(&self) -> Option<u64> {
        self.max_tokens
    }

    /// These options with a token limit for `llm` output (at least 1): the output is cut after
    /// the last whole block that fits, or inside the first block if it alone is too long (a list
    /// or table that does not fit keeps its first whole items or rows), and the result says so.
    /// `full` output is never cut.
    #[must_use]
    pub fn with_max_tokens(mut self, tokens: u64) -> Options {
        self.max_tokens = Some(tokens);
        self
    }

    /// Checks the values that the types alone cannot.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if self.max_tokens == Some(0) {
            return Err(Error::invalid_option(
                "max_tokens",
                "0",
                "an integer of at least 1",
            ));
        }
        // 0 would refuse every input, and a caller may mean "no limit" by it.
        if !(1..=MAX_INPUT_BYTES_LIMIT).contains(&self.max_input_bytes) {
            return Err(Error::invalid_option(
                "max_input_bytes",
                &self.max_input_bytes.to_string(),
                "an integer from 1 to 1073741824",
            ));
        }
        if !(1..=MAX_DEPTH_LIMIT).contains(&self.max_depth) {
            return Err(Error::invalid_option(
                "max_depth",
                &self.max_depth.to_string(),
                "an integer from 1 to 1024",
            ));
        }
        if let Some(status) = self.http_status
            && !(100..=599).contains(&status)
        {
            return Err(Error::invalid_option(
                "http_status",
                &status.to_string(),
                "an HTTP status code from 100 to 599",
            ));
        }
        if let Some(url) = &self.url
            && crate::urls::Base::parse(url).is_none()
        {
            // Named without any user name or password it holds: the message may be shown or
            // logged. Credentials the URL parser reads are left out; a password it cannot
            // read is hidden.
            return Err(Error::invalid_option(
                "url",
                &crate::urls::shown(&crate::urls::without_credentials(url)),
                "an absolute http or https URL",
            ));
        }
        if let Some(label) = &self.charset
            && crate::decode::encoding_for_label(label).is_none()
        {
            return Err(Error::invalid_option(
                "charset",
                label,
                "a WHATWG encoding label, such as utf-8 or windows-1252",
            ));
        }
        Ok(())
    }
}
