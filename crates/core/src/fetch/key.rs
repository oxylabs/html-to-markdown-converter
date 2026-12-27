//! The API key, which is never printed.

use std::fmt;

use crate::fetch::Error;

/// An Oxylabs Web API key.
///
/// It is never shown: `Debug` prints `ApiKey(***)`, there is no `Display`, and errors never
/// contain it.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Takes a key, for example the value of `OXYLABS_WEB_API_KEY`. Surrounding white space is
    /// removed.
    ///
    /// # Errors
    ///
    /// `invalid_option` if the key is empty or holds anything but printable ASCII inside it
    /// (white space, control characters, other letters), which a request header cannot carry;
    /// the key itself is not part of the message.
    pub fn new(key: impl Into<String>) -> Result<ApiKey, Error> {
        ApiKey::named(key, "oxylabs_api_key")
    }

    /// [`ApiKey::new`], with the errors naming the key as `name`, such as the variable it was
    /// read from.
    pub(crate) fn named(key: impl Into<String>, name: &'static str) -> Result<ApiKey, Error> {
        let key = key.into();
        let trimmed = key.trim();
        if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::invalid_option(
                name,
                "***",
                "a Web API key from the Oxylabs dashboard, without spaces",
            ));
        }
        Ok(ApiKey(trimmed.to_owned()))
    }

    /// A key that skips the checks, for tests of what the transport refuses.
    #[cfg(test)]
    pub(crate) fn unchecked(key: &str) -> ApiKey {
        ApiKey(key.to_owned())
    }

    pub(crate) fn secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_key() {
        let key = ApiKey::new("  secret-key-123  ").unwrap();
        assert_eq!(format!("{key:?}"), "ApiKey(***)");
        assert_eq!(key.secret(), "secret-key-123");
    }

    #[test]
    fn empty_and_spaced_keys_are_refused_without_echoing_them() {
        for bad in [
            "",
            "   ",
            "two words",
            "line\nbreak",
            "tab\there",
            "k\u{e9}y",
        ] {
            let error = ApiKey::new(bad).unwrap_err();
            assert_eq!(error.code(), "invalid_option");
            let text = error.to_string();
            assert!(text.contains("oxylabs_api_key"), "{text}");
            assert!(!text.contains("words") && !text.contains("break"), "{text}");
        }
    }
}
