//! A call that cannot be made says why, whether or not a key is set: the URL, the options and
//! the fetch options are checked before the key, and before any request.
#![cfg(feature = "fetch")]

use html_to_markdown_converter::Options;
use html_to_markdown_converter::fetch::__private as surface;
use html_to_markdown_converter::fetch::{ApiKey, Client, Error, FetchOptions};

/// A client whose Web API address refuses connections: a call that reached it would fail with
/// `network_error`, not the code a test expects.
fn unreachable_client() -> Result<Client, Error> {
    Client::builder(ApiKey::new("fake-key-for-tests")?)
        .base_url("http://127.0.0.1:9")
        .build()
}

#[test]
fn a_bad_url_is_invalid_url_with_or_without_a_key() {
    let client = unreachable_client().expect("a client");
    for url in [
        "not a url",
        "ftp://example.com/",
        "http://printer.local/",
        "http://db.internal/",
        "http://nas.lan/",
        "http://router.home.arpa/",
        "http://100.64.0.1/",
    ] {
        let error = surface::convert_url(url, &Options::new(), None, &FetchOptions::new())
            .expect_err("refused");
        assert_eq!(error.code(), "invalid_url", "{url}: {error}");
        let error = client
            .convert_url(url, &Options::new())
            .expect_err("refused");
        assert_eq!(error.code(), "invalid_url", "{url}: {error}");
    }
}

#[test]
fn bad_options_are_invalid_option_with_or_without_a_key() {
    let client = unreachable_client().expect("a client");
    let url = "https://example.com/";
    let bad_options = Options::new().with_max_tokens(0);
    let bad_fetch = FetchOptions::new().with_max_requests(0);
    for (options, fetch) in [
        (&bad_options, &FetchOptions::new()),
        (&Options::new(), &bad_fetch),
    ] {
        let error = surface::convert_url(url, options, None, fetch).expect_err("refused");
        assert_eq!(error.code(), "invalid_option", "{error}");
        let error = client
            .with_fetch_options(fetch.clone())
            .convert_url(url, options)
            .expect_err("refused");
        assert_eq!(error.code(), "invalid_option", "{error}");
    }
}

#[test]
fn credentials_in_a_refused_url_are_never_repeated() {
    let client = unreachable_client().expect("a client");
    for url in [
        "https://user:s3cret@exämple.com/",
        "http://user:s3cret@ex ample.com/",
        "https://user:s3cret@[::1/",
        "ftp://user:s3cret@example.com/",
        "https://user:s3cret@localhost/",
    ] {
        for error in [
            surface::convert_url(url, &Options::new(), None, &FetchOptions::new())
                .expect_err("refused"),
            client
                .convert_url(url, &Options::new())
                .expect_err("refused"),
        ] {
            let text = error.to_string();
            assert!(
                !text.contains("s3cret") && !text.contains("user:"),
                "{url}: {text}"
            );
        }
    }
}

#[test]
fn credentials_in_a_refused_base_url_are_never_repeated() {
    let key = ApiKey::new("fake-key-for-tests").expect("a key");
    let error = Client::builder(key)
        .base_url("https://user:s3cret@api.example.com/")
        .build()
        .expect_err("refused");
    assert!(!error.to_string().contains("s3cret"), "{error}");
}

#[test]
fn a_base_url_whose_host_is_not_ascii_is_refused() {
    for url in [
        "https://Bücher.de/",
        "https://B%C3%BCcher.de/",
        "file://Bü@ex.com/",
    ] {
        let key = ApiKey::new("fake-key-for-tests").expect("a key");
        let error = Client::builder(key)
            .base_url(url)
            .build()
            .expect_err("refused");
        assert_eq!(error.code(), "invalid_option", "{url}: {error}");
    }
}
