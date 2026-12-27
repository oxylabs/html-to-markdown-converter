//! HTTP: the only module that uses `ureq` and rustls, so the HTTP client can be swapped here.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ureq::http::HeaderValue;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Proxy, ProxyProtocol};

use super::client::whole_seconds;

/// Time to open a connection: to the Web API or the proxy, TLS included.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest answer read: room for a page at the core's input limit, escaped as JSON.
const MAX_ANSWER_BYTES: u64 = 64 * 1024 * 1024;

/// The variables a proxy may come from, in order: the first one set is used.
const PROXY_VARIABLES: [&str; 6] = [
    "HTTPS_PROXY",
    "https_proxy",
    "ALL_PROXY",
    "all_proxy",
    "HTTP_PROXY",
    "http_proxy",
];

/// The hosts that go without the proxy.
const NO_PROXY_VARIABLES: [&str; 2] = ["NO_PROXY", "no_proxy"];

/// Every variable [`proxy_from`] reads.
pub(crate) fn proxy_variables() -> impl Iterator<Item = &'static str> {
    PROXY_VARIABLES.into_iter().chain(NO_PROXY_VARIABLES)
}

/// The proxy that the variables looked up by `env` set: the first of [`PROXY_VARIABLES`] that
/// is set, with the hosts of `NO_PROXY`; or the name of that variable when its value is not an
/// http or https proxy URL (SOCKS is not supported), so that a request never goes out without
/// the proxy it was given.
pub(crate) fn proxy_from(
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<Proxy>, &'static str> {
    let Some((name, value)) = PROXY_VARIABLES.into_iter().find_map(|name| {
        env(name)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(|value| (name, value))
    }) else {
        return Ok(None);
    };
    let given = Proxy::new(&value).map_err(|_| name)?;
    if !matches!(given.protocol(), ProxyProtocol::Http | ProxyProtocol::Https) {
        return Err(name);
    }
    let mut builder = Proxy::builder(given.protocol())
        .host(given.host())
        .port(given.port())
        .resolve_target(given.resolve_target());
    if let Some(user) = given.username() {
        builder = builder.username(user);
    }
    if let Some(password) = given.password() {
        builder = builder.password(password);
    }
    if let Some(hosts) = NO_PROXY_VARIABLES.into_iter().find_map(env) {
        for host in hosts.split(',') {
            builder = builder.no_proxy(host.trim());
        }
    }
    builder.build().map(Some).map_err(|_| name)
}

/// The time limits of a request for looking up the host and for opening the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Connecting {
    resolve: Duration,
    connect: Duration,
}

impl Connecting {
    /// The limits for a request within `timeout`: the connection gets [`CONNECT_TIMEOUT`], or
    /// three quarters of the time when that is less, and the lookup the rest. Together they
    /// end no later than the request's own limit, so that time running out before a
    /// connection is made always reads as no connection, which sent nothing, and never as a
    /// request that may have been sent.
    fn within(timeout: Duration) -> Connecting {
        let connect = CONNECT_TIMEOUT.min(timeout - timeout / 4);
        Connecting {
            resolve: timeout - connect,
            connect,
        }
    }
}

/// One HTTP client, shared by every request of a [`crate::fetch::Client`].
pub(crate) struct Transport {
    agent: Agent,
    /// The proxy variable whose value is not an http or https proxy URL: every request fails
    /// instead.
    broken_proxy: Option<&'static str>,
}

/// An HTTP answer.
pub(crate) struct Reply {
    pub(crate) status: u16,
    /// `Retry-After` in seconds, when the server sent one.
    pub(crate) retry_after: Option<u64>,
    pub(crate) body: String,
}

/// Why no answer came back.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The request was not sent: name resolution, connection or TLS failed. Safe to repeat.
    NotSent(String),
    /// The time limit passed; the request may have been processed.
    Timeout,
    /// The connection failed after the request may have been sent.
    Failed(String),
    /// A setting is wrong; nothing was sent, and repeating cannot help.
    Invalid(String),
}

impl Transport {
    /// A client for requests within `timeout`, through the proxy that `proxy` names.
    pub(crate) fn new(timeout: Duration, proxy: Result<Option<Proxy>, &'static str>) -> Transport {
        let (proxy, broken_proxy) = match proxy {
            Ok(proxy) => (proxy, None),
            Err(name) => (None, Some(name)),
        };
        // The crypto provider is given explicitly, so a process-wide default set by the
        // application is not used; certificates are checked against the system's trust store.
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let connecting = Connecting::within(timeout);
        let config = Agent::config_builder()
            .tls_config(tls)
            .timeout_resolve(Some(connecting.resolve))
            .timeout_connect(Some(connecting.connect))
            .timeout_global(Some(timeout))
            // Every status comes back as an answer, and redirects are not followed.
            .http_status_as_error(false)
            .max_redirects(0)
            // The proxy read here, not ureq's own reading of the environment, which skips a
            // value it cannot read and tries ALL_PROXY first.
            .proxy(proxy)
            .user_agent(concat!(
                "html-to-markdown-converter/",
                env!("CARGO_PKG_VERSION")
            ))
            .build();
        Transport {
            agent: Agent::new_with_config(config),
            broken_proxy,
        }
    }

    /// Posts `body` (JSON) to `url` with the key as a bearer token, within `timeout`.
    pub(crate) fn post_json(
        &self,
        url: &str,
        key: &str,
        body: &str,
        timeout: Duration,
    ) -> Result<Reply, Failure> {
        if let Some(name) = self.broken_proxy {
            return Err(Failure::Invalid(format!(
                "the proxy setting {name} is not an http or https proxy URL"
            )));
        }
        // HTTP carries only visible ASCII in a header reliably; any other key is refused here,
        // before anything is sent.
        if !key.bytes().all(|byte| byte.is_ascii_graphic()) {
            return Err(Failure::Invalid(
                "the API key is not a valid header value".into(),
            ));
        }
        let mut authorization = HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| Failure::Invalid("the API key is not a valid header value".into()))?;
        // Debug output of the request shows "Sensitive" instead of the value.
        authorization.set_sensitive(true);
        let connecting = Connecting::within(timeout);
        let mut response = self
            .agent
            .post(url)
            .config()
            .timeout_resolve(Some(connecting.resolve))
            .timeout_connect(Some(connecting.connect))
            .timeout_global(Some(timeout))
            .build()
            .header("Authorization", authorization)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|error| failure(error, connecting))?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse().ok());
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER_BYTES)
            .read_to_string()
            .map_err(|error| failure(error, connecting))?;
        Ok(Reply {
            status,
            retry_after,
            body,
        })
    }
}

/// What a failed request means; `connecting` is the time it had to look up the host and to
/// connect.
fn failure(error: ureq::Error, connecting: Connecting) -> Failure {
    use ureq::Error;
    match error {
        // Nothing was sent while the host was looked up or the connection made: safe to repeat,
        // and no sign that rendering took too long.
        Error::Timeout(phase @ (ureq::Timeout::Resolve | ureq::Timeout::Connect)) => {
            let limit = match phase {
                ureq::Timeout::Resolve => connecting.resolve,
                _ => connecting.connect,
            };
            Failure::NotSent(format!(
                "no connection was made within {} s; check the network connection and a proxy (HTTPS_PROXY)",
                whole_seconds(limit)
            ))
        }
        Error::Timeout(_) => Failure::Timeout,
        Error::HostNotFound => Failure::NotSent(
            "the host was not found; check the network connection, a proxy (HTTPS_PROXY) and oxylabs_base_url".into(),
        ),
        Error::ConnectionFailed => Failure::NotSent(
            "the connection failed; check the network connection and a proxy (HTTPS_PROXY)".into(),
        ),
        Error::Tls(cause) => Failure::NotSent(tls(cause)),
        Error::Rustls(cause) => Failure::NotSent(tls(&cause.to_string())),
        Error::Io(cause) if not_sent(&cause) => Failure::NotSent(format!(
            "the connection failed ({cause}); check the network connection and a proxy (HTTPS_PROXY)"
        )),
        // Such as a proxy's host that is not found: the request may have been sent, so it is
        // not repeated.
        Error::Io(cause) => Failure::Failed(format!(
            "the connection failed ({cause}); check the network connection and a proxy (HTTPS_PROXY)"
        )),
        Error::InvalidProxyUrl => Failure::Invalid(
            "the proxy setting is not a valid URL (HTTPS_PROXY, HTTP_PROXY or ALL_PROXY)".into(),
        ),
        Error::BodyExceedsLimit(_) => Failure::Failed(format!(
            "the answer is larger than {} MiB",
            MAX_ANSWER_BYTES / 1024 / 1024
        )),
        other => Failure::Failed(other.to_string()),
    }
}

fn tls(cause: &str) -> String {
    format!(
        "TLS failed ({cause}); check the system's certificates, and a proxy that intercepts HTTPS (HTTPS_PROXY)"
    )
}

/// Errors that happen before anything is sent.
fn not_sent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionRefused
            | io::ErrorKind::AddrNotAvailable
            | io::ErrorKind::NetworkUnreachable
            | io::ErrorKind::HostUnreachable
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{CONNECT_TIMEOUT, Connecting, Failure, failure};

    /// The limits of a request with the default time limit.
    fn usual() -> Connecting {
        Connecting::within(crate::fetch::DEFAULT_TIMEOUT)
    }

    #[test]
    fn another_connection_failure_names_the_proxy_setting() {
        let cause = std::io::Error::other("failed to lookup address information");
        let Failure::Failed(message) = failure(ureq::Error::Io(cause), usual()) else {
            panic!("a failure after the request may have been sent");
        };
        assert!(
            message.starts_with("the connection failed (failed to lookup address information)"),
            "{message}"
        );
        assert!(message.contains("HTTPS_PROXY"), "{message}");
    }

    #[test]
    fn a_connection_that_timed_out_sent_nothing() {
        let short = Connecting::within(Duration::from_secs(2));
        for (timeout, connecting, seconds) in [
            (ureq::Timeout::Resolve, usual(), 170),
            (ureq::Timeout::Connect, usual(), 10),
            (ureq::Timeout::Resolve, short, 1),
            (ureq::Timeout::Connect, short, 2),
        ] {
            let Failure::NotSent(cause) = failure(ureq::Error::Timeout(timeout), connecting) else {
                panic!("{timeout:?} is not a request that may have been sent");
            };
            let expected = format!("no connection was made within {seconds} s");
            assert!(cause.starts_with(&expected), "{cause}");
        }
        for timeout in [ureq::Timeout::Global, ureq::Timeout::RecvResponse] {
            assert!(matches!(
                failure(ureq::Error::Timeout(timeout), usual()),
                Failure::Timeout
            ));
        }
    }

    #[test]
    fn a_proxy_or_a_tls_handshake_never_answered_sent_nothing() {
        use crate::fetch::mock::Server;
        use std::net::TcpListener;

        // A proxy whose queue is full: the connection to it is never answered.
        let proxy = Server::start_then_unanswered(vec![]);
        let through = super::Transport::new(
            Duration::from_secs(2),
            Ok(Some(ureq::Proxy::new(&proxy.base_url).unwrap())),
        );
        // A server that takes the connection but never answers the TLS handshake.
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = silent.local_addr().unwrap();
        std::thread::spawn(move || {
            let held: Vec<_> = silent.incoming().collect();
            drop(held);
        });
        let direct = super::Transport::new(Duration::from_secs(2), Ok(None));

        for (transport, url) in [
            (&through, "https://example.com/v1/scrape".to_owned()),
            (&direct, format!("https://{address}/v1/scrape")),
        ] {
            let started = std::time::Instant::now();
            let answer = transport.post_json(&url, "key", "{}", Duration::from_secs(2));
            let Err(Failure::NotSent(cause)) = answer else {
                panic!("{url}: {:?}", answer.map(|reply| reply.status));
            };
            #[cfg(not(windows))]
            assert!(
                cause.starts_with("no connection was made within 2 s"),
                "{cause}"
            );
            assert!(cause.contains("HTTPS_PROXY"), "{cause}");
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "{:?}",
                started.elapsed()
            );
        }
        assert!(proxy.requests().is_empty());
    }

    #[test]
    fn looking_up_and_connecting_end_within_the_request_time() {
        let seconds = |connecting: Connecting| {
            (
                connecting.resolve.as_secs_f64(),
                connecting.connect.as_secs_f64(),
            )
        };
        assert_eq!(seconds(usual()), (170.0, 10.0));
        assert_eq!(
            seconds(Connecting::within(Duration::from_secs(5))),
            (1.25, 3.75)
        );
        assert_eq!(
            seconds(Connecting::within(Duration::from_secs(1))),
            (0.25, 0.75)
        );
        for nanos in [
            1,
            3,
            999_999_999,
            1_000_000_001,
            13_333_333_333,
            13_333_333_334,
            3_600_000_000_000,
        ] {
            let timeout = Duration::from_nanos(nanos);
            let connecting = Connecting::within(timeout);
            assert_eq!(
                connecting.resolve + connecting.connect,
                timeout,
                "{timeout:?}"
            );
            assert!(connecting.connect <= CONNECT_TIMEOUT, "{timeout:?}");
            assert!(connecting.resolve >= timeout / 4, "{timeout:?}");
        }
    }
}
