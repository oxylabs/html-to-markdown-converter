//! Refetching and URL conversion against a scripted Web API.

use std::sync::Arc;
use std::time::Duration;

use crate::{Conversion, Options, SourceKind, Verdict, WarningCode};
use serde_json::{Value, json};

use crate::fetch::__private::{self as surface, Names};
use crate::fetch::client::Pause;
use crate::fetch::mock::{Reply, Server};
use crate::fetch::{ApiKey, Client, FetchOptions, JsRender, RateLimit};

const ARTICLE: &str = "<html><head><title>New wing</title><meta name=\"description\" content=\"The museum's new wing.\"></head><body><main><h1>The museum opens its new wing</h1><p>The museum opens its new wing on Saturday. The building doubles the space for the permanent collection, and the first exhibition shows paintings that have been in storage for decades. Entry is free for the first month, and guided tours start every hour from the main hall.</p><p>The architects kept the old facade and added a glass roof over the courtyard, which now holds the café and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays.</p><p>Schools can book free workshops in the new education rooms on the ground floor, which open in the spring. The museum also plans a series of evening talks about the restored paintings, with the conservators who worked on them.</p></main></body></html>";
const CHALLENGE: &str = "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body><div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">example.com</h1><p>Verifying you are human. This may take a few seconds.</p></div></div><script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script></body></html>";
const SHELL: &str = "<!DOCTYPE html><html><head><title>React App</title></head><body><noscript>You need to enable JavaScript to run this app.</noscript><div id=\"root\"></div><script src=\"/static/js/main.4f1a2b.js\"></script></body></html>";
const THIN: &str = "<!DOCTYPE html><html><head><title>Office closed</title></head><body><h1>Office closed</h1><p>Our office is closed on Friday for the public holiday. We reopen on Monday at nine.</p><script src=\"/analytics.js\"></script><script src=\"/tag.js\"></script><script>track()</script></body></html>";
/// A page with almost no text, as a page that only scripts fill gets when fetched plainly.
const EMPTY_PAGE: &str = "<!DOCTYPE html><html><head><title>Shop</title></head><body><p>Loading</p><script src=\"/app.js\"></script></body></html>";

fn client(server: &Server) -> Client {
    client_with_timeout(server, 5)
}

fn client_with_timeout(server: &Server, seconds: u64) -> Client {
    let pause = Pause {
        sleep: Arc::new(|_| {}),
        jitter: Arc::new(|| 0.0),
    };
    Client::builder(ApiKey::new("fallback-test-key").unwrap())
        .base_url(&server.base_url)
        .timeout(Duration::from_secs(seconds))
        .pause(pause)
        .build()
        .unwrap()
}

/// An answer of the shape the Web API gives: the page's status is in the result's metadata.
fn page(html: &str, final_url: &str, status: u16) -> Reply {
    Reply::json(
        200,
        &json!({
            "results": [{"html": html, "metadata": {
                "url": final_url,
                "statuses": {"http_request": {"code": status, "tag": "HTTP"}}
            }}],
            "metadata": {"request_id": "req-1"}
        })
        .to_string(),
    )
}

fn at(url: &str) -> Options {
    Options::new().with_url(url)
}

/// How the command line names its refetch switch and URL option.
const CLI: Names = Names {
    switch: "--refetch",
    url: "--url",
};

/// `html` converted with `options`, then refetched through `client` when it needs it.
fn refetch(client: &Client, html: &str, options: &Options, fetch: &FetchOptions) -> Conversion {
    let given = crate::convert(html, options).unwrap();
    client
        .with_fetch_options(fetch.clone())
        .refetch(given, options)
        .unwrap()
}

fn codes(conversion: &Conversion) -> Vec<&'static str> {
    conversion
        .warnings()
        .iter()
        .map(|w| w.code().as_str())
        .collect()
}

fn message(conversion: &Conversion, code: WarningCode) -> &str {
    conversion
        .warnings()
        .iter()
        .find(|w| w.code() == code)
        .unwrap_or_else(|| panic!("no {}: {:?}", code.as_str(), conversion.warnings()))
        .message()
}

/// The request bodies the server received.
fn bodies(server: &Server) -> Vec<Value> {
    server
        .requests()
        .iter()
        .map(|r| serde_json::from_str(&r.body).unwrap())
        .collect()
}

#[test]
fn usable_html_is_never_re_fetched() {
    let server = Server::start(vec![page("never", "https://example.com/", 200)]);
    let client = client(&server);
    for html in [ARTICLE, THIN] {
        let conversion = refetch(
            &client,
            html,
            &at("https://example.com/"),
            &FetchOptions::new(),
        );
        assert!(
            !codes(&conversion)
                .iter()
                .any(|c| c.starts_with("fallback") || c.starts_with("fetched"))
        );
        assert_eq!(conversion.source().kind(), SourceKind::Input);
    }
    assert!(server.requests().is_empty());
}

#[test]
fn without_a_key_the_result_says_how_to_get_the_page() {
    // Refetching not asked for (the command line without --refetch): how to get the page.
    let options = at("https://example.com/");
    let conversion = surface::advise(crate::convert(CHALLENGE, &options).unwrap(), CLI);
    assert_eq!(
        codes(&conversion),
        ["content_unusable", "fallback_not_configured"]
    );
    let unusable = message(&conversion, WarningCode::ContentUnusable);
    assert!(
        unusable.starts_with("the HTML looks like a verification") && !unusable.contains(';'),
        "{unusable}"
    );
    let fix = message(&conversion, WarningCode::FallbackNotConfigured);
    assert!(
        fix.contains("OXYLABS_WEB_API_KEY") && fix.contains("--refetch") && !fix.contains("MCP"),
        "{fix}"
    );

    // Refetching asked for, but no key is set.
    let given = crate::convert(CHALLENGE, &options).unwrap();
    let conversion = surface::refetch(given, &options, None, &FetchOptions::new(), CLI).unwrap();
    let fix = message(&conversion, WarningCode::FallbackNotConfigured);
    assert!(
        fix.starts_with("refetching is on, but no Oxylabs Web API key is set"),
        "{fix}"
    );
}

#[test]
fn the_advice_leaves_usable_pages_alone() {
    let given = crate::convert(ARTICLE, &at("https://example.com/")).unwrap();
    assert_eq!(surface::advise(given.clone(), CLI), given);
}

#[test]
fn without_the_page_url_nothing_can_be_fetched() {
    let server = Server::start(vec![page("never", "https://example.com/", 200)]);
    let client = client(&server);
    let given = || crate::convert(SHELL, &Options::new()).unwrap();
    let conversion = surface::refetch(
        given(),
        &Options::new(),
        Some(&client),
        &FetchOptions::new(),
        CLI,
    )
    .unwrap();
    assert_eq!(codes(&conversion), ["content_unusable", "fallback_no_url"]);
    assert!(message(&conversion, WarningCode::FallbackNoUrl).contains("(--url)"));
    // Rust callers are told the Rust name of the option.
    let conversion = client.refetch(given(), &Options::new()).unwrap();
    assert!(message(&conversion, WarningCode::FallbackNoUrl).contains("(Options::with_url)"));
    assert!(server.requests().is_empty());
}

#[test]
fn a_blocked_page_is_replaced_by_the_fetched_one() {
    let server = Server::start(vec![page(
        ARTICLE,
        "https://www.example.com/news/wing",
        200,
    )]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        CHALLENGE,
        &at("https://example.com/news/wing"),
        &FetchOptions::new(),
    );
    assert!(
        conversion
            .markdown()
            .contains("# The museum opens its new wing"),
        "{}",
        conversion.markdown()
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Ok);
    assert_eq!(
        conversion.metadata().url(),
        Some("https://www.example.com/news/wing")
    );
    assert_eq!(
        conversion.metadata().description(),
        Some("The museum's new wing.")
    );
    let source = conversion.source();
    assert_eq!(source.kind(), SourceKind::Oxylabs);
    assert_eq!(
        source.final_url(),
        Some("https://www.example.com/news/wing")
    );
    assert_eq!((source.request_id(), source.requests()), (Some("req-1"), 1));
    assert_eq!(codes(&conversion), ["fetched_via_oxylabs"]);
    // The test server is not the Web API's own address, so the note names it; code set it, not
    // OXYLABS_BASE_URL, so the note does not name the variable.
    assert_eq!(
        message(&conversion, WarningCode::FetchedViaOxylabs),
        format!(
            "the page was fetched through the Oxylabs Web API at {}: https://www.example.com/news/wing (1 request, request req-1)",
            server.base_url
        )
    );
    // A verification page is fetched without JavaScript first: rendering is for pages that
    // need JavaScript to show their content.
    assert_eq!(
        bodies(&server),
        [json!({"url": "https://example.com/news/wing", "output": ["html"]})]
    );
}

#[test]
fn bytes_are_re_fetched_the_same_way() {
    let server = Server::start(vec![page(ARTICLE, "https://example.com/", 200)]);
    let client = client(&server);
    let conversion = client
        .convert_bytes(CHALLENGE.as_bytes(), &at("https://example.com/"))
        .unwrap();
    assert_eq!(conversion.source().kind(), SourceKind::Oxylabs);
}

#[test]
fn a_client_converts_and_refetches_only_html_that_needs_it() {
    let server = Server::start(vec![page(ARTICLE, "https://example.com/", 200)]);
    let client = client(&server);
    let options = at("https://example.com/");
    let usable = client.convert(ARTICLE, &options).unwrap();
    assert_eq!(usable, crate::convert(ARTICLE, &options).unwrap());
    assert!(server.requests().is_empty());
    let fetched = client.convert(CHALLENGE, &options).unwrap();
    assert_eq!(fetched.source().kind(), SourceKind::Oxylabs);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn fetch_options_belong_to_the_client_they_are_set_on() {
    let server = Server::start(vec![
        page(ARTICLE, "https://example.com/", 200),
        page(ARTICLE, "https://example.com/", 200),
    ]);
    let client = client(&server);
    let german = client.with_fetch_options(FetchOptions::new().with_location("DE"));
    // The copy shares the client's connections, key and request limit.
    assert!(Arc::ptr_eq(&client.inner, &german.inner));
    assert_eq!(german.fetch_options().location(), Some("DE"));
    assert_eq!(client.fetch_options(), &FetchOptions::new());
    german
        .convert_url("https://example.com/", &Options::new())
        .unwrap();
    client
        .convert_url("https://example.com/", &Options::new())
        .unwrap();
    let bodies = bodies(&server);
    assert_eq!(bodies[0]["location"], "DE");
    assert!(bodies[1].get("location").is_none(), "{:?}", bodies[1]);
}

#[test]
fn bad_fetch_options_on_a_client_are_an_error_before_any_request() {
    let server = Server::start(vec![page("never", "https://example.com/", 200)]);
    let client = client(&server).with_fetch_options(FetchOptions::new().with_max_requests(0));
    let options = at("https://example.com/");
    for error in [
        client.convert(CHALLENGE, &options).unwrap_err(),
        client
            .convert_bytes(CHALLENGE.as_bytes(), &options)
            .unwrap_err(),
        client
            .convert_url("https://example.com/", &options)
            .unwrap_err(),
    ] {
        assert_eq!(error.code(), "invalid_option", "{error}");
    }
    assert!(server.requests().is_empty());
}

#[test]
fn a_page_still_blocked_after_fetching_says_so() {
    let server = Server::start(vec![page(CHALLENGE, "https://example.com/", 200)]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        CHALLENGE,
        &at("https://example.com/"),
        &FetchOptions::new(),
    );
    assert_eq!(
        codes(&conversion),
        ["content_unusable", "fetched_via_oxylabs"]
    );
    let unusable = message(&conversion, WarningCode::ContentUnusable);
    assert!(
        unusable.ends_with(", even after fetching it through the Oxylabs Web API")
            && !unusable.contains(';'),
        "{unusable}"
    );
    // A block page after a fetch is not tried again.
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_failed_fetch_returns_the_given_html_and_why() {
    let error = r##"{"title":"INVALID_BODY_PROPERTY","errors":[{"pointer":"#/url","detail":"Value not supported."}]}"##;
    let server = Server::start(vec![Reply::json(400, error)]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        CHALLENGE,
        &at("https://example.com/blocked"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.source().kind(), SourceKind::Input);
    assert_eq!(conversion.signals().verdict(), Verdict::Challenge);
    assert_eq!(codes(&conversion), ["content_unusable", "fallback_failed"]);
    let failure = message(&conversion, WarningCode::FallbackFailed);
    assert!(
        failure.contains("INVALID_BODY_PROPERTY")
            && failure.contains("#/url")
            && failure.ends_with("this is the conversion of the given HTML"),
        "{failure}"
    );
}

#[test]
fn a_local_url_is_refused_without_a_request() {
    let server = Server::start(vec![page("never", "https://example.com/", 200)]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        CHALLENGE,
        &at("http://localhost:3000/"),
        &FetchOptions::new(),
    );
    assert!(message(&conversion, WarningCode::FallbackFailed).contains("localhost"));
    assert!(server.requests().is_empty());
}

#[test]
fn a_javascript_shell_is_fetched_with_javascript_first() {
    let server = Server::start(vec![page(ARTICLE, "https://app.example.com/", 200)]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        SHELL,
        &at("https://app.example.com/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.source().requests(), 1);
    assert_eq!(bodies(&server)[0]["run_js"], true);
}

#[test]
fn a_short_page_with_content_is_not_fetched_again() {
    // A short page has its content; fetching it again would only cost a request.
    let server = Server::start(vec![
        page(THIN, "https://example.com/", 200),
        page(ARTICLE, "https://example.com/", 200),
    ]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.com/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Thin);
    assert_eq!(conversion.source().requests(), 1);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_page_that_stays_nearly_empty_is_fetched_once_more_with_javascript() {
    let server = Server::start(vec![
        page(EMPTY_PAGE, "https://example.com/", 200),
        page(ARTICLE, "https://example.com/", 200),
    ]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.com/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Ok);
    assert_eq!(conversion.source().requests(), 2);
    let bodies = bodies(&server);
    assert_eq!(
        (bodies[0].get("run_js"), &bodies[1]["run_js"]),
        (None, &json!(true))
    );
    assert!(message(&conversion, WarningCode::FetchedViaOxylabs).contains("(2 requests"));
}

#[test]
fn a_country_domain_is_fetched_from_its_country_last() {
    let server = Server::start(vec![
        page("", "https://example.fr/", 200),
        page(SHELL, "https://example.fr/", 200),
        page(ARTICLE, "https://example.fr/", 200),
    ]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.fr/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Ok);
    assert_eq!(conversion.source().requests(), 3);
    assert_eq!(
        bodies(&server)[2],
        json!({"url": "https://example.fr/", "output": ["html"], "run_js": true, "location": "FR"})
    );
}

#[test]
fn a_later_request_that_fails_is_a_warning() {
    let refused = || Reply::json(401, r#"{"title": "Unauthorized", "status": 401}"#);
    let server = Server::start(vec![
        page(EMPTY_PAGE, "https://example.fr/", 200),
        refused(),
        refused(),
    ]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.fr/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Empty);
    assert_eq!(conversion.source().requests(), 3);
    let failed = conversion
        .warnings()
        .iter()
        .find(|w| w.code() == WarningCode::FallbackFailed)
        .unwrap();
    assert_eq!(failed.count(), 2);
    let message = failed.message();
    let (javascript, country) = message.split_once("; fetching").unwrap_or_default();
    assert!(
        javascript.contains("again with JavaScript") && javascript.contains("401"),
        "{message}"
    );
    assert!(
        country.contains("again from FR") && country.contains("401"),
        "{message}"
    );
}

#[test]
fn a_wait_longer_than_the_time_left_ends_the_call_with_the_answer() {
    let server = Server::start(vec![
        Reply::json(503, r#"{"title": "Service Unavailable", "status": 503}"#)
            .header("Retry-After", "25"),
        page(ARTICLE, "https://example.com/", 200),
    ]);
    let slept = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&slept);
    let pause = Pause {
        sleep: Arc::new(move |wait| seen.lock().unwrap().push(wait)),
        jitter: Arc::new(|| 0.0),
    };
    let client = Client::builder(ApiKey::new("fallback-test-key").unwrap())
        .base_url(&server.base_url)
        .timeout(Duration::from_secs(5))
        .pause(pause)
        .build()
        .unwrap();
    let fetch = FetchOptions::new().with_time_limit(Duration::from_secs(10));
    let error = client
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &Options::new())
        .unwrap_err();
    assert_eq!(error.code(), "oxylabs_api_error", "{error}");
    assert!(error.to_string().contains("503"), "{error}");
    assert!(
        slept.lock().unwrap().is_empty(),
        "no wait past the time limit"
    );
    assert_eq!(bodies(&server).len(), 1);
}

#[test]
fn the_request_limit_stops_the_ladder() {
    let server = Server::start(vec![
        page(EMPTY_PAGE, "https://example.fr/", 200),
        page(ARTICLE, "https://example.fr/", 200),
    ]);
    let client = client(&server);
    let fetch = FetchOptions::new().with_max_requests(1);
    let conversion = refetch(&client, "", &at("https://example.fr/"), &fetch);
    assert_eq!(conversion.signals().verdict(), Verdict::Empty);
    assert_eq!(conversion.source().requests(), 1);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn repeats_of_a_failed_request_count_toward_the_limit() {
    let unavailable = || Reply::json(503, r#"{"title":"SERVICE_UNAVAILABLE"}"#);
    let server = Server::start(vec![
        unavailable(),
        unavailable(),
        page(EMPTY_PAGE, "https://example.fr/", 200),
        page(ARTICLE, "https://example.fr/", 200),
    ]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.fr/"),
        &FetchOptions::new(),
    );
    // Three requests went into the first fetch, so the thin page is not fetched again.
    assert_eq!(
        (
            conversion.signals().verdict(),
            conversion.source().requests()
        ),
        (Verdict::Empty, 3)
    );
    assert_eq!(server.requests().len(), 3);
}

#[test]
fn javascript_can_be_turned_off_or_on_for_every_request() {
    let server = Server::start(vec![page(EMPTY_PAGE, "https://example.com/", 200)]);
    let client = client(&server);
    let off = FetchOptions::new().with_js_render(JsRender::Never);
    let conversion = refetch(&client, SHELL, &at("https://example.com/"), &off);
    assert_eq!(conversion.source().requests(), 1);
    assert_eq!(bodies(&server)[0].get("run_js"), None);

    let server = Server::start(vec![page(ARTICLE, "https://example.com/", 200)]);
    let client = self::client(&server);
    let always = FetchOptions::new().with_js_render(JsRender::Always);
    refetch(&client, CHALLENGE, &at("https://example.com/"), &always);
    assert_eq!(bodies(&server)[0]["run_js"], true);
}

#[test]
fn a_chosen_country_is_used_for_every_request() {
    let server = Server::start(vec![
        page("", "https://example.fr/", 200),
        page("", "https://example.fr/", 200),
        page(ARTICLE, "https://example.fr/", 200),
    ]);
    let client = client(&server);
    let fetch = FetchOptions::new().with_location("de");
    refetch(&client, "", &at("https://example.fr/"), &fetch);
    let bodies = bodies(&server);
    assert_eq!(bodies.len(), 2, "no country step when a country is chosen");
    assert!(bodies.iter().all(|body| body["location"] == "DE"));
}

#[test]
fn the_fetched_page_is_judged_by_its_own_status() {
    let server = Server::start(vec![page(EMPTY_PAGE, "https://example.com/", 200)]);
    let client = client(&server);
    let options = at("https://example.com/").with_http_status(403);
    let conversion = refetch(
        &client,
        CHALLENGE,
        &options,
        &FetchOptions::new().with_max_requests(1),
    );
    // A short page with the given HTML's 403 would be an access-denied page.
    assert_eq!(conversion.signals().verdict(), Verdict::Empty);
}

#[test]
fn bad_fetch_options_are_an_error_before_anything_else() {
    let server = Server::start(vec![page("never", "https://example.com/", 200)]);
    let client = client(&server);
    let options = at("https://example.com/");
    for fetch in [
        FetchOptions::new().with_max_requests(0),
        FetchOptions::new().with_max_requests(4),
        FetchOptions::new().with_location("Germany"),
    ] {
        assert_eq!(
            surface::check(&fetch).unwrap_err().code(),
            "invalid_option",
            "{fetch:?}"
        );
        let given = crate::convert(CHALLENGE, &options).unwrap();
        let error = surface::refetch(given, &options, None, &fetch, CLI).unwrap_err();
        assert_eq!(error.code(), "invalid_option", "{fetch:?}");
        let given = crate::convert(CHALLENGE, &options).unwrap();
        let error = client
            .with_fetch_options(fetch.clone())
            .refetch(given, &options)
            .unwrap_err();
        assert_eq!(error.code(), "invalid_option", "{fetch:?}");
    }
    assert!(server.requests().is_empty());
}

#[test]
fn converting_a_url_needs_a_key() {
    let error = surface::convert_url(
        "https://example.com/",
        &Options::new(),
        None,
        &FetchOptions::new(),
    )
    .unwrap_err();
    assert_eq!(error.code(), "fallback_not_configured");
    assert_eq!(
        error.to_string(),
        "converting a URL needs the Oxylabs Web API: set OXYLABS_WEB_API_KEY, or fetch the page yourself and convert its HTML"
    );
    assert!(error.to_string().contains("OXYLABS_WEB_API_KEY"), "{error}");
}

#[test]
fn converting_a_url_fetches_and_converts_it() {
    let server = Server::start(vec![page(ARTICLE, "https://www.example.com/wing", 200)]);
    let client = client(&server);
    // A URL conversion is consent enough: the switch stays off.
    let conversion = client
        .convert_url("https://example.com/wing", &Options::new())
        .unwrap();
    assert!(
        conversion
            .markdown()
            .contains("# The museum opens its new wing")
    );
    assert_eq!(
        conversion.metadata().url(),
        Some("https://www.example.com/wing")
    );
    assert_eq!(conversion.source().kind(), SourceKind::Oxylabs);
    assert_eq!(codes(&conversion), ["fetched_via_oxylabs"]);
}

#[test]
fn a_fetched_page_that_does_not_exist_is_an_error_page_and_not_fetched_again() {
    // Only its status tells what the fetched page is: an error page is never fetched again,
    // though a nearly empty page would be.
    let server = Server::start(vec![
        page(EMPTY_PAGE, "https://example.com/gone", 404),
        page(ARTICLE, "https://example.com/gone", 200),
    ]);
    let client = client(&server);
    let options = at("https://example.com/gone");
    let conversion = refetch(&client, CHALLENGE, &options, &FetchOptions::new());
    assert_eq!(conversion.signals().verdict(), Verdict::ErrorPage);
    assert_eq!(conversion.source().requests(), 1);
    assert_eq!(bodies(&server).len(), 1);
}

#[test]
fn converting_a_url_reports_failures_as_errors() {
    let server = Server::start(vec![Reply::json(
        429,
        r#"{"title":"QUOTA_EXCEEDED","detail":"The quota is used up."}"#,
    )]);
    let client = client(&server);
    let error = client
        .convert_url("https://example.com/", &Options::new())
        .unwrap_err();
    assert_eq!(error.code(), "oxylabs_api_error");
    assert!(error.to_string().contains("QUOTA_EXCEEDED"));
}

#[test]
fn converting_a_url_checks_everything_before_paying() {
    let server = Server::start(vec![page("never", "https://example.com/", 200)]);
    let client = client(&server);
    let fetch = FetchOptions::new();
    let refused = client
        .with_fetch_options(fetch.clone())
        .convert_url("http://10.0.0.1/", &Options::new())
        .unwrap_err();
    assert_eq!(refused.code(), "invalid_url");
    let bad_options = Options::new().with_max_tokens(0);
    let error = client
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &bad_options)
        .unwrap_err();
    assert_eq!(error.code(), "invalid_option");
    let error = client
        .with_fetch_options(FetchOptions::new().with_max_requests(9))
        .convert_url("https://example.com/", &Options::new())
        .unwrap_err();
    assert_eq!(error.code(), "invalid_option");
    assert!(server.requests().is_empty());
}

#[test]
fn a_still_blocked_url_says_so_without_the_advice_to_fetch_it() {
    let server = Server::start(vec![page(CHALLENGE, "https://example.com/", 200)]);
    let client = client(&server);
    let conversion = client
        .convert_url("https://example.com/", &Options::new())
        .unwrap();
    let unusable = message(&conversion, WarningCode::ContentUnusable);
    assert!(
        unusable.ends_with("even after fetching it through the Oxylabs Web API")
            && !unusable.contains("refetch"),
        "{unusable}"
    );
}

#[test]
fn the_process_limit_stops_requests_across_calls() {
    let server = Server::start(vec![
        page(ARTICLE, "https://example.com/", 200),
        page(ARTICLE, "https://example.com/", 200),
    ]);
    let pause = Pause {
        sleep: Arc::new(|_| {}),
        jitter: Arc::new(|| 0.0),
    };
    let client = Client::builder(ApiKey::new("fallback-test-key").unwrap())
        .base_url(&server.base_url)
        .rate_limit(RateLimit::parse("1/1h").unwrap())
        .pause(pause)
        .build()
        .unwrap();
    let fetch = FetchOptions::new();
    client
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &Options::new())
        .unwrap();
    let error = client
        .clone()
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &Options::new())
        .unwrap_err();
    assert_eq!(error.code(), "request_limit_reached");
    assert!(error.to_string().contains("1/1h"), "{error}");
    // With the fallback, the limit is a failed fetch, not an error.
    let conversion = refetch(
        &client,
        CHALLENGE,
        &at("https://example.com/"),
        &FetchOptions::new(),
    );
    assert!(message(&conversion, WarningCode::FallbackFailed).contains("limit of 1/1h"));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn attempts_that_find_no_connection_are_not_counted_as_requests() {
    // One answer, then the server is gone: the JavaScript step finds no connection, twice.
    let server = Server::start(vec![page(EMPTY_PAGE, "https://example.com/", 200)]);
    let client = client(&server);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.com/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Empty);
    assert_eq!(conversion.source().requests(), 1);
    assert!(message(&conversion, WarningCode::FetchedViaOxylabs).contains("(1 request,"));
}

#[test]
fn attempts_whose_connection_is_never_answered_are_not_counted_as_requests() {
    // One answer, then the server takes no more connections: the JavaScript step's are never
    // answered, and its requests' time limit (2 s) ends before the time to connect would.
    let server = Server::start_then_unanswered(vec![page(EMPTY_PAGE, "https://example.com/", 200)]);
    let client = client_with_timeout(&server, 2);
    let conversion = refetch(
        &client,
        "",
        &at("https://example.com/"),
        &FetchOptions::new(),
    );
    assert_eq!(conversion.signals().verdict(), Verdict::Empty);
    assert_eq!(conversion.source().requests(), 1);
    assert!(message(&conversion, WarningCode::FetchedViaOxylabs).contains("(1 request,"));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn the_call_time_limit_cuts_each_request_short() {
    let server = Server::start(vec![
        page(ARTICLE, "https://example.com/", 200).delay(std::time::Duration::from_secs(4)),
    ]);
    let client = client(&server);
    let fetch = FetchOptions::new().with_time_limit(Duration::from_secs(2));
    let started = std::time::Instant::now();
    let error = client
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &Options::new())
        .unwrap_err();
    assert_eq!(error.code(), "oxylabs_timeout");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_one_second_time_limit_still_fetches_and_never_says_zero_seconds() {
    let server = Server::start(vec![page(ARTICLE, "https://example.com/", 200)]);
    let api = client(&server);
    let fetch = FetchOptions::new().with_time_limit(Duration::from_secs(1));
    let fetched = api
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &Options::new())
        .unwrap();
    assert_eq!(fetched.source().requests(), 1);

    let server = Server::start(vec![
        page(ARTICLE, "https://example.com/", 200).delay(std::time::Duration::from_secs(3)),
    ]);
    let api = client(&server);
    let error = api
        .with_fetch_options(fetch.clone())
        .convert_url("https://example.com/", &Options::new())
        .unwrap_err();
    assert_eq!(error.code(), "oxylabs_timeout");
    assert!(error.to_string().contains("within 1 s"), "{error}");
}

#[test]
fn a_time_limit_outside_one_hour_is_refused() {
    for secs in [0, 3601] {
        let fetch = FetchOptions::new().with_time_limit(Duration::from_secs(secs));
        let error = surface::convert_url("https://example.com/", &Options::new(), None, &fetch)
            .unwrap_err();
        // The limit is checked before the key.
        assert_eq!(error.code(), "invalid_option", "{secs}");
        let given = crate::convert("<p>x</p>", &Options::new()).unwrap();
        let error = surface::refetch(given, &Options::new(), None, &fetch, CLI).unwrap_err();
        assert_eq!(error.code(), "invalid_option", "{secs}");
    }
}

#[test]
fn a_page_not_in_utf_8_is_read_in_its_own_encoding() {
    // The Web API's HTML of a Shift_JIS page: each byte that is not UTF-8 written as `\xNN`.
    // 夏目漱石 is 89 C4 96 DA 9F F9 90 CE, where C4 96 and DA 9F happen to be UTF-8 (Ė, ڟ).
    let html = r#"<?xml version="1.0" encoding="Shift_JIS"?><html><head><meta http-equiv="Content-Type" content="text/html;charset=Shift_JIS"><title>\x82\xb1\x82\xb1\x82\xeb</title></head><body><h1>\x82\xb1\x82\xb1\x82\xeb</h1><p>\x89Ėڟ\xf9\x90\xce</p></body></html>"#;
    let server = Server::start(vec![page(html, "https://example.jp/kokoro.html", 200)]);
    let conversion = client(&server)
        .convert_url(
            "https://example.jp/kokoro.html",
            &Options::new().with_mode(crate::Mode::Full),
        )
        .unwrap();
    assert_eq!(conversion.markdown(), "# こころ\n\n夏目漱石\n");
    let server = Server::start(vec![page(html, "https://example.jp/kokoro.html", 200)]);
    let fetched = client(&server)
        .fetch_url("https://example.jp/kokoro.html", &Options::new())
        .unwrap();
    assert!(
        fetched
            .html()
            .windows(6)
            .any(|w| w == b"\x82\xb1\x82\xb1\x82\xeb"),
        "the page's own Shift_JIS bytes"
    );
    assert_eq!(fetched.conversion().metadata().title(), Some("こころ"));
    assert_eq!(conversion.metadata().title(), Some("こころ"));
    assert!(
        !codes(&conversion).contains(&"invalid_bytes_replaced"),
        "{:?}",
        conversion.warnings()
    );
}

#[test]
fn the_fetched_html_reads_back_as_it_was_converted() {
    // The Web API gives the page as text; a `<meta>` (or the caller) naming another encoding
    // no longer applies to it, and the bytes kept say so.
    let html = "<html><head><meta charset=\"windows-1252\"><title>Café</title></head><body><h1>Café naïve</h1></body></html>";
    let plain = "<html><head><title>Café</title></head><body><h1>Café naïve</h1></body></html>";
    let full = Options::new().with_mode(crate::Mode::Full);
    for (page_html, options) in [
        (html, full.clone()),
        (plain, full.clone().with_charset("windows-1252")),
        (plain, full.clone()),
    ] {
        let server = Server::start(vec![page(page_html, "https://example.fr/", 200)]);
        let fetched = client(&server)
            .fetch_url("https://example.fr/", &options)
            .unwrap();
        assert_eq!(fetched.conversion().markdown(), "# Café naïve\n");
        let again = crate::convert_bytes(fetched.html(), &options).unwrap();
        assert_eq!(
            again.markdown(),
            fetched.conversion().markdown(),
            "{page_html}"
        );
    }
    // A page without another encoding keeps its bytes as they were.
    let server = Server::start(vec![page(plain, "https://example.fr/", 200)]);
    let fetched = client(&server)
        .fetch_url("https://example.fr/", &full)
        .unwrap();
    assert_eq!(fetched.html(), plain.as_bytes());
}

#[test]
fn the_charset_option_reads_a_fetched_page_that_declares_no_encoding() {
    let html =
        r"<html><head><title>Caf\xe9</title></head><body><h1>Caf\xe9 cr\xe8me</h1></body></html>";
    let fetch = |options: &Options| {
        let server = Server::start(vec![page(html, "https://example.fr/", 200)]);
        client(&server)
            .convert_url(
                "https://example.fr/",
                &options.clone().with_mode(crate::Mode::Full),
            )
            .unwrap()
            .markdown()
            .to_owned()
    };
    assert_eq!(fetch(&Options::new()), "# Caf\\xe9 cr\\xe8me\n");
    assert_eq!(
        fetch(&Options::new().with_charset("windows-1252")),
        "# Café crème\n"
    );
}
