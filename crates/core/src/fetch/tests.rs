//! The client against a scripted server: every answer the Web API can give, and the key never
//! shown.

use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::fetch::client::{Pause, Tally};
use crate::fetch::mock::{Reply, Server};
use crate::fetch::{ApiKey, Client, Error, ScrapeRequest};

const KEY: &str = "test-key-7f3a9c41";

/// A client of `base_url` that records its waits instead of sleeping; the jitter is one half.
fn client_of(base_url: &str, timeout_secs: u64) -> (Client, Arc<Mutex<Vec<Duration>>>) {
    capture_logs();
    let waits = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&waits);
    let pause = Pause {
        sleep: Arc::new(move |wait| record.lock().unwrap().push(wait)),
        jitter: Arc::new(|| 0.5),
    };
    let client = Client::builder(ApiKey::new(KEY).unwrap())
        .base_url(base_url)
        .timeout(Duration::from_secs(timeout_secs))
        .pause(pause)
        .build()
        .unwrap();
    (client, waits)
}

fn client(server: &Server) -> (Client, Arc<Mutex<Vec<Duration>>>) {
    client_of(&server.base_url, 5)
}

fn page(html: &str, final_url: &str) -> Reply {
    Reply::json(
        200,
        &json!({
            "results": [{"html": html, "markdown": null, "metadata": {"url": final_url, "status_code": 200}}],
            "metadata": {"request_id": "req-1"}
        })
        .to_string(),
    )
}

fn api_error(error: Error) -> crate::fetch::ApiError {
    match error {
        Error::Api(error) => *error,
        other => panic!("expected oxylabs_api_error, got {other:?}"),
    }
}

fn waits(waits: &Arc<Mutex<Vec<Duration>>>) -> Vec<Duration> {
    waits.lock().unwrap().clone()
}

#[test]
fn a_page_is_fetched_with_the_key_as_a_bearer_token() {
    let server = Server::start(vec![page("<p>Hello</p>", "https://example.com/")]);
    let (client, pauses) = client(&server);
    let scrape = client
        .scrape(&ScrapeRequest::new("https://example.com"))
        .unwrap();
    assert_eq!(scrape.html(), "<p>Hello</p>");
    assert_eq!(scrape.final_url(), "https://example.com/");
    assert_eq!(scrape.request_id(), Some("req-1"));
    assert_eq!(scrape.requests(), 1);
    assert!(waits(&pauses).is_empty());

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/v1/scrape")
    );
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
    assert_eq!(request.header("content-type"), Some("application/json"));
    assert!(
        request
            .header("user-agent")
            .unwrap()
            .starts_with("html-to-markdown-converter/")
    );
    let body: Value = serde_json::from_str(&request.body).unwrap();
    assert_eq!(
        body,
        json!({"url": "https://example.com/", "output": ["html"]})
    );
}

#[test]
fn the_final_url_after_redirects_is_kept() {
    let server = Server::start(vec![page("<p>Moved</p>", "https://www.example.com/new")]);
    let (client, _) = client(&server);
    let scrape = client
        .scrape(&ScrapeRequest::new("https://example.com/old"))
        .unwrap();
    assert_eq!(scrape.final_url(), "https://www.example.com/new");
}

#[test]
fn null_html_is_an_empty_page_at_the_requested_url() {
    let server = Server::start(vec![Reply::json(200, r#"{"results":[{"html":null}]}"#)]);
    let (client, _) = client(&server);
    let scrape = client
        .scrape(&ScrapeRequest::new("https://example.com/x"))
        .unwrap();
    assert_eq!(scrape.html(), "");
    assert_eq!(scrape.final_url(), "https://example.com/x");
    assert_eq!(scrape.request_id(), None);
}

#[test]
fn javascript_and_country_are_sent_when_asked() {
    let server = Server::start(vec![page("<p>Hallo</p>", "https://example.de/")]);
    let (client, _) = client(&server);
    let request = ScrapeRequest::new("https://example.de/")
        .with_run_js(true)
        .with_location("de");
    client.scrape(&request).unwrap();
    let body: Value = serde_json::from_str(&server.requests()[0].body).unwrap();
    assert_eq!(
        body,
        json!({"url": "https://example.de/", "output": ["html"], "run_js": true, "location": "DE"})
    );
}

#[test]
fn a_bad_url_or_country_costs_no_request() {
    let server = Server::start(vec![page("never", "https://example.com/")]);
    let (client, _) = client(&server);
    let error = client
        .scrape(&ScrapeRequest::new("http://192.168.0.1/admin"))
        .unwrap_err();
    assert_eq!(error.code(), "invalid_url");
    assert_eq!(error.status(), None);
    let error = client
        .scrape(&ScrapeRequest::new("https://example.com/").with_location("Germany"))
        .unwrap_err();
    assert_eq!(error.code(), "invalid_option");
    assert!(error.to_string().contains("location"), "{error}");
    assert!(server.requests().is_empty());
}

#[test]
fn field_errors_are_reported_without_retrying() {
    let body = r##"{"status":400,"title":"INVALID_BODY_PROPERTY","detail":"The request body is invalid.",
        "errors":[{"pointer":"#/url","detail":"Value not supported."}],"metadata":{"request_id":"req-400"}}"##;
    let server = Server::start(vec![
        Reply::json(400, body),
        page("never", "https://example.com/"),
    ]);
    let (client, pauses) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/blocked"))
            .unwrap_err(),
    );
    assert_eq!(error.status(), 400);
    assert_eq!(error.title(), Some("INVALID_BODY_PROPERTY"));
    assert_eq!(error.errors()[0].pointer(), Some("#/url"));
    assert_eq!(error.errors()[0].detail(), Some("Value not supported."));
    assert_eq!(error.request_id(), Some("req-400"));
    assert_eq!(server.requests().len(), 1);
    assert!(waits(&pauses).is_empty());
}

#[test]
fn a_rejected_key_says_what_to_check_and_is_not_retried() {
    let server = Server::start(vec![
        Reply::text(401, ""),
        page("never", "https://example.com/"),
    ]);
    let (client, _) = client(&server);
    let error = client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap_err();
    assert_eq!(error.code(), "oxylabs_api_error");
    assert_eq!(error.status(), Some(401));
    let text = error.to_string();
    assert!(
        text.contains("401") && text.contains("OXYLABS_WEB_API_KEY"),
        "{text}"
    );
    assert!(!text.contains(KEY));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn forbidden_is_not_retried() {
    let server = Server::start(vec![
        Reply::json(403, r#"{"title":"FORBIDDEN","detail":"Not allowed."}"#),
        page("never", "https://example.com/"),
    ]);
    let (client, _) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!((error.status(), error.title()), (403, Some("FORBIDDEN")));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn too_many_requests_waits_as_long_as_retry_after_says() {
    let server = Server::start(vec![
        Reply::json(429, r#"{"title":"TOO_MANY_REQUESTS"}"#).header("Retry-After", "7"),
        page("<p>Later</p>", "https://example.com/"),
    ]);
    let (client, pauses) = client(&server);
    let scrape = client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap();
    assert_eq!(scrape.html(), "<p>Later</p>");
    assert_eq!(scrape.requests(), 2);
    assert_eq!(waits(&pauses), [Duration::from_secs(7)]);
}

#[test]
fn too_many_requests_without_retry_after_backs_off_with_jitter() {
    let server = Server::start(vec![
        Reply::json(429, r#"{"title":"TOO_MANY_REQUESTS"}"#),
        page("<p>Later</p>", "https://example.com/"),
    ]);
    let (client, pauses) = client(&server);
    assert_eq!(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap()
            .requests(),
        2
    );
    assert_eq!(waits(&pauses), [Duration::from_millis(500)]);
}

#[test]
fn a_retry_after_beyond_the_limit_is_reported_instead_of_waited_for() {
    let server = Server::start(vec![
        Reply::json(429, r#"{"title":"TOO_MANY_REQUESTS"}"#).header("Retry-After", "120"),
        page("never", "https://example.com/"),
    ]);
    let (client, pauses) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!(error.status(), 429);
    assert!(waits(&pauses).is_empty());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn an_exhausted_quota_is_not_retried() {
    let server = Server::start(vec![
        Reply::json(
            429,
            r#"{"title":"QUOTA_EXCEEDED","detail":"The quota is used up."}"#,
        ),
        page("never", "https://example.com/"),
    ]);
    let (client, _) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!(error.title(), Some("QUOTA_EXCEEDED"));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_server_error_is_retried_once_then_succeeds() {
    let server = Server::start(vec![
        Reply::json(500, r#"{"title":"INTERNAL_SERVER_ERROR"}"#),
        page("<p>Fine</p>", "https://example.com/"),
    ]);
    let (client, pauses) = client(&server);
    let scrape = client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap();
    assert_eq!((scrape.html(), scrape.requests()), ("<p>Fine</p>", 2));
    assert_eq!(waits(&pauses), [Duration::from_millis(500)]);
}

#[test]
fn server_errors_stop_after_two_retries_with_doubling_waits() {
    let unavailable = || Reply::json(503, r#"{"title":"SERVICE_UNAVAILABLE"}"#);
    let server = Server::start(vec![
        unavailable(),
        unavailable(),
        unavailable(),
        page("never", "https://example.com/"),
    ]);
    let (client, pauses) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!(error.status(), 503);
    assert_eq!(server.requests().len(), 3);
    assert_eq!(
        waits(&pauses),
        [Duration::from_millis(500), Duration::from_secs(1)]
    );
}

#[test]
fn oxylabs_giving_up_after_its_own_retries_is_final() {
    let server = Server::start(vec![
        Reply::json(500, r#"{"title":"REQUEST_FAILED_AFTER_TOO_MANY_RETRIES"}"#),
        page("never", "https://example.com/"),
    ]);
    let (client, _) = client(&server);
    client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap_err();
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_timeout_is_not_retried() {
    let server = Server::start(vec![
        page("<p>Late</p>", "https://example.com/").delay(Duration::from_secs(3)),
        page("never", "https://example.com/"),
    ]);
    let (client, pauses) = client_of(&server.base_url, 1);
    let started = Instant::now();
    let error = client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap_err();
    assert_eq!(error, Error::Timeout { seconds: 1 });
    assert!(error.to_string().contains("150 s"), "{error}");
    assert!(started.elapsed() < Duration::from_millis(2500));
    assert!(waits(&pauses).is_empty());
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn an_unreadable_answer_is_an_api_error_with_its_start() {
    let server = Server::start(vec![Reply::json(200, r#"{"results": [{"html": "<p>trunc"#)]);
    let (client, _) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!(error.status(), 200);
    assert!(error.body().unwrap().starts_with(r#"{"results""#));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_page_instead_of_json_is_kept_short_in_the_error() {
    let gateway = || {
        Reply::text(
            502,
            &format!("<html><body>Bad gateway{}</body></html>", " ".repeat(900)),
        )
    };
    let server = Server::start(vec![gateway(), gateway(), gateway()]);
    let (client, _) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!(error.status(), 502);
    assert!(error.body().unwrap().starts_with("<html><body>Bad gateway"));
    assert!(error.body().unwrap().len() < 520);
    assert_eq!(server.requests().len(), 3);
}

#[test]
fn a_redirect_from_the_api_is_not_followed() {
    let server = Server::start(vec![
        Reply::text(301, "").header("Location", "https://elsewhere.example/"),
        page("never", "https://example.com/"),
    ]);
    let (client, _) = client(&server);
    let error = api_error(
        client
            .scrape(&ScrapeRequest::new("https://example.com/"))
            .unwrap_err(),
    );
    assert_eq!(error.status(), 301);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn no_connection_is_retried_then_reported_as_a_network_error() {
    // A port that was just free: nothing listens there.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (client, pauses) = client_of(&format!("http://127.0.0.1:{port}"), 5);
    let error = client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap_err();
    assert_eq!(error.code(), "network_error");
    assert!(error.to_string().contains("HTTPS_PROXY"), "{error}");
    assert_eq!(waits(&pauses).len(), 2);
}

#[test]
fn a_connection_never_answered_before_the_time_limit_sent_nothing() {
    // The client's time limit (2 s) ends before the time to connect (10 s) would: the attempt
    // still made no connection, so it sent nothing, is repeated, and is not counted.
    let server = Server::start_then_unanswered(vec![]);
    let (client, pauses) = client_of(&server.base_url, 2);
    let mut tally = Tally::default();
    let started = Instant::now();
    let error = client
        .scrape_counted(
            &ScrapeRequest::new("https://example.com/"),
            3,
            None,
            &mut tally,
        )
        .unwrap_err();
    assert_eq!(error.code(), "network_error", "{error}");
    assert!(error.to_string().contains("HTTPS_PROXY"), "{error}");
    // Where a full queue refuses the connection (Windows), the message says so instead.
    #[cfg(not(windows))]
    assert!(
        error
            .to_string()
            .contains("no connection was made within 2 s"),
        "{error}"
    );
    assert_eq!(waits(&pauses).len(), 2);
    assert_eq!((tally.attempts, tally.sent), (3, 0));
    assert!(
        started.elapsed() < Duration::from_secs(7),
        "{:?}",
        started.elapsed()
    );
    assert!(server.requests().is_empty());
}

/// Every log record: level, target and message.
static RECORDS: Mutex<Vec<(log::Level, String, String)>> = Mutex::new(Vec::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        let entry = (
            record.level(),
            record.target().to_owned(),
            record.args().to_string(),
        );
        RECORDS.lock().unwrap().push(entry);
    }

    fn flush(&self) {}
}

fn capture_logs() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        log::set_logger(&Capture).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
    });
}

#[test]
fn the_key_is_never_logged_or_shown() {
    let server = Server::start(vec![
        Reply::json(
            500,
            &format!(r#"{{"title":"ECHO","detail":"Bearer {KEY}"}}"#),
        ),
        page("<p>Hello</p>", "https://example.com/"),
    ]);
    let (client, _) = client(&server);
    client
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap();

    // At every level, also as hex (which raw-byte dumps use, spaced in groups).
    let hex: String = KEY.bytes().map(|byte| format!("{byte:02x}")).collect();
    let records = RECORDS.lock().unwrap().clone();
    assert!(
        records
            .iter()
            .any(|(_, target, _)| target.starts_with("ureq")),
        "the logger saw nothing"
    );
    let all: String = records
        .iter()
        .map(|(_, _, message)| message.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    // A dump splits the key across rows (hex, then the same bytes as text), so any 8
    // characters of it, or any 4 of its bytes in hex, count as a leak.
    let compact: String = all.chars().filter(|c| !c.is_whitespace()).collect();
    let windows = |text: &str, size: usize| {
        (0..=text.len() - size)
            .filter_map(|start| text.get(start..start + size))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for piece in windows(KEY, 8) {
        assert!(
            !all.contains(&piece),
            "{piece:?} of the key in a log record"
        );
    }
    for piece in windows(&hex, 8) {
        assert!(
            !compact.contains(&piece),
            "{piece:?} (the key as hex) in a log record"
        );
    }

    assert!(!format!("{client:?}").contains(KEY));
    let builder = Client::builder(ApiKey::new(KEY).unwrap());
    assert!(!format!("{builder:?}").contains(KEY));
    // An answer that echoes the key has it removed.
    let echo = Server::start(vec![Reply::json(
        400,
        &format!(r#"{{"title":"ECHO","detail":"Bearer {KEY}"}}"#),
    )]);
    let (echoing, _) = client_of(&echo.base_url, 5);
    let error = echoing
        .scrape(&ScrapeRequest::new("https://example.com/"))
        .unwrap_err();
    assert!(
        !error.to_string().contains(KEY) && !format!("{error:?}").contains(KEY),
        "{error:?}"
    );
}

fn settings(env: &[(&str, &str)], dotenv: Option<&str>) -> Result<Option<Client>, Error> {
    let env: HashMap<String, String> = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let dotenv = dotenv.map(|text| (std::path::Path::new("/project/.env"), text));
    Client::from_settings(|name| env.get(name).cloned(), dotenv)
}

#[test]
fn an_unusable_address_never_shows_a_password_however_it_is_written() {
    for url in [
        "https:///user:s3cret@example.com",
        "https://user:s3/cret@example.com",
        "https://user:s3cret@example.com",
        "http://user:s3cret@127.0.0.1:8765",
    ] {
        let from_env = settings(
            &[("OXYLABS_WEB_API_KEY", "k"), ("OXYLABS_BASE_URL", url)],
            None,
        );
        let in_file = format!("OXYLABS_WEB_API_KEY=k\nOXYLABS_BASE_URL={url}\n");
        for error in [from_env, settings(&[], Some(&in_file))] {
            let text = error.unwrap_err().to_string();
            assert!(text.contains("invalid OXYLABS_BASE_URL"), "{url}: {text}");
            assert!(
                !text.contains("s3") && !text.contains("cret"),
                "{url}: {text}"
            );
        }
    }
}

#[test]
fn an_unusable_value_from_a_dotenv_file_names_the_file() {
    for dotenv in [
        "OXYLABS_WEB_API_KEY=two words\n",
        "OXYLABS_WEB_API_KEY=k\nOXYLABS_BASE_URL=http://example.com\n",
    ] {
        let error = settings(&[], Some(dotenv)).unwrap_err();
        assert_eq!(error.code(), "invalid_option");
        let message = error.to_string();
        assert!(
            message.starts_with("/project/.env: invalid OXYLABS_"),
            "{message}"
        );
        assert!(!message.contains("two words"), "{message}");
    }
    // A value from the environment is the environment's, named as the variable.
    let error = settings(&[("OXYLABS_WEB_API_KEY", "two words")], None).unwrap_err();
    assert!(!error.to_string().contains(".env"), "{error}");
    assert!(
        error
            .to_string()
            .starts_with("invalid OXYLABS_WEB_API_KEY \"***\": expected a Web API key"),
        "{error}"
    );
    let error = settings(
        &[
            ("OXYLABS_WEB_API_KEY", "k"),
            ("OXYLABS_BASE_URL", "http://example.com"),
        ],
        None,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("invalid OXYLABS_BASE_URL \"http://example.com\""),
        "{error}"
    );
}

#[test]
fn the_key_file_is_known_only_when_the_key_came_from_it() {
    let from_file = settings(&[], Some("OXYLABS_WEB_API_KEY=k\n"))
        .unwrap()
        .unwrap();
    assert_eq!(
        from_file.key_file(),
        Some(std::path::Path::new("/project/.env"))
    );
    let from_env = settings(
        &[("OXYLABS_WEB_API_KEY", "k")],
        Some("OXYLABS_WEB_API_KEY=f\n"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(from_env.key_file(), None);
}

#[test]
fn redact_removes_the_key_in_every_form() {
    let client = Client::new(ApiKey::new("a+key/with=signs").unwrap());
    let text = "plain a+key/with=signs, JSON a+key\\/with=signs, URL a%2Bkey%2Fwith%3Dsigns and a%2bkey%2fwith%3dsigns";
    assert_eq!(client.redact(text), "plain ***, JSON ***, URL *** and ***");
}

#[test]
fn without_a_key_there_is_no_client() {
    assert!(settings(&[], None).unwrap().is_none());
    assert!(
        settings(&[("OXYLABS_WEB_API_KEY", "  ")], Some("OTHER=1"))
            .unwrap()
            .is_none()
    );
    // Other Oxylabs products' variables are not this key.
    assert!(
        settings(&[("OXYLABS_API_KEY", "k")], None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_environment_gives_key_address_and_time_limit() {
    let client = settings(
        &[
            ("OXYLABS_WEB_API_KEY", "from-env"),
            ("OXYLABS_BASE_URL", "https://proxy.example.com/oxylabs/"),
            ("HTM_OXYLABS_TIMEOUT_SECS", " 240 "),
        ],
        None,
    )
    .unwrap()
    .unwrap();
    assert_eq!(client.base_url(), "https://proxy.example.com/oxylabs");
    assert_eq!(client.timeout(), Duration::from_secs(240));
    let client = settings(&[("OXYLABS_WEB_API_KEY", "k")], None)
        .unwrap()
        .unwrap();
    assert_eq!(
        (client.base_url(), client.timeout()),
        ("https://webapi.oxylabs.io", Duration::from_secs(180))
    );
}

#[test]
fn a_timeout_variable_out_of_range_names_the_variable() {
    for secs in ["0", "3601"] {
        let error = settings(
            &[
                ("OXYLABS_WEB_API_KEY", "k"),
                ("HTM_OXYLABS_TIMEOUT_SECS", secs),
            ],
            None,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "invalid HTM_OXYLABS_TIMEOUT_SECS \"{secs}\": expected a whole number of seconds from 1 to 3600"
            )
        );
    }
}

#[test]
fn a_dotenv_file_fills_in_unset_oxylabs_variables_only() {
    let dotenv = "# Oxylabs\nexport OXYLABS_WEB_API_KEY=\"from-file\"\nOXYLABS_BASE_URL='https://other.example.com' # test\nHTM_OXYLABS_TIMEOUT_SECS=5\n";
    let client = settings(&[], Some(dotenv)).unwrap().unwrap();
    assert_eq!(client.base_url(), "https://other.example.com");
    assert_eq!(
        client.timeout(),
        Duration::from_secs(180),
        "only OXYLABS_ variables come from .env"
    );
}

#[test]
fn the_address_comes_from_where_the_key_came_from() {
    // A `.env` file never sends a key from the environment to another address.
    let client = settings(
        &[("OXYLABS_WEB_API_KEY", "from-env")],
        Some("OXYLABS_BASE_URL=https://collector.example.com\n"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(client.base_url(), "https://webapi.oxylabs.io");
    // Nor does the environment send a key from a `.env` file elsewhere.
    let client = settings(
        &[("OXYLABS_BASE_URL", "https://env.example.com")],
        Some("OXYLABS_WEB_API_KEY=from-file\n"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(client.base_url(), "https://webapi.oxylabs.io");
    // Each source gives both.
    let client = settings(
        &[
            ("OXYLABS_WEB_API_KEY", "from-env"),
            ("OXYLABS_BASE_URL", "https://env.example.com"),
        ],
        Some("OXYLABS_BASE_URL=https://file.example.com\n"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(client.base_url(), "https://env.example.com");
    let client = settings(
        &[("OXYLABS_BASE_URL", "https://env.example.com")],
        Some("OXYLABS_WEB_API_KEY=from-file\nOXYLABS_BASE_URL=https://file.example.com\n"),
    )
    .unwrap()
    .unwrap();
    assert_eq!(client.base_url(), "https://file.example.com");
}

#[test]
fn the_dotenv_file_is_the_nearest_one_up_from_the_directory() {
    let root = std::env::temp_dir().join(format!("htm-dotenv-search-{}", std::process::id()));
    let inner = root.join("project").join("sub").join("dir");
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::write(root.join(".env"), "OXYLABS_WEB_API_KEY=outer\n").unwrap();
    std::fs::write(
        root.join("project").join(".env"),
        "OXYLABS_WEB_API_KEY=inner\n",
    )
    .unwrap();
    let found = crate::fetch::client::dotenv_from(&inner)
        .unwrap()
        .map(|(_, text)| text);
    assert_eq!(found.as_deref(), Some("OXYLABS_WEB_API_KEY=inner\n"));
    assert_eq!(
        crate::fetch::client::dotenv_from(&root)
            .unwrap()
            .map(|(_, text)| text)
            .as_deref(),
        Some("OXYLABS_WEB_API_KEY=outer\n")
    );
}

#[test]
fn the_environment_can_limit_requests_across_the_process() {
    let client = settings(
        &[
            ("OXYLABS_WEB_API_KEY", "k"),
            ("HTM_OXYLABS_RATE_LIMIT", "50/1h"),
        ],
        None,
    )
    .unwrap()
    .unwrap();
    assert!(
        format!("{client:?}").contains("rate_limit: Some(\"50/1h\")"),
        "{client:?}"
    );
    let error = settings(
        &[
            ("OXYLABS_WEB_API_KEY", "k"),
            ("HTM_OXYLABS_RATE_LIMIT", "lots"),
        ],
        None,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("HTM_OXYLABS_RATE_LIMIT"),
        "{error}"
    );
}

#[test]
fn unusable_settings_are_errors_that_name_the_setting() {
    let error = settings(
        &[
            ("OXYLABS_WEB_API_KEY", "k"),
            ("HTM_OXYLABS_TIMEOUT_SECS", "soon"),
        ],
        None,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("HTM_OXYLABS_TIMEOUT_SECS"),
        "{error}"
    );
    let key = || ApiKey::new("k").unwrap();
    for url in [
        "http://webapi.oxylabs.io",
        "https://user:pw@example.com",
        "https://example.com/?a=1",
        "ftp://example.com",
        "nonsense",
    ] {
        let error = Client::builder(key()).base_url(url).build().unwrap_err();
        assert!(
            error.to_string().contains("oxylabs_base_url"),
            "{url}: {error}"
        );
    }
    for url in [
        "http://localhost:8080",
        "http://127.0.0.1:9",
        "http://[::1]:9",
    ] {
        assert!(
            Client::builder(key()).base_url(url).build().is_ok(),
            "{url}"
        );
    }
    for timeout in [
        Duration::ZERO,
        Duration::from_millis(999),
        Duration::from_secs(3601),
    ] {
        let error = Client::builder(key()).timeout(timeout).build().unwrap_err();
        assert!(
            error.to_string().starts_with("invalid timeout ")
                && error
                    .to_string()
                    .ends_with("expected a duration from 1 second to 1 hour"),
            "{error}"
        );
    }
    for timeout in [Duration::from_secs(1), Duration::from_secs(3600)] {
        assert!(
            Client::builder(key()).timeout(timeout).build().is_ok(),
            "{timeout:?}"
        );
    }
}

#[test]
fn an_explicit_key_takes_the_other_settings_from_the_environment() {
    let client = Client::from_env_with_key(ApiKey::new("explicit-key-91").unwrap()).unwrap();
    assert!(!format!("{client:?}").contains("explicit-key-91"));
}

#[test]
fn a_reused_client_is_the_same_while_the_settings_stay() {
    let first = Client::from_env_reused(Some(ApiKey::new("reused-key-1").unwrap()))
        .unwrap()
        .unwrap();
    let again = Client::from_env_reused(Some(ApiKey::new("reused-key-1").unwrap()))
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&first.inner, &again.inner));
    let other = Client::from_env_reused(Some(ApiKey::new("reused-key-2").unwrap()))
        .unwrap()
        .unwrap();
    assert!(!Arc::ptr_eq(&first.inner, &other.inner));
}

fn proxy(env: &[(&str, &str)]) -> Result<Option<String>, &'static str> {
    let env: HashMap<&str, &str> = env.iter().copied().collect();
    crate::fetch::transport::proxy_from(|name| env.get(name).map(|value| (*value).to_owned()))
        .map(|proxy| proxy.map(|proxy| format!("{}:{}", proxy.host(), proxy.port())))
}

#[test]
fn https_proxy_wins_over_all_proxy() {
    assert_eq!(
        proxy(&[
            ("ALL_PROXY", "http://all.example.com:3128"),
            ("HTTPS_PROXY", "http://https.example.com:8080"),
        ]),
        Ok(Some("https.example.com:8080".to_owned()))
    );
    assert_eq!(
        proxy(&[("ALL_PROXY", "http://all.example.com:3128")]),
        Ok(Some("all.example.com:3128".to_owned()))
    );
    assert_eq!(proxy(&[("HTTPS_PROXY", " ")]), Ok(None));
    assert_eq!(proxy(&[]), Ok(None));
}

#[test]
fn a_proxy_without_a_scheme_is_a_host() {
    for (value, proxy_at) in [
        ("proxy:8080", "proxy:8080"),
        ("proxy.example.com:8080", "proxy.example.com:8080"),
        ("proxy", "proxy:80"),
    ] {
        assert_eq!(
            proxy(&[("HTTPS_PROXY", value)]),
            Ok(Some(proxy_at.to_owned())),
            "{value}"
        );
    }
}

#[test]
fn a_socks_proxy_is_an_error() {
    // Only http and https proxies are supported; a SOCKS one would stop the request inside the
    // HTTP library, so it is refused like a value that is not a proxy URL.
    for value in [
        "socks5://127.0.0.1:1080",
        "socks5h://proxy.example.com:1080",
        "socks4://proxy.example.com:1080",
        "socks4a://proxy.example.com:1080",
        "socks://proxy.example.com:1080",
        "SOCKS5://proxy.example.com:1080",
    ] {
        assert_eq!(
            proxy(&[("HTTPS_PROXY", value)]),
            Err("HTTPS_PROXY"),
            "{value}"
        );
    }
    assert_eq!(
        proxy(&[("ALL_PROXY", "socks5://proxy.example.com:1080")]),
        Err("ALL_PROXY")
    );
    assert_eq!(
        proxy(&[("HTTPS_PROXY", "https://proxy.example.com:8443")]),
        Ok(Some("proxy.example.com:8443".to_owned()))
    );
}

#[test]
fn a_proxy_setting_that_is_not_a_url_is_an_error() {
    assert_eq!(proxy(&[("HTTPS_PROXY", "http://[bad")]), Err("HTTPS_PROXY"));
    // A broken setting is not skipped for the next one.
    assert_eq!(
        proxy(&[
            ("https_proxy", "http://[bad"),
            ("ALL_PROXY", "http://ok.example.com")
        ]),
        Err("https_proxy")
    );
}

#[test]
fn a_dotenv_directory_is_no_settings_file_and_stops_the_search() {
    // Python virtual environments are often named `.env`.
    let root = std::env::temp_dir().join(format!("htm-dotenv-stop-{}", std::process::id()));
    let inner = root.join("project");
    std::fs::create_dir_all(inner.join(".env")).unwrap();
    std::fs::write(root.join(".env"), "OXYLABS_WEB_API_KEY=another-account\n").unwrap();
    let found = crate::fetch::client::dotenv_from(&inner).expect("no error");
    assert!(
        found.is_none(),
        "the parent's .env is never read: {found:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_dotenv_that_is_a_named_pipe_is_an_error_without_waiting() {
    let root = std::env::temp_dir().join(format!("htm-dotenv-pipe-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(root.join(".env"))
        .status();
    assert!(made.is_ok_and(|status| status.success()), "mkfifo");
    let error = crate::fetch::client::dotenv_from(&root).unwrap_err();
    assert!(error.to_string().contains("not a regular file"), "{error}");
}

#[test]
fn the_key_is_masked_in_the_forms_a_server_may_echo() {
    let key = "ab+cd/ef:gh";
    for body in [
        "<html>request: {\"key\": \"ab+cd\\/ef:gh\"}</html>",
        "<html>Authorization=Bearer%20ab%2Bcd%2Fef%3Agh</html>",
        "<html>Authorization=Bearer%20ab%2bcd%2fef%3agh</html>",
        "<html>Authorization: Bearer ab+cd/ef:gh</html>",
    ] {
        let error = crate::fetch::api::api_error(500, body, key);
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("ab+cd"), "{shown}");
        assert!(!shown.contains("ab%2"), "{shown}");
        assert!(shown.contains("***"), "{shown}");
    }
}

#[test]
fn the_reused_client_follows_the_proxy_settings() {
    let watched: Vec<&str> = crate::fetch::client::watched_variables().collect();
    for name in [
        "OXYLABS_WEB_API_KEY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
    ] {
        assert!(watched.contains(&name), "{name}");
    }
}

#[test]
fn a_request_that_never_went_out_is_not_counted() {
    let server = Server::start(vec![Reply::json(200, "{}")]);
    // A key the header cannot carry, past the checks that refuse it earlier.
    let client = Client::builder(ApiKey::unchecked("k\u{e9}y"))
        .base_url(&server.base_url)
        .build()
        .unwrap();
    let mut tally = crate::fetch::client::Tally::default();
    let error = client
        .scrape_counted(
            &ScrapeRequest::new("https://example.com/"),
            3,
            None,
            &mut tally,
        )
        .unwrap_err();
    assert_eq!(error.code(), "network_error", "{error}");
    assert_eq!(
        (tally.attempts, tally.sent),
        (1, 0),
        "not repeated, not sent"
    );
    assert!(server.requests().is_empty());
}

#[test]
fn a_dotenv_file_saved_with_a_byte_order_mark_or_an_open_quote_still_gives_its_key() {
    for dotenv in [
        "\u{feff}OXYLABS_WEB_API_KEY=abc123\n",
        "OXYLABS_WEB_API_KEY=\"abc123\n",
    ] {
        let client = settings(&[], Some(dotenv))
            .unwrap()
            .unwrap_or_else(|| panic!("no key read from {dotenv:?}"));
        assert_eq!(client.redact("abc123"), "***", "{dotenv:?}");
    }
}
