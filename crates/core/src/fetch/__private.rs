//! The fetch layer as the converter's own command line and language packages use it, so that
//! every surface gives the same results and messages. Not part of the public API: it may change
//! in any release.

use crate::fetch::fallback;
use crate::fetch::{ApiKey, Client, Error, FetchOptions, FetchedPage};
use crate::{Conversion, Options};

pub use crate::fetch::fallback::Names;

/// Checks fetch options as a fetch would. The packages check them on every call, refetching or
/// not, so a mistake shows at once.
///
/// # Errors
///
/// `invalid_option` for a request count outside 1 to 3, a country code that is not one, or a
/// time limit outside one hour.
pub fn check(fetch: &FetchOptions) -> Result<(), Error> {
    fetch.validate()
}

/// [`Client::refetch`] for a surface whose user asked for refetching. Without a client (no key
/// is set) the result says that a key is needed. `names` are how messages name the surface's
/// switch and URL option.
///
/// # Errors
///
/// `invalid_option` for `fetch`.
pub fn refetch(
    conversion: Conversion,
    options: &Options,
    client: Option<&Client>,
    fetch: &FetchOptions,
    names: Names,
) -> Result<Conversion, Error> {
    fetch.validate()?;
    Ok(fallback::refetched(
        conversion, options, client, fetch, names,
    ))
}

/// The conversion for a surface whose user did not ask for refetching: when the HTML is not
/// the page's content, a warning says how to get the page, naming the surface's switch.
pub fn advise(conversion: Conversion, names: Names) -> Conversion {
    fallback::advised(conversion, names)
}

/// [`Client::convert_url`] for a surface that may have no key. The URL and the options are
/// checked first, so a call that cannot be made says why, with or without a key.
///
/// # Errors
///
/// As [`Client::convert_url`]; `fallback_not_configured` without a client.
pub fn convert_url(
    url: &str,
    options: &Options,
    client: Option<&Client>,
    fetch: &FetchOptions,
) -> Result<Conversion, Error> {
    match client {
        Some(client) => {
            fallback::fetch_page(client, url, options, fetch).map(FetchedPage::into_conversion)
        }
        None => {
            fallback::checked(url, options, fetch)?;
            Err(Error::NotConfigured)
        }
    }
}

/// The client from the environment, or with `key` and the other settings from the
/// environment, reused while the key and the variables stay the same, so connections and the
/// process's request limit carry over between calls; `None` when no key is set.
///
/// # Errors
///
/// `invalid_option` if a variable has a value the client cannot use.
pub fn reused_client(key: Option<ApiKey>) -> Result<Option<Client>, Error> {
    Client::from_env_reused(key)
}
