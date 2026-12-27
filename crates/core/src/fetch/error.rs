//! Errors.

use std::fmt;

/// Why a conversion through the Oxylabs Web API, a request to it, or its setup failed.
///
/// Each kind has a stable [code](Error::code), the same in every language.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A setting has a value it cannot take.
    InvalidOption {
        /// The setting's canonical name, for example `max_requests`.
        option: &'static str,
        /// The rejected value (`***` for the key).
        value: String,
        /// What the setting accepts.
        accepted: &'static str,
    },
    /// A `.env` file holds a value the client cannot use; its code is `invalid_option`.
    DotEnv {
        /// The file.
        path: String,
        /// What is wrong with it.
        cause: String,
    },
    /// The page URL cannot be fetched; no request was made.
    InvalidUrl {
        /// The URL, without any user name or password it contained.
        url: String,
        /// Why it was refused.
        reason: &'static str,
    },
    /// The Web API answered with an error.
    Api(Box<ApiError>),
    /// The Web API did not answer in time. Such a request is never repeated: Oxylabs may
    /// still have processed it.
    Timeout {
        /// The time limit, in seconds.
        seconds: u64,
    },
    /// The Web API could not be reached: name resolution, connection, TLS or proxy.
    Network {
        /// What went wrong, and which setting to check.
        cause: String,
    },
    /// The conversion failed: an option has a value it cannot take, the input is too large, or
    /// it is binary data. The code is the conversion's own (`invalid_option`, `input_too_large`
    /// or `binary_input`).
    Conversion(crate::Error),
    /// No Oxylabs Web API key is set: [`Client::from_env`](crate::fetch::Client::from_env) found
    /// none, or a URL was to be converted without a client.
    NotConfigured,
    /// The process's limit of Web API requests was reached; no request was made.
    RequestLimit {
        /// The limit, such as `100/1h`.
        limit: String,
    },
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

    /// The stable error code: `invalid_option`, `invalid_url`, `oxylabs_api_error`,
    /// `oxylabs_timeout`, `network_error`, `fallback_not_configured`, `request_limit_reached`,
    /// or the conversion's `input_too_large` or `binary_input`.
    pub fn code(&self) -> &'static str {
        match self {
            Error::InvalidOption { .. } | Error::DotEnv { .. } => "invalid_option",
            Error::InvalidUrl { .. } => "invalid_url",
            Error::Api(_) => "oxylabs_api_error",
            Error::Timeout { .. } => "oxylabs_timeout",
            Error::Network { .. } => "network_error",
            Error::Conversion(error) => error.code(),
            Error::NotConfigured => "fallback_not_configured",
            Error::RequestLimit { .. } => "request_limit_reached",
        }
    }

    /// The HTTP status the Oxylabs Web API answered with, for an `oxylabs_api_error` (for
    /// example 401 for a rejected key, 429 for too many requests); `None` for other errors.
    pub fn status(&self) -> Option<u16> {
        match self {
            Error::Api(error) => Some(error.status()),
            _ => None,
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
            } => write!(f, "invalid {option} {value:?}: expected {accepted}"),
            Error::DotEnv { path, cause } => write!(f, "{path}: {cause}"),
            Error::InvalidUrl { url, reason } => write!(f, "cannot fetch {url:?}: {reason}"),
            Error::Api(error) => error.fmt(f),
            Error::Timeout { seconds } => write!(
                f,
                "the Oxylabs Web API did not answer within {seconds} s; rendering JavaScript can take up to 150 s"
            ),
            Error::Network { cause } => write!(f, "could not reach the Oxylabs Web API: {cause}"),
            Error::Conversion(error) => error.fmt(f),
            Error::NotConfigured => f.write_str(
                "converting a URL needs the Oxylabs Web API: set OXYLABS_WEB_API_KEY, or fetch the page yourself and convert its HTML",
            ),
            Error::RequestLimit { limit } => write!(
                f,
                "the limit of {limit} Oxylabs Web API requests was reached (set by HTM_OXYLABS_RATE_LIMIT or in code); try again later"
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Conversion(error) => Some(error),
            _ => None,
        }
    }
}

impl From<crate::Error> for Error {
    fn from(error: crate::Error) -> Error {
        Error::Conversion(error)
    }
}

/// An error answer of the Oxylabs Web API: its HTTP status and the problem details it sent.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ApiError {
    status: u16,
    title: Option<String>,
    detail: Option<String>,
    errors: Vec<FieldError>,
    request_id: Option<String>,
    body: Option<String>,
}

impl ApiError {
    pub(crate) fn new(
        status: u16,
        title: Option<String>,
        detail: Option<String>,
        errors: Vec<FieldError>,
        request_id: Option<String>,
        body: Option<String>,
    ) -> ApiError {
        ApiError {
            status,
            title,
            detail,
            errors,
            request_id,
            body,
        }
    }

    /// The HTTP status.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The machine-readable title, for example `QUOTA_EXCEEDED`.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The readable explanation.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    /// The fields of the request that were rejected.
    pub fn errors(&self) -> &[FieldError] {
        &self.errors
    }

    /// The request's id, for Oxylabs support.
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// The start of the answer (at most 500 bytes) when it was not problem details.
    pub fn body(&self) -> Option<&str> {
        self.body.as_deref()
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the Oxylabs Web API answered {}", self.status)?;
        // A success status with an answer that is no page's result is still an error.
        if (200..300).contains(&self.status) {
            f.write_str(" without a page's result")?;
        }
        if let Some(title) = &self.title {
            write!(f, " {title}")?;
        }
        if let Some(detail) = &self.detail {
            write!(f, ": {detail}")?;
        }
        for error in &self.errors {
            match (&error.pointer, &error.detail) {
                (Some(pointer), Some(detail)) => write!(f, "; {pointer}: {detail}")?,
                (Some(text), None) | (None, Some(text)) => write!(f, "; {text}")?,
                (None, None) => {}
            }
        }
        if self.status == 401 && self.detail.is_none() {
            f.write_str(": the key was not accepted; it must be a Web API key from the Oxylabs dashboard (OXYLABS_WEB_API_KEY)")?;
        }
        if let Some(body) = &self.body {
            write!(f, ": {body}")?;
        }
        if let Some(id) = &self.request_id {
            write!(f, " (request {id})")?;
        }
        Ok(())
    }
}

/// One rejected field of a request.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FieldError {
    pointer: Option<String>,
    detail: Option<String>,
}

impl FieldError {
    pub(crate) fn new(pointer: Option<String>, detail: Option<String>) -> FieldError {
        FieldError { pointer, detail }
    }

    /// Where in the request, as a JSON pointer, for example `#/url`.
    pub fn pointer(&self) -> Option<&str> {
        self.pointer.as_deref()
    }

    /// What is wrong with it.
    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
}
