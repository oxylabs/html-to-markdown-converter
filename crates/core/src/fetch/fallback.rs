//! Fetching through the Oxylabs Web API: URLs converted, and pages whose HTML is not their
//! content fetched again.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use crate::{self as core, Conversion, Options, Source, Verdict, Warning, WarningCode};
use url::Host;

use crate::fetch::client::{TIMEOUT_RANGE, Tally};
use crate::fetch::{Client, DEFAULT_BASE_URL, Error, ScrapeRequest, escapes, target};
use crate::stop::{Never, Stop};

/// The most requests a call makes, repeats and escalation included.
const MAX_REQUESTS: u32 = 3;

/// How [`Client::convert`] and [`Client::refetch`] name the URL option in their messages.
/// Their switch name is never shown: the call itself turns refetching on, and a client always
/// has a key.
const RUST_NAMES: Names = Names {
    switch: "Client::refetch",
    url: "Options::with_url",
};

/// Whether the Oxylabs Web API renders a page's JavaScript before it returns the HTML.
/// Rendering is slower (up to 150 seconds a request) and costs more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum JsRender {
    /// As the page needs it: the first request renders JavaScript for a JavaScript shell, and a
    /// page that is still nearly empty is fetched once more with it.
    #[default]
    Auto,
    /// On every request.
    Always,
    /// On no request.
    Never,
}

impl From<bool> for JsRender {
    /// `true` is [`JsRender::Always`], `false` is [`JsRender::Never`].
    fn from(on: bool) -> JsRender {
        if on {
            JsRender::Always
        } else {
            JsRender::Never
        }
    }
}

/// How a client fetches a page through the Oxylabs Web API: JavaScript, the country, the most
/// requests and a time limit. [`FetchOptions::new`] lets the page decide JavaScript and the
/// country, and allows 3 requests with no time limit of its own. A client uses them for all
/// its conversions; [`Client::with_fetch_options`] gives a client other ones.
///
/// ```
/// use std::time::Duration;
/// use html_to_markdown_converter::fetch::{FetchOptions, JsRender};
///
/// let fetch = FetchOptions::new()
///     .with_js_render(JsRender::Always)
///     .with_location("DE")
///     .with_max_requests(2)
///     .with_time_limit(Duration::from_secs(60));
/// assert_eq!(fetch.js_render(), JsRender::Always);
/// assert_eq!(fetch.location(), Some("DE"));
/// assert_eq!(fetch.max_requests(), 2);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FetchOptions {
    js_render: JsRender,
    location: Option<String>,
    max_requests: u32,
    time_limit: Option<Duration>,
}

impl Default for FetchOptions {
    fn default() -> FetchOptions {
        FetchOptions::new()
    }
}

impl FetchOptions {
    /// JavaScript and the country as the page needs them; at most 3 requests; no time limit
    /// but each request's own.
    pub fn new() -> FetchOptions {
        FetchOptions {
            js_render: JsRender::Auto,
            location: None,
            max_requests: MAX_REQUESTS,
            time_limit: None,
        }
    }

    /// Whether Oxylabs renders JavaScript (default [`JsRender::Auto`]).
    #[must_use]
    pub fn with_js_render(mut self, js_render: JsRender) -> FetchOptions {
        self.js_render = js_render;
        self
    }

    /// Fetches the page from this country (a two-letter code such as `DE`) on every request.
    /// When it is not set, a page on a country's domain (such as `.de`) that is still nearly
    /// empty is fetched once more from that country.
    #[must_use]
    pub fn with_location(mut self, code: impl Into<String>) -> FetchOptions {
        self.location = Some(code.into());
        self
    }

    /// At most this many requests per call, repeats and escalation included: 1 to 3.
    #[must_use]
    pub fn with_max_requests(mut self, requests: u32) -> FetchOptions {
        self.max_requests = requests;
        self
    }

    /// At most this long per call, from 1 second to 1 hour: each request's time limit is cut
    /// to what is left. The first request of each step (the plain request, the one with
    /// JavaScript, the one from the page's country) may start with whatever time is left; a
    /// repeat of a request that failed starts only with at least 1 second left. Without it,
    /// only each request's own limit applies
    /// ([`ClientBuilder::timeout`](crate::fetch::ClientBuilder::timeout)).
    #[must_use]
    pub fn with_time_limit(mut self, limit: Duration) -> FetchOptions {
        self.time_limit = Some(limit);
        self
    }

    /// Whether Oxylabs renders JavaScript.
    pub fn js_render(&self) -> JsRender {
        self.js_render
    }

    /// The country every request comes from.
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// The most requests per call.
    pub fn max_requests(&self) -> u32 {
        self.max_requests
    }

    /// The time limit of a call.
    pub fn time_limit(&self) -> Option<Duration> {
        self.time_limit
    }

    /// Checks the values that the types alone cannot, before any request: `invalid_option` for
    /// a request count outside 1 to 3, a country code that is not one, or a time limit outside
    /// one hour.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        if !(1..=MAX_REQUESTS).contains(&self.max_requests) {
            return Err(Error::invalid_option(
                "max_requests",
                &self.max_requests.to_string(),
                "a number of requests from 1 to 3",
            ));
        }
        if let Some(code) = &self.location {
            crate::fetch::client::country(code)?;
        }
        if let Some(limit) = self.time_limit
            && !TIMEOUT_RANGE.contains(&limit)
        {
            return Err(Error::invalid_option(
                "time_limit",
                &format!("{limit:?}"),
                "a duration from 1 second to 1 hour",
            ));
        }
        Ok(())
    }
}

/// How a surface's messages name its refetch switch and its URL option, such as `--refetch`
/// and `--url` on the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Names {
    /// The switch that turns refetching on, such as `--refetch` or `refetch=True`.
    pub switch: &'static str,
    /// The option that gives the page's URL, such as `--url`.
    pub url: &'static str,
}

impl Client {
    /// Converts HTML as [`convert`](crate::convert) does, and when the HTML is not the page's
    /// content, fetches the page again through the Oxylabs Web API ([`Client::refetch`]).
    /// HTML that shows its content is converted without a request. `options` should have the
    /// page's [`url`](Options::url): without it, nothing can be fetched.
    ///
    /// ```no_run
    /// use html_to_markdown_converter::Options;
    /// use html_to_markdown_converter::fetch::Client;
    ///
    /// let client = Client::from_env()?;
    /// let options = Options::new().with_url("https://example.com/news");
    /// let conversion = client.convert("<title>Access denied</title>", &options)?;
    /// println!("{conversion}");
    /// # Ok::<(), html_to_markdown_converter::fetch::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// The conversion's errors (`invalid_option`, `input_too_large`, `binary_input`), and
    /// `invalid_option` for this client's fetch options. A failed fetch is not an error
    /// ([`Client::refetch`]).
    ///
    /// # Panics
    ///
    /// Never.
    pub fn convert(&self, html: &str, options: &Options) -> Result<Conversion, Error> {
        self.fetch.validate()?;
        let conversion = core::convert(html, options)?;
        Ok(refetched(
            conversion,
            options,
            Some(self),
            &self.fetch,
            RUST_NAMES,
        ))
    }

    /// [`Client::convert`] for HTML bytes of unknown encoding, as
    /// [`convert_bytes`](crate::convert_bytes) reads them.
    ///
    /// # Errors
    ///
    /// As [`Client::convert`].
    ///
    /// # Panics
    ///
    /// Never.
    pub fn convert_bytes(&self, html: &[u8], options: &Options) -> Result<Conversion, Error> {
        self.fetch.validate()?;
        let conversion = core::convert_bytes(html, options)?;
        Ok(refetched(
            conversion,
            options,
            Some(self),
            &self.fetch,
            RUST_NAMES,
        ))
    }

    /// Fetches `url` through the Oxylabs Web API and converts the page with `options`. Asking
    /// for a URL is consent enough: a call makes 1 to [`FetchOptions::max_requests`] paid
    /// requests, rendering JavaScript and then fetching from the country of the page's domain
    /// while the page stays empty. The page's URL and HTTP status are the fetch's, so
    /// [`Options::with_url`] and [`Options::with_http_status`] are not used.
    ///
    /// ```no_run
    /// use html_to_markdown_converter::Options;
    /// use html_to_markdown_converter::fetch::Client;
    ///
    /// let client = Client::from_env()?;
    /// let page = client.convert_url("https://sandbox.oxylabs.io/products/1", &Options::new())?;
    /// println!("{page}");
    /// # Ok::<(), html_to_markdown_converter::fetch::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `invalid_url` for a URL that cannot be fetched (local and private addresses, user names
    /// and passwords); `invalid_option` for `options` or this client's fetch options; the
    /// request's errors (`oxylabs_api_error`, `oxylabs_timeout`, `network_error`,
    /// `request_limit_reached`); the conversion's errors. No request is made when the URL or
    /// the options are invalid.
    ///
    /// # Panics
    ///
    /// Never.
    pub fn convert_url(&self, url: &str, options: &Options) -> Result<Conversion, Error> {
        self.fetch_url(url, options)
            .map(FetchedPage::into_conversion)
    }

    /// [`Client::convert_url`], keeping the HTML of the page that was converted, for a caller
    /// that saves it or converts it again.
    ///
    /// # Errors
    ///
    /// As [`Client::convert_url`].
    ///
    /// # Panics
    ///
    /// Never.
    pub fn fetch_url(&self, url: &str, options: &Options) -> Result<FetchedPage, Error> {
        fetch_page(self, url, options, &self.fetch)
    }

    /// Fetches the page of `conversion` again through the Oxylabs Web API when its HTML is not
    /// the page's content (an empty page, a JavaScript shell, or a verification, access-denied
    /// or rate-limit page: [`Signals::refetch`](crate::Signals::refetch)), and converts it with
    /// `options`: the options `conversion` was made with, whose [`url`](Options::url) is the
    /// page to fetch. Any other conversion comes back as it is, without a request.
    /// [`Client::convert`] converts and refetches in one call.
    ///
    /// The result says what happened: `fetched_via_oxylabs` with the request id when the page
    /// was fetched (its [source](Conversion::source) is `oxylabs`, and its metadata and base URL
    /// are those of the fetched page), or why it was not (`fallback_no_url`,
    /// `fallback_failed`). A failed fetch is not an error: the result is then `conversion`,
    /// with the reason.
    ///
    /// # Errors
    ///
    /// `invalid_option` for this client's fetch options; no request is made then.
    ///
    /// # Panics
    ///
    /// Never.
    pub fn refetch(&self, conversion: Conversion, options: &Options) -> Result<Conversion, Error> {
        self.fetch.validate()?;
        Ok(refetched(
            conversion,
            options,
            Some(self),
            &self.fetch,
            RUST_NAMES,
        ))
    }
}

/// Checks a URL conversion before anything is paid for: the URL, then the fetch options, then
/// the conversion options, so a call that cannot be made says why, with or without a key.
pub(super) fn checked(url: &str, options: &Options, fetch: &FetchOptions) -> Result<(), Error> {
    target::check(url)?;
    fetch.validate()?;
    options.validate()?;
    Ok(())
}

/// Fetches `url` through `client` with `fetch` and converts it, keeping the HTML: what
/// [`Client::fetch_url`] does with the client's own fetch options.
pub(super) fn fetch_page(
    client: &Client,
    url: &str,
    options: &Options,
    fetch: &FetchOptions,
) -> Result<FetchedPage, Error> {
    fetch_page_with(client, url, options, fetch, Never, None).map_err(Failure::into_error)
}

/// A page as the Web API gave it, before it is converted: its bytes, as
/// [`FetchedPage::html`] gives them, and what the answer said about it.
#[cfg_attr(
    not(feature = "cli"),
    expect(
        dead_code,
        reason = "read only by the MCP server, which keeps fetched pages"
    )
)]
pub(crate) struct Kept<'a> {
    pub(crate) html: &'a [u8],
    pub(crate) final_url: &'a str,
    pub(crate) status_code: Option<u16>,
    pub(crate) request_id: Option<&'a str>,
}

/// Called with each page fetched, before it is converted, so a caller can keep the page it
/// paid for even when the conversion does not end.
pub(crate) type Keep<'a> = Option<&'a dyn Fn(Kept<'_>)>;

/// Why fetching a page gave no page: an error, or the caller's request to stop.
pub(crate) enum Failure<H> {
    Error(Error),
    Halted(H),
}

impl<H> From<Error> for Failure<H> {
    fn from(error: Error) -> Failure<H> {
        Failure::Error(error)
    }
}

impl<H> From<crate::Error> for Failure<H> {
    fn from(error: crate::Error) -> Failure<H> {
        Failure::Error(error.into())
    }
}

impl Failure<Infallible> {
    /// The error; a fetch that never stops has no other failure.
    fn into_error(self) -> Error {
        match self {
            Failure::Error(error) => error,
            Failure::Halted(never) => match never {},
        }
    }
}

/// [`fetch_page`], which hands each page fetched to `keep` before converting it, makes no
/// further request once `stop` is set, and ends its conversion early then.
pub(crate) fn fetch_page_with<S: Stop>(
    client: &Client,
    url: &str,
    options: &Options,
    fetch: &FetchOptions,
    stop: S,
    keep: Keep<'_>,
) -> Result<FetchedPage, Failure<S::Halt>> {
    checked(url, options, fetch)?;
    let mut fetched = ladder(client, url, None, options, fetch, stop, keep)?;
    let html = std::mem::take(&mut fetched.html);
    let status_code = fetched.status_code;
    Ok(FetchedPage {
        conversion: fetched.into_conversion(),
        html,
        status_code,
    })
}

/// The conversion when refetching was asked for: the page fetched again when its HTML is not
/// the page's content, or `conversion` with a warning saying why it was not (no `client` means
/// no key is set).
pub(super) fn refetched(
    conversion: Conversion,
    options: &Options,
    client: Option<&Client>,
    fetch: &FetchOptions,
    names: Names,
) -> Conversion {
    if !conversion.signals().refetch() {
        return conversion;
    }
    let Some(client) = client else {
        let message = "refetching is on, but no Oxylabs Web API key is set: set OXYLABS_WEB_API_KEY to refetch the page".to_owned();
        return noted(conversion, WarningCode::FallbackNotConfigured, message);
    };
    let Some(url) = options.url() else {
        let message = format!(
            "pass the page's URL ({}) to refetch it through the Oxylabs Web API",
            names.url
        );
        return noted(conversion, WarningCode::FallbackNoUrl, message);
    };
    let verdict = conversion.signals().verdict();
    match ladder(client, url, Some(verdict), options, fetch, Never, None)
        .map_err(Failure::into_error)
    {
        Ok(fetched) => fetched.into_conversion(),
        Err(error) => {
            let message = format!(
                "refetching the page through the Oxylabs Web API failed: {error}; this is the conversion of the given HTML"
            );
            noted(conversion, WarningCode::FallbackFailed, message)
        }
    }
}

/// The conversion when refetching was not asked for: when its HTML is not the page's content,
/// a warning says how to get the page, naming the surface's switch.
pub(super) fn advised(conversion: Conversion, names: Names) -> Conversion {
    if !conversion.signals().refetch() {
        return conversion;
    }
    let message = format!(
        "fetch the page again yourself, or refetch it through the Oxylabs Web API with {} (it needs OXYLABS_WEB_API_KEY)",
        names.switch
    );
    noted(conversion, WarningCode::FallbackNotConfigured, message)
}

/// `conversion` with its `content_unusable` warning cut to what the HTML looks like (the new
/// warning says what to do instead), and a warning `code` with `message`.
fn noted(conversion: Conversion, code: WarningCode, message: String) -> Conversion {
    let conversion = match first_part(&conversion) {
        Some(warning) => conversion.with_warning(warning),
        None => conversion,
    };
    conversion.with_warning(Warning::new(code, message, 1))
}

/// A page fetched through the Oxylabs Web API by [`Client::fetch_url`]: its conversion and its
/// HTML.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FetchedPage {
    conversion: Conversion,
    html: Vec<u8>,
    status_code: Option<u16>,
}

impl FetchedPage {
    /// The conversion, as [`Client::convert_url`] returns it.
    pub fn conversion(&self) -> &Conversion {
        &self.conversion
    }

    /// The conversion, taken out.
    pub fn into_conversion(self) -> Conversion {
        self.conversion
    }

    /// The HTML that was converted, as bytes that read the same way again: the page's own
    /// bytes when they are not in UTF-8; otherwise UTF-8, starting with a byte-order mark when
    /// the page (or the `charset` option) names another encoding, since the Web API gave the
    /// page as text.
    pub fn html(&self) -> &[u8] {
        &self.html
    }

    /// The HTTP status the page's server answered with, when the Web API reported it.
    pub fn status_code(&self) -> Option<u16> {
        self.status_code
    }

    /// The conversion and the HTML, taken out.
    pub fn into_parts(self) -> (Conversion, Vec<u8>) {
        (self.conversion, self.html)
    }
}

/// The `content_unusable` warning cut to what the HTML looks like, without the advice after
/// its `;`.
fn first_part(conversion: &Conversion) -> Option<Warning> {
    let warning = conversion
        .warnings()
        .iter()
        .find(|w| w.code() == WarningCode::ContentUnusable)?;
    let message = warning.message();
    let first = message.split_once("; ").map_or(message, |(first, _)| first);
    Some(Warning::new(
        WarningCode::ContentUnusable,
        first.to_owned(),
        warning.count(),
    ))
}

/// The conversion of a fetched page, with its `content_unusable` warning, if any, saying that
/// the page is still not its content after fetching it, without the advice to fetch it again.
pub(crate) fn still_unusable(conversion: Conversion) -> Conversion {
    let Some(what) = first_part(&conversion) else {
        return conversion;
    };
    let message = format!(
        "{}, even after fetching it through the Oxylabs Web API",
        what.message()
    );
    conversion.with_warning(Warning::new(
        WarningCode::ContentUnusable,
        message,
        what.count(),
    ))
}

/// A page fetched and converted.
struct Fetched {
    conversion: Conversion,
    /// The HTML that was converted, as bytes.
    html: Vec<u8>,
    status_code: Option<u16>,
    final_url: String,
    request_id: Option<String>,
    requests: u32,
    /// The Web API's address, when it is not [`DEFAULT_BASE_URL`]: a `.env` file may have set
    /// it, so the result says where the page came from; and whether `OXYLABS_BASE_URL` set it.
    address: Option<(String, bool)>,
    /// Why the later requests that failed did: the page is the one an earlier request got.
    failed: Vec<String>,
}

impl Fetched {
    /// The conversion of the fetched page, saying so when it is still unusable.
    fn into_conversion(self) -> Conversion {
        let mut conversion = self.conversion;
        if !self.failed.is_empty() {
            // One warning per code: the failures in the order of the requests.
            let count = self.failed.len() as u64;
            conversion = conversion.with_warning(Warning::new(
                WarningCode::FallbackFailed,
                self.failed.join("; "),
                count,
            ));
        }
        conversion = still_unusable(conversion);
        let requests = match self.requests {
            1 => "1 request".to_owned(),
            n => format!("{n} requests"),
        };
        let request_id = match &self.request_id {
            Some(id) => format!(", request {id}"),
            None => String::new(),
        };
        let at = match &self.address {
            Some((address, true)) => format!(" at {address}, set by OXYLABS_BASE_URL"),
            Some((address, false)) => format!(" at {address}"),
            None => String::new(),
        };
        let message = format!(
            "the page was fetched through the Oxylabs Web API{at}: {} ({requests}{request_id})",
            self.final_url
        );
        conversion
            .with_source(Source::fetched(
                &self.final_url,
                self.request_id,
                self.requests,
            ))
            .with_warning(Warning::new(WarningCode::FetchedViaOxylabs, message, 1))
    }
}

/// Fetches `url` in steps: a plain request (with JavaScript when the given HTML was
/// a JavaScript shell); while the page stays nearly empty, once with JavaScript, then once from
/// the country of its domain; at most `fetch`'s number of requests, within its time limit.
fn ladder<S: Stop>(
    client: &Client,
    url: &str,
    given: Option<Verdict>,
    options: &Options,
    fetch: &FetchOptions,
    stop: S,
    keep: Keep<'_>,
) -> Result<Fetched, Failure<S::Halt>> {
    let url = target::check(url)?;
    let call = Call {
        client,
        url: &url,
        options,
        budget: fetch.max_requests,
        deadline: fetch
            .time_limit
            .and_then(|limit| Instant::now().checked_add(limit)),
        stop,
        keep,
    };
    let mut tally = Tally::default();
    let mut run_js = match fetch.js_render {
        JsRender::Always => true,
        JsRender::Never => false,
        JsRender::Auto => given == Some(Verdict::JsShell),
    };
    let location = fetch.location.as_deref();
    let mut fetched = call.fetch(run_js, location, &mut tally)?;
    if nearly_empty(&fetched)
        && !run_js
        && fetch.js_render == JsRender::Auto
        && tally.attempts < call.budget
    {
        run_js = true;
        stop.check().map_err(Failure::Halted)?;
        match call.fetch(true, location, &mut tally) {
            Ok(next) => fetched = next.after(fetched.failed),
            Err(Failure::Error(error)) => fetched
                .failed
                .push(later_failure("with JavaScript", &error)),
            Err(halted) => return Err(halted),
        }
    }
    if nearly_empty(&fetched)
        && location.is_none()
        && tally.attempts < call.budget
        && let Some(country) = country_of(&url)
    {
        let js = run_js || fetch.js_render != JsRender::Never;
        stop.check().map_err(Failure::Halted)?;
        match call.fetch(js, Some(&country), &mut tally) {
            Ok(next) => fetched = next.after(fetched.failed),
            Err(Failure::Error(error)) => fetched
                .failed
                .push(later_failure(&format!("from {country}"), &error)),
            Err(halted) => return Err(halted),
        }
    }
    fetched.requests = tally.sent;
    Ok(fetched)
}

/// The warning for a later request of a call that failed.
fn later_failure(how: &str, error: &Error) -> String {
    format!(
        "fetching the page again {how} through the Oxylabs Web API failed: {error}; this is the page an earlier request fetched"
    )
}

impl Fetched {
    /// This page, fetched after the requests whose failures are `failed`.
    fn after(mut self, mut failed: Vec<String>) -> Fetched {
        failed.append(&mut self.failed);
        self.failed = failed;
        self
    }
}

/// What stays the same for every request of a call.
struct Call<'a, S> {
    client: &'a Client,
    url: &'a str,
    options: &'a Options,
    budget: u32,
    deadline: Option<Instant>,
    stop: S,
    keep: Keep<'a>,
}

impl<S: Stop> Call<'_, S> {
    /// One scrape within what is left of the budget and the time, handed to `keep`, then
    /// converted.
    fn fetch(
        &self,
        run_js: bool,
        location: Option<&str>,
        tally: &mut Tally,
    ) -> Result<Fetched, Failure<S::Halt>> {
        let mut request = ScrapeRequest::new(self.url).with_run_js(run_js);
        if let Some(code) = location {
            request = request.with_location(code);
        }
        let left = self.budget.saturating_sub(tally.attempts);
        let scraped = self
            .client
            .scrape_counted(&request, left, self.deadline, tally)?;
        // The fetched page has its own address and status; those of the given HTML no longer
        // apply.
        let mut options = self
            .options
            .clone()
            .with_url(scraped.final_url())
            .without_http_status();
        if let Some(status) = scraped.status_code() {
            options = options.with_http_status(status);
        }
        let final_url = scraped.final_url().to_owned();
        let request_id = scraped.request_id().map(str::to_owned);
        let status_code = scraped.status_code();
        let kept = |html: &[u8]| {
            if let Some(keep) = self.keep {
                keep(Kept {
                    html,
                    final_url: &final_url,
                    status_code,
                    request_id: request_id.as_deref(),
                });
            }
        };
        let (conversion, html) = match escapes::page_bytes(scraped.html(), options.charset()) {
            Some(bytes) => {
                kept(&bytes);
                let conversion = core::convert_bytes_with(&bytes, &options, self.stop)
                    .map_err(Failure::Halted)?;
                (conversion?, bytes)
            }
            // Made into bytes before converting only for `keep`.
            None if self.keep.is_some() => {
                let bytes = escapes::text_bytes(scraped.html().to_owned(), options.charset());
                kept(&bytes);
                let conversion = core::convert_with(scraped.html(), &options, self.stop)
                    .map_err(Failure::Halted)?;
                (conversion?, bytes)
            }
            None => {
                let conversion = core::convert_with(scraped.html(), &options, self.stop)
                    .map_err(Failure::Halted)?;
                (
                    conversion?,
                    escapes::text_bytes(scraped.into_html(), options.charset()),
                )
            }
        };
        Ok(Fetched {
            conversion,
            html,
            status_code,
            final_url,
            request_id,
            requests: tally.sent,
            address: (self.client.base_url() != DEFAULT_BASE_URL).then(|| {
                (
                    self.client.base_url().to_owned(),
                    self.client.base_url_from_variable(),
                )
            }),
            failed: Vec::new(),
        })
    }
}

/// Whether the fetched page still has (almost) no content, which JavaScript or a country may
/// change: an empty page or an app shell. A short page has its content, so it is not fetched
/// again at a cost, and a block page after a fetch is not tried again either.
fn nearly_empty(fetched: &Fetched) -> bool {
    matches!(
        fetched.conversion.signals().verdict(),
        Verdict::Empty | Verdict::JsShell
    )
}

/// Two-letter domains that are used as brands, not for a country's pages.
const BRAND_DOMAINS: [&str; 15] = [
    "ac", "ai", "cc", "co", "eu", "fm", "gg", "io", "la", "ly", "me", "su", "to", "tv", "ws",
];

/// The country of a URL's top-level domain (`.de` → `DE`, `.uk` → `GB`), unless the domain is
/// used as a brand.
fn country_of(url: &str) -> Option<String> {
    let url = crate::urls::parse(url)?;
    let Some(Host::Domain(host)) = url.host() else {
        return None;
    };
    let tld = host
        .trim_end_matches('.')
        .rsplit('.')
        .next()?
        .to_ascii_lowercase();
    if tld.len() != 2
        || !tld.bytes().all(|b| b.is_ascii_alphabetic())
        || BRAND_DOMAINS.contains(&tld.as_str())
    {
        return None;
    }
    Some(if tld == "uk" {
        "GB".to_owned()
    } else {
        tld.to_ascii_uppercase()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn country_domains_give_their_country_and_brand_domains_none() {
        assert_eq!(
            country_of("https://www.example.fr/a").as_deref(),
            Some("FR")
        );
        assert_eq!(
            country_of("https://news.example.co.uk/").as_deref(),
            Some("GB")
        );
        assert_eq!(country_of("https://example.DE./").as_deref(), Some("DE"));
        for url in [
            "https://example.com/",
            "https://example.io/",
            "https://example.co/",
            "https://example.eu/",
            "https://93.184.216.34/",
        ] {
            assert_eq!(country_of(url), None, "{url}");
        }
    }
}
