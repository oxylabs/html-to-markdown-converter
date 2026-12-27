//! The Web API client: settings, the scrape request, and retries.

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hasher};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use url::Host;

use crate::fetch::transport::{Failure, Reply, Transport};
use crate::fetch::{ApiKey, Error, FetchOptions, RateLimit, api, target};

/// The Web API's address.
pub const DEFAULT_BASE_URL: &str = "https://webapi.oxylabs.io";
/// How long a request may take. Oxylabs asks for at least 150 seconds: rendering JavaScript
/// can take that long.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(180);
/// The longest time limit a request or a call may have, in seconds.
const MAX_TIMEOUT_SECS: u64 = 3600;
/// The shortest and the longest time limit a request or a call may have.
pub(crate) const TIMEOUT_RANGE: std::ops::RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(MAX_TIMEOUT_SECS);

/// The variables [`Client::from_env`] reads.
const VARIABLES: [&str; 4] = [
    "OXYLABS_WEB_API_KEY",
    "OXYLABS_BASE_URL",
    "HTM_OXYLABS_TIMEOUT_SECS",
    "HTM_OXYLABS_RATE_LIMIT",
];

/// The variables a client from the environment depends on: its own and the proxy's.
pub(crate) fn watched_variables() -> impl Iterator<Item = &'static str> {
    VARIABLES
        .into_iter()
        .chain(crate::fetch::transport::proxy_variables())
}

/// Requests per scrape: the first and at most two repeats of a transient failure.
const ATTEMPTS: u32 = 3;
/// The first wait before a repeat; it doubles with each repeat, up to [`MAX_WAIT`].
const FIRST_WAIT: Duration = Duration::from_secs(1);
const MAX_WAIT: Duration = Duration::from_secs(30);
/// No request starts with less time than this left of a call's time limit.
const MIN_TIMEOUT: Duration = Duration::from_secs(1);

/// A client of the Oxylabs Web API (`POST /v1/scrape`). It is cheap to clone and can be shared
/// between threads; connections are reused.
///
/// ```
/// use std::time::Duration;
/// use html_to_markdown_converter::fetch::{ApiKey, Client};
///
/// let client = Client::builder(ApiKey::new("my-web-api-key")?)
///     .timeout(Duration::from_secs(200))
///     .build()?;
/// assert_eq!(client.timeout(), Duration::from_secs(200));
/// # Ok::<(), html_to_markdown_converter::fetch::Error>(())
/// ```
#[derive(Clone)]
pub struct Client {
    pub(crate) inner: Arc<Inner>,
    /// How this handle's conversions fetch pages ([`Client::with_fetch_options`]).
    pub(crate) fetch: FetchOptions,
}

pub(crate) struct Inner {
    key: ApiKey,
    /// The `.env` file the key was read from.
    key_file: Option<std::path::PathBuf>,
    base_url: String,
    /// Whether `OXYLABS_BASE_URL` set the address, not code.
    base_url_from_variable: bool,
    timeout: Duration,
    rate_limit: Option<Arc<RateLimit>>,
    transport: Transport,
    pause: Pause,
}

/// How the client waits before repeating a request; replaced in tests.
#[derive(Clone)]
pub(crate) struct Pause {
    /// Waits.
    pub(crate) sleep: Arc<dyn Fn(Duration) + Send + Sync>,
    /// A random number in `[0, 1)`.
    pub(crate) jitter: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl Default for Pause {
    fn default() -> Pause {
        Pause {
            sleep: Arc::new(std::thread::sleep),
            jitter: Arc::new(random_fraction),
        }
    }
}

impl Client {
    /// A client with the default address and time limit.
    ///
    /// The proxy comes from the environment, as for [`Client::from_env`]: `HTTPS_PROXY`, else
    /// `ALL_PROXY`, else `HTTP_PROXY` (or their lower-case forms), without it for the hosts in
    /// `NO_PROXY`. When that value is not an http or https proxy URL, no request is sent: each one
    /// fails with `network_error`, which names the variable. [`Client::builder`] refuses such a
    /// value when the client is built instead.
    pub fn new(key: ApiKey) -> Client {
        Client::with_settings(
            key,
            None,
            DEFAULT_BASE_URL.to_owned(),
            false,
            DEFAULT_TIMEOUT,
            None,
            Pause::default(),
        )
    }

    /// Starts a client with other settings. The proxy comes from the environment when the
    /// client is built ([`ClientBuilder::build`]), as for [`Client::new`].
    pub fn builder(key: ApiKey) -> ClientBuilder {
        ClientBuilder {
            key,
            key_file: None,
            base_url: None,
            base_url_from_variable: false,
            timeout: None,
            rate_limit: None,
            pause: Pause::default(),
        }
    }

    /// A client from the environment.
    ///
    /// - The key: `OXYLABS_WEB_API_KEY`.
    /// - The address: `OXYLABS_BASE_URL` (default `https://webapi.oxylabs.io`).
    /// - The time limit: `HTM_OXYLABS_TIMEOUT_SECS` (default 180).
    /// - A limit on requests across the process: `HTM_OXYLABS_RATE_LIMIT`, such as
    ///   `100/1h` (default none), for long-running processes such as servers.
    ///
    /// When the key is unset or empty, it is looked up in a `.env` file: the one in the current
    /// directory, or else in the nearest parent directory that has one, as `dotenv` tools do; a
    /// `.env` found that is not a regular file or cannot be read is an `invalid_option` error,
    /// but a directory named `.env` (such as a Python virtual environment) is no settings file.
    /// The address comes from where the key came from: from that file only when the key did, and
    /// from the environment only when the key did. Only `OXYLABS_` variables are read from the
    /// file. The proxy comes from `HTTPS_PROXY`, else `ALL_PROXY`, else `HTTP_PROXY` (or their
    /// lower-case forms), without it for the hosts in `NO_PROXY`; a value that is not an http or
    /// https proxy URL is an `invalid_option` error.
    ///
    /// A program that also works without a key can tell that case apart:
    ///
    /// ```no_run
    /// use html_to_markdown_converter::fetch::{Client, Error};
    ///
    /// let client = match Client::from_env() {
    ///     Ok(client) => Some(client),
    ///     Err(Error::NotConfigured) => None,
    ///     Err(error) => return Err(error),
    /// };
    /// # let _ = client;
    /// # Ok::<(), Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `fallback_not_configured` ([`Error::NotConfigured`]) when no key is set;
    /// `invalid_option` if a variable has a value the client cannot use.
    ///
    /// # Panics
    ///
    /// Never.
    pub fn from_env() -> Result<Client, Error> {
        Client::from_env_if_set()?.ok_or(Error::NotConfigured)
    }

    /// [`Client::from_env`], with `None` when no key is set: for the command line and the MCP
    /// server, which work without one.
    ///
    /// # Errors
    ///
    /// `invalid_option` if a variable has a value the client cannot use.
    pub(crate) fn from_env_if_set() -> Result<Option<Client>, Error> {
        let dotenv = dotenv()?;
        Client::from_settings(
            |name| std::env::var(name).ok(),
            dotenv
                .as_ref()
                .map(|(path, text)| (path.as_path(), text.as_str())),
        )
    }

    /// A client with this key and the other settings of [`Client::from_env`]: for a key passed
    /// in explicitly. The `.env` file is not read: with the key given, nothing comes from it.
    ///
    /// # Errors
    ///
    /// `invalid_option` if a variable has a value the client cannot use.
    ///
    /// # Panics
    ///
    /// Never.
    pub(crate) fn from_env_with_key(key: ApiKey) -> Result<Client, Error> {
        let secret = key.secret().to_owned();
        let env = |name: &str| match name {
            "OXYLABS_WEB_API_KEY" => Some(secret.clone()),
            _ => std::env::var(name).ok(),
        };
        // The key is set, so a client always comes back.
        Client::from_settings(env, None)?.ok_or(Error::NotConfigured)
    }

    /// The client of [`Client::from_env`] (or of [`Client::from_env_with_key`] when `key` is
    /// given), reused while the key and the variables stay the same, so connections and the
    /// limit on requests across the process carry over between calls. For callers that look
    /// the client up on every call, such as the language packages.
    ///
    /// # Errors
    ///
    /// As [`Client::from_env`].
    ///
    /// # Panics
    ///
    /// Never.
    pub(crate) fn from_env_reused(key: Option<ApiKey>) -> Result<Option<Client>, Error> {
        type Settings = Vec<Option<String>>;
        static LAST: Mutex<Option<(Settings, Option<Client>)>> = Mutex::new(None);
        let settings: Settings = std::iter::once(key.as_ref().map(|key| key.secret().to_owned()))
            .chain(watched_variables().map(|name| std::env::var(name).ok()))
            // The `.env` file counts only when no key is given, as only then is it read.
            .chain(std::iter::once(match key {
                Some(_) => None,
                None => dotenv()?.map(|(_, text)| text),
            }))
            .collect();
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((seen, client)) = &*last
            && *seen == settings
        {
            return Ok(client.clone());
        }
        let client = match key {
            Some(key) => Some(Client::from_env_with_key(key)?),
            None => Client::from_env_if_set()?,
        };
        *last = Some((settings, client.clone()));
        Ok(client)
    }

    /// [`Client::from_env`] with the variables looked up by `env` and the `.env` file given (its
    /// path and text).
    pub(crate) fn from_settings(
        env: impl Fn(&str) -> Option<String>,
        dotenv: Option<(&std::path::Path, &str)>,
    ) -> Result<Option<Client>, Error> {
        let file = dotenv
            .map(|(_, text)| read_dotenv(text))
            .unwrap_or_default();
        let set = |value: &String| !value.trim().is_empty();
        let from_env = |name: &str| env(name).filter(set);
        let from_file = |name: &str| {
            file.iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .filter(set)
        };
        // The address comes from where the key came from: a `.env` file never sends a key set
        // in the environment to an address of its own, nor the other way round.
        let (key, url, file_path) = match from_env("OXYLABS_WEB_API_KEY") {
            Some(key) => (key, from_env("OXYLABS_BASE_URL"), None),
            None => match from_file("OXYLABS_WEB_API_KEY") {
                Some(key) => (
                    key,
                    from_file("OXYLABS_BASE_URL"),
                    dotenv.map(|(path, _)| path),
                ),
                None => return Ok(None),
            },
        };
        // A value from the file is wrong in the file, which the error names.
        let in_file = |error: Error| match file_path {
            Some(path) => Error::DotEnv {
                path: path.display().to_string(),
                cause: error.to_string(),
            },
            None => error,
        };
        // Named as the variables they came from.
        if let Some(url) = &url {
            named_base_url(url, "OXYLABS_BASE_URL").map_err(in_file)?;
        }
        let mut builder =
            Client::builder(ApiKey::named(key, "OXYLABS_WEB_API_KEY").map_err(in_file)?);
        builder.key_file = file_path.map(std::path::Path::to_path_buf);
        if let Some(url) = url {
            builder = builder.base_url(url);
            builder.base_url_from_variable = true;
        }
        if let Some(secs) = env("HTM_OXYLABS_TIMEOUT_SECS").filter(|v| !v.trim().is_empty()) {
            let Ok(secs) = secs.trim().parse::<u64>() else {
                return Err(Error::invalid_option(
                    "HTM_OXYLABS_TIMEOUT_SECS",
                    &secs,
                    "a whole number of seconds from 1 to 3600",
                ));
            };
            // Checked here, in seconds, so the message names the variable and its value.
            if !(1..=MAX_TIMEOUT_SECS).contains(&secs) {
                return Err(Error::invalid_option(
                    "HTM_OXYLABS_TIMEOUT_SECS",
                    &secs.to_string(),
                    "a whole number of seconds from 1 to 3600",
                ));
            }
            builder = builder.timeout(Duration::from_secs(secs));
        }
        if let Some(limit) = env("HTM_OXYLABS_RATE_LIMIT").filter(|v| !v.trim().is_empty()) {
            let limit = RateLimit::parse(&limit).map_err(|_| {
                Error::invalid_option(
                    "HTM_OXYLABS_RATE_LIMIT",
                    &limit,
                    "requests per time, such as 100/1h (units s, m, h)",
                )
            })?;
            builder = builder.rate_limit(limit);
        }
        builder.build().map(Some)
    }

    fn with_settings(
        key: ApiKey,
        key_file: Option<std::path::PathBuf>,
        base_url: String,
        base_url_from_variable: bool,
        timeout: Duration,
        rate_limit: Option<Arc<RateLimit>>,
        pause: Pause,
    ) -> Client {
        Client {
            inner: Arc::new(Inner {
                key,
                key_file,
                base_url,
                base_url_from_variable,
                timeout,
                rate_limit,
                transport: Transport::new(
                    timeout,
                    crate::fetch::transport::proxy_from(|name| std::env::var(name).ok()),
                ),
                pause,
            }),
            fetch: FetchOptions::new(),
        }
    }

    /// This client with other fetch options for its conversions ([`Client::convert`],
    /// [`Client::convert_url`] and the others): JavaScript, the country, the most requests and
    /// a time limit. The copy is cheap and shares this client's connections, key and request
    /// limit; this client keeps its own options.
    ///
    /// ```
    /// use html_to_markdown_converter::fetch::{ApiKey, Client, FetchOptions, JsRender};
    ///
    /// let client = Client::new(ApiKey::new("my-web-api-key")?);
    /// let german = client.with_fetch_options(
    ///     FetchOptions::new().with_location("DE").with_js_render(JsRender::Always),
    /// );
    /// assert_eq!(german.fetch_options().location(), Some("DE"));
    /// assert_eq!(client.fetch_options(), &FetchOptions::new());
    /// # Ok::<(), html_to_markdown_converter::fetch::Error>(())
    /// ```
    #[must_use]
    pub fn with_fetch_options(&self, fetch: FetchOptions) -> Client {
        Client {
            inner: Arc::clone(&self.inner),
            fetch,
        }
    }

    /// The fetch options this client's conversions use.
    pub fn fetch_options(&self) -> &FetchOptions {
        &self.fetch
    }

    /// Whether `OXYLABS_BASE_URL` (in the environment or the `.env` file) set the address.
    pub(crate) fn base_url_from_variable(&self) -> bool {
        self.inner.base_url_from_variable
    }

    /// The `.env` file the key was read from, when [`Client::from_env`] found it in one: a file
    /// that tools reading files for others should never show.
    pub fn key_file(&self) -> Option<&std::path::Path> {
        self.inner.key_file.as_deref()
    }

    /// `text` with the key, in each form a server may echo it in (as it is, JSON-escaped and
    /// percent-encoded) and as Markdown may write it (with backslashes before its punctuation,
    /// or character references), replaced by `***`: for text that a caller passes on to
    /// others, such as a tool's results.
    #[must_use]
    pub fn redact(&self, text: &str) -> String {
        crate::fetch::api::redact(text, self.inner.key.secret())
    }

    /// Whether `text` holds the key in any form [`redact`](Client::redact) removes (for the MCP
    /// server).
    #[cfg(feature = "cli")]
    pub(crate) fn holds_key(&self, text: &str) -> bool {
        let key = self.inner.key.secret();
        crate::fetch::api::key_forms(key)
            .iter()
            .any(|form| text.contains(form.as_str()))
            || crate::fetch::api::holds_written(text, key)
    }

    /// The Web API's address.
    pub fn base_url(&self) -> &str {
        &self.inner.base_url
    }

    /// How long a request may take.
    pub fn timeout(&self) -> Duration {
        self.inner.timeout
    }

    /// Fetches a page's HTML through the Web API: one paid request, repeated at most twice when
    /// the API is briefly unavailable (HTTP 429 or 5xx, or no connection). A request that timed
    /// out is not repeated, since Oxylabs may already have processed it.
    ///
    /// # Errors
    ///
    /// `invalid_url` (no request is made), `invalid_option` (the location), `oxylabs_api_error`,
    /// `oxylabs_timeout`, `network_error`, or `request_limit_reached` when the client's
    /// [rate limit](ClientBuilder::rate_limit) allows no more requests (none is made then).
    ///
    /// # Panics
    ///
    /// Never.
    pub fn scrape(&self, request: &ScrapeRequest) -> Result<Scrape, Error> {
        self.scrape_counted(request, ATTEMPTS, None, &mut Tally::default())
    }

    /// The scrape, with at most `budget` attempts (repeats included), each ending by
    /// `deadline` if one is given; added to `tally` also when the scrape fails.
    pub(crate) fn scrape_counted(
        &self,
        request: &ScrapeRequest,
        budget: u32,
        deadline: Option<Instant>,
        tally: &mut Tally,
    ) -> Result<Scrape, Error> {
        let budget = budget.min(ATTEMPTS);
        let (mut attempt, mut sent) = (0, 0);
        let url = target::check(&request.url)?;
        let location = match &request.location {
            Some(code) => Some(country(code)?),
            None => None,
        };
        let body = api::scrape_body(&url, request.run_js, location.as_deref());
        let endpoint = format!("{}/v1/scrape", self.inner.base_url);
        let key = self.inner.key.secret();
        loop {
            // The time left first: a call out of time ends without spending a slot of the limit.
            let timeout = self.attempt_timeout(deadline, attempt == 0)?;
            if let Some(limit) = &self.inner.rate_limit
                && !limit.take(Instant::now())
            {
                return Err(Error::RequestLimit {
                    limit: limit.to_string(),
                });
            }
            attempt += 1;
            tally.attempts += 1;
            let answer = self
                .inner
                .transport
                .post_json(&endpoint, key, &body, timeout);
            if !matches!(answer, Err(Failure::NotSent(_) | Failure::Invalid(_))) {
                sent += 1;
                tally.sent += 1;
            }
            let repeat = attempt < budget;
            match self.judge(answer, repeat, attempt, timeout, key)? {
                Judged::Scraped(scraped) => {
                    return Ok(Scrape {
                        html: scraped.html,
                        final_url: scraped.final_url.unwrap_or(url),
                        status_code: scraped.status_code,
                        request_id: scraped.request_id,
                        requests: sent,
                    });
                }
                Judged::Wait(wait, error) => {
                    // A wait that would leave no time for the next attempt ends the call with
                    // this answer, not with a time-out after waiting.
                    let late = deadline.is_some_and(|deadline| {
                        Instant::now()
                            .checked_add(wait.saturating_add(MIN_TIMEOUT))
                            .is_none_or(|ready| ready > deadline)
                    });
                    if late {
                        return Err(error);
                    }
                    (self.inner.pause.sleep)(wait);
                }
            }
        }
    }

    /// The client's time limit for an attempt, cut to what is left of the call's time; an
    /// error when too little is left. The `first` attempt gets whatever is left, so that a
    /// short limit (one second) still allows one request; a repeat needs [`MIN_TIMEOUT`].
    fn attempt_timeout(&self, deadline: Option<Instant>, first: bool) -> Result<Duration, Error> {
        let mut timeout = self.inner.timeout;
        if let Some(deadline) = deadline {
            timeout = timeout.min(deadline.saturating_duration_since(Instant::now()));
            if timeout.is_zero() || (!first && timeout < MIN_TIMEOUT) {
                return Err(Error::Timeout {
                    seconds: whole_seconds(timeout),
                });
            }
        }
        Ok(timeout)
    }

    /// What an answer means: the scraped page, a wait before repeat `attempt + 1` (only when
    /// `repeat` allows one), or the error to return. `key` is removed from error messages.
    fn judge(
        &self,
        answer: Result<Reply, Failure>,
        repeat: bool,
        attempt: u32,
        timeout: Duration,
        key: &str,
    ) -> Result<Judged, Error> {
        match answer {
            Ok(reply) if (200..300).contains(&reply.status) => match api::scraped(&reply.body) {
                Some(scraped) => Ok(Judged::Scraped(scraped)),
                None => Err(Error::Api(Box::new(api::api_error(
                    reply.status,
                    &reply.body,
                    key,
                )))),
            },
            Ok(reply) => {
                let error = api::api_error(reply.status, &reply.body, key);
                // 429 and 5xx are temporary failures, unless the answer says the quota is used
                // up, or that Oxylabs already gave up after its own retries.
                let transient = reply.status == 429 || (500..600).contains(&reply.status);
                let final_answer = error.title().is_some_and(|title| {
                    title == "QUOTA_EXCEEDED" || title.starts_with("REQUEST_FAILED")
                });
                let wait = match reply.retry_after {
                    Some(secs) => Duration::from_secs(secs),
                    None => self.backoff(attempt),
                };
                if !transient || final_answer || !repeat || wait > MAX_WAIT {
                    return Err(Error::Api(Box::new(error)));
                }
                Ok(Judged::Wait(wait, Error::Api(Box::new(error))))
            }
            Err(Failure::NotSent(cause)) if !repeat => Err(Error::Network { cause }),
            Err(Failure::NotSent(cause)) => Ok(Judged::Wait(
                self.backoff(attempt),
                Error::Network { cause },
            )),
            Err(Failure::Timeout) => Err(Error::Timeout {
                seconds: whole_seconds(timeout),
            }),
            Err(Failure::Failed(cause) | Failure::Invalid(cause)) => Err(Error::Network { cause }),
        }
    }

    /// A random wait of up to 1 s, 2 s, 4 s… (at most [`MAX_WAIT`]) before repeat `attempt`.
    fn backoff(&self, attempt: u32) -> Duration {
        let limit = FIRST_WAIT
            .saturating_mul(1_u32 << attempt.saturating_sub(1).min(16))
            .min(MAX_WAIT);
        limit.mul_f64((self.inner.pause.jitter)().clamp(0.0, 1.0))
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("key", &self.inner.key)
            .field("base_url", &self.inner.base_url)
            .field("timeout", &self.inner.timeout)
            .field("fetch", &self.fetch)
            .field(
                "rate_limit",
                &self.inner.rate_limit.as_ref().map(ToString::to_string),
            )
            .finish_non_exhaustive()
    }
}

/// Settings for a [`Client`].
#[derive(Clone)]
pub struct ClientBuilder {
    key: ApiKey,
    key_file: Option<std::path::PathBuf>,
    base_url: Option<String>,
    base_url_from_variable: bool,
    timeout: Option<Duration>,
    rate_limit: Option<Arc<RateLimit>>,
    pause: Pause,
}

impl ClientBuilder {
    /// Another address for the Web API, for testing only: a server you run yourself on this
    /// computer that mimics the Oxylabs Web API, so no credit is spent and no real page is
    /// fetched. It must be `https`, or `http` on this computer.
    #[must_use]
    pub fn base_url(mut self, url: impl Into<String>) -> ClientBuilder {
        self.base_url = Some(url.into());
        self
    }

    /// How long a request may take, from 1 second to 1 hour (default 180 seconds).
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> ClientBuilder {
        self.timeout = Some(timeout);
        self
    }

    /// A limit on requests across every clone of the client, for long-running servers.
    #[must_use]
    pub fn rate_limit(mut self, limit: RateLimit) -> ClientBuilder {
        self.rate_limit = Some(Arc::new(limit));
        self
    }

    #[cfg(test)]
    pub(crate) fn pause(mut self, pause: Pause) -> ClientBuilder {
        self.pause = pause;
        self
    }

    /// The client. Its proxy comes from the environment: `HTTPS_PROXY`, else `ALL_PROXY`, else
    /// `HTTP_PROXY` (or their lower-case forms), without it for the hosts in `NO_PROXY`.
    ///
    /// # Errors
    ///
    /// `invalid_option` for an address or a time limit the client cannot use, and for a proxy
    /// variable whose value is not an http or https proxy URL (the error names the variable,
    /// not its value, which may hold a password).
    ///
    /// # Panics
    ///
    /// Never.
    pub fn build(self) -> Result<Client, Error> {
        let base_url = match self.base_url {
            Some(url) => base_url(&url)?,
            None => DEFAULT_BASE_URL.to_owned(),
        };
        // A proxy setting that is not a URL is wrong now, not at the first request. Its value
        // may hold a password, so it is not shown.
        if let Err(name) = crate::fetch::transport::proxy_from(|name| std::env::var(name).ok()) {
            return Err(Error::invalid_option(
                name,
                "***",
                "an http or https proxy URL, such as http://proxy.example.com:8080",
            ));
        }
        let timeout = self.timeout.unwrap_or(DEFAULT_TIMEOUT);
        if !TIMEOUT_RANGE.contains(&timeout) {
            return Err(Error::invalid_option(
                "timeout",
                &format!("{timeout:?}"),
                "a duration from 1 second to 1 hour",
            ));
        }
        Ok(Client::with_settings(
            self.key,
            self.key_file,
            base_url,
            self.base_url_from_variable,
            timeout,
            self.rate_limit,
            self.pause,
        ))
    }
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("key", &self.key)
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field(
                "rate_limit",
                &self.rate_limit.as_ref().map(ToString::to_string),
            )
            .finish_non_exhaustive()
    }
}

/// What an attempt's answer leads to, when it is not an error.
enum Judged {
    Scraped(api::Scraped),
    /// A wait, then another attempt; the error to return when no time is left for it.
    Wait(Duration, Error),
}

/// What scrapes spent: attempts, which the request limit counts, and requests that reached
/// the Web API, which may be paid for.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Tally {
    pub(crate) attempts: u32,
    pub(crate) sent: u32,
}

/// A time in whole seconds, rounded up, and at least 1: a request cut short after 0.9 s of a
/// one-second limit did not answer "within 1 s", not "within 0 s".
pub(super) fn whole_seconds(time: Duration) -> u64 {
    time.as_secs()
        .saturating_add(u64::from(time.subsec_nanos() > 0))
        .max(1)
}

/// The base URL without a trailing slash, if it is safe to send the key to.
fn base_url(input: &str) -> Result<String, Error> {
    named_base_url(input, "oxylabs_base_url")
}

/// [`base_url`], with the errors naming the address as `name`.
fn named_base_url(input: &str, name: &'static str) -> Result<String, Error> {
    const ACCEPTED: &str =
        "an https URL, or http on this computer, without a user name, password, query or fragment";
    // The address is shown without a user name or password.
    let shown = crate::urls::shown(input);
    let refuse = || Error::invalid_option(name, &shown, ACCEPTED);
    let url = crate::urls::parse(input.trim()).ok_or_else(refuse)?;
    let local = match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => return Err(refuse()),
    };
    let safe = url.scheme() == "https" || (url.scheme() == "http" && local);
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    if !safe || !plain {
        return Err(refuse());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// A two-letter country code, upper case.
pub(crate) fn country(code: &str) -> Result<String, Error> {
    let trimmed = code.trim();
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        Ok(trimmed.to_ascii_uppercase())
    } else {
        Err(Error::invalid_option(
            "location",
            code,
            "a two-letter country code such as DE",
        ))
    }
}

/// The `.env` file found from the current directory: see [`dotenv_from`].
fn dotenv() -> Result<Option<(std::path::PathBuf, String)>, Error> {
    match std::env::current_dir() {
        Ok(dir) => dotenv_from(&dir),
        Err(_) => Ok(None),
    }
}

/// The path and text of the `.env` file in `dir` or its nearest parent that has one. The search
/// stops at the first `.env` found, rather than reading another further up, which can belong to
/// another account: a directory named `.env` (such as a Python virtual environment) means there
/// is no settings file, and one that is not a regular file or cannot be read is an error.
pub(crate) fn dotenv_from(
    dir: &std::path::Path,
) -> Result<Option<(std::path::PathBuf, String)>, Error> {
    for dir in dir.ancestors() {
        let path = dir.join(".env");
        let unusable = |cause: String| Error::DotEnv {
            path: path.display().to_string(),
            cause,
        };
        // The type is checked before the file is opened: opening a named pipe would wait.
        match std::fs::metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(unusable(format!("cannot be read: {error}"))),
            Ok(metadata) if metadata.is_dir() => return Ok(None),
            Ok(metadata) if !metadata.is_file() => {
                return Err(unusable("is not a regular file".to_owned()));
            }
            Ok(_) => {
                return match std::fs::read_to_string(&path) {
                    Ok(text) => Ok(Some((path, text))),
                    Err(error) => Err(unusable(format!("cannot be read: {error}"))),
                };
            }
        }
    }
    Ok(None)
}

/// The `OXYLABS_` variables of a `.env` file: `NAME=value` lines, optionally `export`ed and
/// quoted; `#` starts a comment.
fn read_dotenv(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    // A `.env` file may start with a byte-order mark, which is not white space.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if !name.starts_with("OXYLABS_") {
            continue;
        }
        let value = value.trim();
        let value = match value.chars().next() {
            // A quote left open runs to the end of the line.
            Some(quote @ ('"' | '\'')) => {
                let rest = value.get(1..).unwrap_or_default();
                rest.split_once(quote).map_or(rest, |(inside, _)| inside)
            }
            _ => value
                .split_once(" #")
                .map_or(value, |(before, _)| before)
                .trim(),
        };
        found.push((name.to_owned(), value.to_owned()));
    }
    found
}

/// A random number in `[0, 1)`, from the standard library's per-process random hash keys.
fn random_fraction() -> f64 {
    // 53 random bits: every such value is exact in an f64.
    let bits = RandomState::new().build_hasher().finish() >> 11;
    bits as f64 / (1_u64 << 53) as f64
}

/// A page to fetch through the Web API.
///
/// ```
/// use html_to_markdown_converter::fetch::ScrapeRequest;
///
/// let request = ScrapeRequest::new("https://example.de/").with_run_js(true).with_location("DE");
/// assert_eq!(request.location(), Some("DE"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScrapeRequest {
    url: String,
    run_js: bool,
    location: Option<String>,
}

impl ScrapeRequest {
    /// A plain request for the HTML of `url`, an absolute `http` or `https` URL of a public page.
    pub fn new(url: impl Into<String>) -> ScrapeRequest {
        ScrapeRequest {
            url: url.into(),
            run_js: false,
            location: None,
        }
    }

    /// Renders the page in a browser with JavaScript first (slower; up to 150 s).
    #[must_use]
    pub fn with_run_js(mut self, run_js: bool) -> ScrapeRequest {
        self.run_js = run_js;
        self
    }

    /// Fetches the page from this country: a two-letter code such as `DE`.
    #[must_use]
    pub fn with_location(mut self, code: impl Into<String>) -> ScrapeRequest {
        self.location = Some(code.into());
        self
    }

    /// The page URL.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Whether JavaScript is rendered.
    pub fn run_js(&self) -> bool {
        self.run_js
    }

    /// The country the page is fetched from.
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }
}

/// A page fetched through the Web API.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Scrape {
    html: String,
    final_url: String,
    status_code: Option<u16>,
    request_id: Option<String>,
    requests: u32,
}

impl Scrape {
    /// The page's HTML as the Web API returns it; empty when the page had none. For a page not
    /// in UTF-8, the Web API writes each byte that is not UTF-8 as `\xNN`; the conversion
    /// functions undo that when the page declares its encoding.
    pub fn html(&self) -> &str {
        &self.html
    }

    /// The page's HTML, taken out.
    pub fn into_html(self) -> String {
        self.html
    }

    /// The page's URL after redirects: the base for its relative links.
    pub fn final_url(&self) -> &str {
        &self.final_url
    }

    /// The HTTP status the page's own server answered with, when Oxylabs reports it.
    pub fn status_code(&self) -> Option<u16> {
        self.status_code
    }

    /// The request's id, for Oxylabs support.
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// How many requests reached the Web API, repeats included (attempts that found no
    /// connection are not counted: nothing was sent).
    pub fn requests(&self) -> u32 {
        self.requests
    }
}
