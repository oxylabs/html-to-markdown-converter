//! The Oxylabs Web API (the `fetch` feature): converting URLs, and fetching pages again whose
//! HTML is not their content. This is the only code of the converter that uses the network.
//!
//! A [`Client`] holds the key and the Web API's settings. [`Client::convert`] converts HTML
//! like [`convert`](crate::convert), and fetches the page again through the
//! [Oxylabs Web API](https://oxylabs.io/products/web-api) when the HTML is not the page's
//! content (an empty page, a JavaScript shell, or a verification, access-denied or rate-limit
//! page). [`Client::convert_url`] fetches and converts a URL. [`FetchOptions`] choose
//! JavaScript, the country, the most requests and a time limit; [`Client::with_fetch_options`]
//! sets them. Every request is paid for, so only the client's methods make requests, at most
//! three per call, and a URL is checked before any request (no local or private addresses, no
//! credentials).
//!
//! ```rust,no_run
//! use html_to_markdown_converter::Options;
//! use html_to_markdown_converter::fetch::{Client, Error, FetchOptions, JsRender};
//!
//! fn main() -> Result<(), Error> {
//!     // The key from OXYLABS_WEB_API_KEY, also read from a .env file.
//!     let client = Client::from_env()?;
//!
//!     // Fetch the page again only when the HTML is not its content.
//!     let options = Options::new().with_url("https://example.com/news");
//!     let conversion = client.convert("<title>Access denied</title>", &options)?;
//!     println!("{conversion}");
//!
//!     // Or fetch and convert a URL directly, here with JavaScript rendered.
//!     let rendered = client.with_fetch_options(FetchOptions::new().with_js_render(JsRender::Always));
//!     let page = rendered.convert_url("https://example.com/news", &Options::new())?;
//!     println!("{} ({} requests)", page.markdown(), page.source().requests());
//!     Ok(())
//! }
//! ```
//!
//! The key is sent only in the `Authorization` header and never printed: not in errors, `Debug`
//! output or log records. An error answer that echoes it, as sent, escaped in JSON or
//! percent-encoded, shows `***` instead. Turning on the `fetch` feature caps the program's
//! logging below `trace`, where the HTTP library would log the bytes it sends.

mod api;
mod client;
mod error;
mod escapes;
mod fallback;
mod key;
mod limit;
pub(crate) mod target;
mod transport;

#[doc(hidden)]
pub mod __private;

#[cfg(test)]
mod fallback_tests;
#[cfg(test)]
pub(crate) mod mock;
#[cfg(test)]
mod tests;

#[cfg(feature = "cli")]
pub(crate) use client::country;
pub use client::{Client, ClientBuilder, DEFAULT_BASE_URL, DEFAULT_TIMEOUT, Scrape, ScrapeRequest};
pub use error::{ApiError, Error, FieldError};
#[cfg(feature = "cli")]
pub(crate) use fallback::{Failure, Kept, fetch_page_with, still_unusable};
pub use fallback::{FetchOptions, FetchedPage, JsRender};
pub use key::ApiKey;
pub use limit::RateLimit;

// The public types can be shared between threads.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Client>();
    shared::<ClientBuilder>();
    shared::<ScrapeRequest>();
    shared::<Scrape>();
    shared::<Error>();
    shared::<FetchOptions>();
    shared::<JsRender>();
    shared::<FetchedPage>();
    shared::<RateLimit>();
    shared::<ApiKey>();
};
