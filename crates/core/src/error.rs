//! Errors.

use std::fmt;

/// Why a conversion returned no result.
///
/// Broken HTML is never an error. Only invalid options, exceeded limits and input that is not
/// text are; each kind has a stable [code](Error::code), the same in every language.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// An option has a value it cannot take.
    InvalidOption {
        /// The option's canonical name.
        option: &'static str,
        /// The rejected value.
        value: String,
        /// What the option accepts.
        accepted: &'static str,
    },
    /// The input is larger than `max_input_bytes`.
    InputTooLarge {
        /// The input's size in bytes.
        size: u64,
        /// The limit in bytes.
        limit: u64,
    },
    /// The input is binary data, not HTML: a page saved still compressed, an image or a PDF.
    /// Nothing is converted.
    BinaryInput,
}

impl Error {
    pub(crate) fn invalid_option(
        option: &'static str,
        value: &str,
        accepted: &'static str,
    ) -> Error {
        Error::InvalidOption {
            option,
            value: value.to_owned(),
            accepted,
        }
    }

    /// The stable error code: `invalid_option`, `input_too_large` or `binary_input`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::InvalidOption { .. } => "invalid_option",
            Error::InputTooLarge { .. } => "input_too_large",
            Error::BinaryInput => "binary_input",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidOption {
                option,
                value,
                accepted,
            } => {
                write!(f, "invalid {option} {value:?}: expected {accepted}")
            }
            Error::InputTooLarge { size, limit } => write!(
                f,
                "the input is {size} bytes, more than max_input_bytes ({limit}); raise the limit or pass less input"
            ),
            Error::BinaryInput => f.write_str(
                "the input is binary data, such as a compressed file, an image or a PDF; pass the page's raw HTML",
            ),
        }
    }
}

impl std::error::Error for Error {}
