//! A page URL with a user name and password: the converter uses the address and never copies
//! the credentials into the Markdown, the metadata or the links.

use html_to_markdown_converter::{Options, convert};

#[test]
fn credentials_in_the_page_url_never_reach_the_output() {
    let html = "<title>T</title><main><h1>Notes</h1><p>See <a href=\"next\">the next page</a> \
                and <img src=\"/i.png\" alt=\"a chart\"> for more.</p></main>";
    for url in [
        "https://user:secret@example.com/docs/a",
        "https://user@example.com/docs/a",
    ] {
        let options = Options::new()
            .with_url(url)
            .with_images(html_to_markdown_converter::Images::Keep);
        let result = convert(html, &options).expect("converts");
        let json = serde_json::to_string(&result).expect("serializes");
        for text in [result.markdown(), json.as_str()] {
            assert!(!text.contains("user"), "{url}: {text}");
            assert!(!text.contains("secret"), "{url}: {text}");
        }
        assert!(
            result.markdown().contains("https://example.com/docs/next"),
            "{}",
            result.markdown()
        );
        assert_eq!(result.metadata().url(), Some("https://example.com/docs/a"));
    }
}

#[test]
fn credentials_in_a_page_url_written_without_two_slashes_never_reach_the_output() {
    // URL parsers read these as `https://user:secret@ex.com/a/`.
    for url in [
        "https:user:secret@ex.com/a/",
        "https:/user:secret@ex.com/a/",
        "https:///user:secret@ex.com/a/",
        "https:\\\\user:secret@ex.com/a/",
    ] {
        let options = Options::new()
            .with_url(url)
            .with_mode(html_to_markdown_converter::Mode::Full);
        let result = convert("<a href=\"/x\">x</a>", &options).expect("converts");
        assert_eq!(result.markdown(), "[x](https://ex.com/x)\n", "{url}");
        assert_eq!(result.metadata().url(), Some("https://ex.com/a/"), "{url}");
    }
}

#[test]
fn a_page_url_without_credentials_stays_as_written() {
    for url in [
        "https://EXAMPLE.com",
        "https://Example.COM/docs/a?b=c#d",
        "http:example.com/a",
        "https:/example.com/a/",
        "https://example.com/a@b",
    ] {
        let options = Options::new().with_url(url);
        let result = convert("<p>Text.</p>", &options).expect("converts");
        assert_eq!(result.metadata().url(), Some(url));
    }
}

#[test]
fn a_rejected_page_url_is_named_without_its_credentials() {
    let error = convert(
        "<p>x</p>",
        &Options::new().with_url("ftp://user:secret@ex.com/"),
    )
    .expect_err("refused");
    assert_eq!(
        error.to_string(),
        "invalid url \"ftp://ex.com/\": expected an absolute http or https URL"
    );
    // A rejected URL without credentials is named as written.
    let error =
        convert("<p>x</p>", &Options::new().with_url("ftp://ex.com/a")).expect_err("refused");
    assert_eq!(
        error.to_string(),
        "invalid url \"ftp://ex.com/a\": expected an absolute http or https URL"
    );
}

#[test]
fn a_rejected_page_url_in_any_form_a_parser_reads_is_named_without_its_credentials() {
    // URL parsers read these with a user name and password too: `ftp` is a special scheme like
    // `http`, and a tab inside a URL is dropped.
    for (url, named) in [
        ("ftp:user:secret@ex.com/", "ftp://ex.com/"),
        ("ftp:/user:secret@ex.com/", "ftp://ex.com/"),
        ("ws:user:secret@ex.com/", "ws://ex.com/"),
        ("ht\ttps:user:secret@ex.com/", "https://ex.com/"),
    ] {
        let error = convert("<p>x</p>", &Options::new().with_url(url)).expect_err("refused");
        assert_eq!(
            error.to_string(),
            format!("invalid url \"{named}\": expected an absolute http or https URL"),
            "{url:?}"
        );
    }
    let error = convert(
        "<p>x</p>",
        &Options::new().with_url("ht\ttps://user:secret@ex.com/"),
    )
    .expect_err("refused")
    .to_string();
    assert!(
        !error.contains("user") && !error.contains("secret"),
        "{error}"
    );
}
