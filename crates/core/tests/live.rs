//! Live contract tests against the real Oxylabs Web API. They make paid requests (two per run, at
//! most four), so they never run by default. Run them with a key:
//!
//! ```text
//! HTM_LIVE=1 OXYLABS_WEB_API_KEY=… cargo test --locked -p html-to-markdown-converter --features fetch --test live -- --ignored --nocapture
//! ```
//!
//! Without `HTM_LIVE=1` they make no request, so running other ignored tests with `--ignored`
//! costs nothing.
//! `HTM_LIVE_STABLE_URL` chooses another page. Each test prints the request id and the
//! number of requests, as evidence of the run.
#![cfg(feature = "fetch")]

#[cfg(test)]
mod live {
    use html_to_markdown_converter::fetch::{Client, FetchOptions};
    use html_to_markdown_converter::{Conversion, Options, SourceKind, Verdict};

    /// A public page with fixed text: the reserved example domain.
    const STABLE_URL: &str = "https://example.com/";

    /// Whether live tests were asked for.
    fn enabled() -> bool {
        let on = std::env::var("HTM_LIVE").as_deref() == Ok("1");
        if !on {
            eprintln!("skipped: set HTM_LIVE=1 to make paid requests");
        }
        on
    }

    fn client() -> Client {
        match Client::from_env() {
            Ok(client) => client,
            Err(error) => panic!("set OXYLABS_WEB_API_KEY to run the live tests: {error}"),
        }
    }

    fn url(variable: &str, default: &str) -> String {
        std::env::var(variable)
            .ok()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or_else(|| default.to_owned())
    }

    fn evidence(name: &str, url: &str, conversion: &Conversion) {
        let source = conversion.source();
        eprintln!(
            "{name}: {url}: request {}, {} request(s), verdict {:?}, {} bytes of Markdown",
            source.request_id().unwrap_or("(none)"),
            source.requests(),
            conversion.signals().verdict(),
            conversion.markdown().len()
        );
    }

    #[test]
    #[ignore = "makes paid requests to the Oxylabs Web API"]
    fn a_stable_page_is_fetched_and_converted() {
        if !enabled() {
            return;
        }
        let url = url("HTM_LIVE_STABLE_URL", STABLE_URL);
        let conversion = client()
            .with_fetch_options(FetchOptions::new().with_max_requests(1))
            .convert_url(&url, &Options::new())
            .unwrap_or_else(|error| panic!("{url}: {error}"));
        evidence("stable", &url, &conversion);
        assert_eq!(conversion.source().kind(), SourceKind::Oxylabs);
        assert!(conversion.source().request_id().is_some());
        if url == STABLE_URL {
            assert!(
                conversion.markdown().contains("Example Domain"),
                "{}",
                conversion.markdown()
            );
        } else {
            assert!(!conversion.markdown().trim().is_empty());
        }
    }

    #[test]
    #[ignore = "makes paid requests to the Oxylabs Web API"]
    fn html_that_is_not_the_content_is_fetched_again() {
        if !enabled() {
            return;
        }
        let url = url("HTM_LIVE_STABLE_URL", STABLE_URL);
        // HTML that does not show the page's content, as if a plain request had got it.
        let unusable = "<title>Just a moment...</title><p>Checking your browser before accessing the site.</p>";
        let options = Options::new().with_url(&url).with_http_status(403);
        let conversion = client()
            .convert(unusable, &options)
            .unwrap_or_else(|error| panic!("{url}: {error}"));
        evidence("fetched again", &url, &conversion);
        assert_eq!(
            conversion.source().kind(),
            SourceKind::Oxylabs,
            "not fetched: {:?}",
            conversion.warnings()
        );
        assert!(
            matches!(conversion.signals().verdict(), Verdict::Ok | Verdict::Thin),
            "{:?}: {}",
            conversion.signals(),
            conversion.markdown()
        );
    }
}
