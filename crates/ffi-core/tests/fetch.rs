//! The Oxylabs Web API through the C interface, against a scripted stand-in on this computer.
//!
//! Each test runs one function of `child` in a new process of this test program, with the
//! stand-in's address in `OXYLABS_BASE_URL`, no other Oxylabs variable, and a working directory
//! outside the repository, so that no `.env` file with a real key is ever found and no request
//! leaves this computer.
// Miri cannot run these tests: they start processes and a server.
#![cfg(not(miri))]

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::{Arc, Mutex};
    use std::{ptr, thread};

    use htm_ffi_core::*;

    /// The key the children send: it must never appear in a message or a result.
    const KEY: &str = "ffi-test-key-QX7v";
    /// Set in a child, which then runs its test.
    const CHILD: &str = "HTM_FFI_TEST_CHILD";

    const ARTICLE: &str = "<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1><p>The museum opens its new wing on Saturday. The building doubles the space for the permanent collection, and the first exhibition shows paintings that have been in storage for decades. Entry is free for the first month, and guided tours start every hour from the main hall.</p><p>The architects kept the old facade and added a glass roof over the courtyard, which now holds the café and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays.</p></main></body></html>";
    const CHALLENGE: &str = "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body><div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">example.com</h1><p>Verifying you are human. This may take a few seconds.</p></div></div><script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script></body></html>";

    /// What the stand-in answers to one request.
    #[derive(Clone)]
    enum Answer {
        Page(&'static str),
        Status(u16, String),
    }

    /// A stand-in for the Web API that answers requests in turn and counts them.
    struct StandIn {
        base_url: String,
        requests: Arc<Mutex<usize>>,
    }

    impl StandIn {
        fn start(answers: Vec<Answer>) -> StandIn {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let requests = Arc::new(Mutex::new(0));
            let count = Arc::clone(&requests);
            thread::spawn(move || {
                for answer in answers {
                    let Ok((stream, _)) = listener.accept() else {
                        return;
                    };
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if line.trim().is_empty() {
                            break;
                        }
                        if let Some((name, value)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("content-length")
                        {
                            length = value.trim().parse().unwrap();
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    *count.lock().unwrap() += 1;
                    let (status, body) = match answer {
                        Answer::Page(html) => (
                            200,
                            serde_json::json!({
                                "results": [{"html": html, "status_code": 200, "metadata": {"url": request["url"]}}],
                                "metadata": {"request_id": "req-ffi"}
                            })
                            .to_string(),
                        ),
                        Answer::Status(status, body) => (status, body),
                    };
                    let mut stream = stream;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            StandIn { base_url, requests }
        }

        fn requests(&self) -> usize {
            *self.requests.lock().unwrap()
        }
    }

    /// A working directory outside the repository, with no `.env` file in it or above it.
    fn outside_the_repository() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("htm-ffi-tests-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut ancestor = Some(dir.as_path());
        while let Some(path) = ancestor {
            assert!(!path.join(".env").exists(), "{} has a .env", path.display());
            ancestor = path.parent();
        }
        dir
    }

    /// Runs `child::<name>` in a new process with the stand-in, and `env` added.
    fn run_child(name: &str, stand_in: &StandIn, env: &[(&str, &str)]) {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([&format!("tests::child::{name}"), "--exact", "--ignored"])
            .args(["--nocapture", "--test-threads=1"])
            .current_dir(outside_the_repository())
            .env_remove("OXYLABS_WEB_API_KEY")
            .env_remove("HTM_OXYLABS_TIMEOUT_SECS")
            .env_remove("HTM_OXYLABS_RATE_LIMIT")
            .env("OXYLABS_BASE_URL", &stand_in.base_url)
            .env(CHILD, "1");
        for (name, value) in env {
            command.env(name, value);
        }
        let output = command.output().unwrap();
        let text =
            String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}:\n{text}");
        assert!(text.contains("1 passed"), "{name} did not run:\n{text}");
        assert!(!text.contains(KEY), "the key was shown:\n{text}");
    }

    /// One result, read and freed.
    #[derive(Debug)]
    struct Outcome {
        status: i32,
        http_status: i32,
        json: Option<String>,
        code: Option<String>,
        message: Option<String>,
        source_kind: Option<String>,
        source_final_url: Option<String>,
        source_request_id: Option<String>,
        source_requests: u64,
    }

    /// Reads an `HtmStr` as an owned `String` when present.
    ///
    /// # Safety
    ///
    /// `s` comes from a live `HtmView`.
    unsafe fn view_str(s: HtmStr) -> Option<String> {
        if s.ptr.is_null() {
            return None;
        }
        // SAFETY: `s.ptr` is valid for `s.len` readable UTF-8 bytes.
        let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
        Some(String::from_utf8(bytes.to_vec()).unwrap())
    }

    type Accessor = unsafe extern "C" fn(*const HtmResult, *mut usize) -> *const u8;

    fn text(result: *const HtmResult, accessor: Accessor) -> Option<String> {
        let mut len = 0;
        // SAFETY: `result` is live and `len` writable.
        let start = unsafe { accessor(result, &raw mut len) };
        // SAFETY: the accessor gave `len` bytes that live as long as the result.
        (!start.is_null())
            .then(|| String::from_utf8(unsafe { std::slice::from_raw_parts(start, len) }.to_vec()))
            .map(Result::unwrap)
    }

    type Convert = unsafe extern "C" fn(
        *const u8,
        usize,
        *const u8,
        usize,
        *const u8,
        usize,
        *const u8,
        usize,
    ) -> *mut HtmResult;

    /// Calls `function`; `key: None` passes NULL, for the environment's key.
    fn call(
        function: Convert,
        input: &str,
        options: &str,
        fallback: &str,
        key: Option<&str>,
    ) -> Outcome {
        let (key, key_len) = key.map_or((ptr::null(), 0), |key| (key.as_ptr(), key.len()));
        // SAFETY: every buffer is a live slice or NULL with length 0.
        let result = unsafe {
            function(
                input.as_ptr(),
                input.len(),
                options.as_ptr(),
                options.len(),
                fallback.as_ptr(),
                fallback.len(),
                key,
                key_len,
            )
        };
        // SAFETY: `result` is live until freed at the end.
        let outcome = unsafe {
            let status = htm_result_status(result);
            let view = htm_result_view(result);
            let (source_kind, source_final_url, source_request_id, source_requests) =
                if let Some(v) = view.as_ref() {
                    assert_eq!(status, HTM_OK);
                    (
                        view_str(v.source_kind),
                        view_str(v.source_final_url),
                        view_str(v.source_request_id),
                        v.source_requests,
                    )
                } else {
                    assert_ne!(status, HTM_OK);
                    (None, None, None, 0)
                };
            Outcome {
                status,
                http_status: htm_result_http_status(result),
                json: text(result, htm_result_json),
                code: text(result, htm_result_error_code),
                message: text(result, htm_result_error_message),
                source_kind,
                source_final_url,
                source_request_id,
                source_requests,
            }
        };
        // SAFETY: freed once.
        unsafe { htm_result_free(result) };
        let shown = format!("{outcome:?}");
        assert!(!shown.contains(KEY), "the key was shown: {shown}");
        outcome
    }

    fn warnings(outcome: &Outcome) -> Vec<String> {
        let json: serde_json::Value =
            serde_json::from_str(outcome.json.as_deref().unwrap()).unwrap();
        json["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|warning| {
                format!(
                    "{}: {}",
                    warning["code"].as_str().unwrap(),
                    warning["message"].as_str().unwrap()
                )
            })
            .collect()
    }

    const URL: &str = r#"{"url":"https://example.com/news/wing"}"#;
    const REFETCH: &str = r#"{"refetch":true,"max_requests":1}"#;

    #[test]
    fn a_url_is_fetched_and_converted() {
        let stand_in = StandIn::start(vec![Answer::Page(ARTICLE); 2]);
        run_child("convert_url", &stand_in, &[]);
        assert_eq!(stand_in.requests(), 2);
    }

    #[test]
    fn the_web_apis_error_keeps_its_http_status() {
        // The answer echoes the key: the message shows `***` instead.
        let body = format!(r#"{{"title":"UNAUTHORIZED","detail":"bad key {KEY}"}}"#);
        let stand_in = StandIn::start(vec![Answer::Status(401, body)]);
        run_child("api_error", &stand_in, &[]);
        assert_eq!(stand_in.requests(), 1);
    }

    #[test]
    fn without_a_key_nothing_is_fetched() {
        let stand_in = StandIn::start(vec![]);
        run_child("no_key", &stand_in, &[]);
        assert_eq!(stand_in.requests(), 0);
    }

    #[test]
    fn a_page_that_is_not_its_content_is_refetched() {
        let stand_in = StandIn::start(vec![
            Answer::Page(ARTICLE),
            Answer::Status(500, "{}".to_owned()),
        ]);
        run_child("refetch", &stand_in, &[]);
        assert_eq!(stand_in.requests(), 2);
    }

    #[test]
    fn the_request_limit_holds_across_calls() {
        let stand_in = StandIn::start(vec![Answer::Page(ARTICLE)]);
        run_child(
            "request_limit",
            &stand_in,
            &[("HTM_OXYLABS_RATE_LIMIT", "1/1h")],
        );
        assert_eq!(stand_in.requests(), 1);
    }

    /// The tests a child runs; elsewhere they do nothing.
    mod child {
        use super::*;

        fn in_child() -> bool {
            std::env::var_os(CHILD).is_some()
        }

        #[test]
        #[ignore = "run by a parent test, in a process of its own"]
        fn convert_url() {
            if !in_child() {
                return;
            }
            let outcome = call(
                htm_convert_url,
                "https://example.com/news/wing",
                "{}",
                "{}",
                Some(KEY),
            );
            assert_eq!(outcome.status, HTM_OK, "{outcome:?}");
            let json: serde_json::Value =
                serde_json::from_str(outcome.json.as_deref().unwrap()).unwrap();
            assert_eq!(json["source"]["kind"], "oxylabs");
            assert_eq!(outcome.source_kind.as_deref(), Some("oxylabs"));
            assert_eq!(
                outcome.source_final_url.as_deref(),
                Some("https://example.com/news/wing")
            );
            assert_eq!(outcome.source_request_id.as_deref(), Some("req-ffi"));
            assert_eq!(outcome.source_requests, 1);
            assert!(json["markdown"].as_str().unwrap().contains("new wing"));
            // The key from the environment when NULL is passed.
            // SAFETY: nothing else runs in this process.
            let outcome = with_env_key(|| {
                call(
                    htm_convert_url,
                    "https://example.com/news/wing",
                    "{}",
                    "{}",
                    None,
                )
            });
            assert_eq!(outcome.status, HTM_OK, "{outcome:?}");
        }

        #[test]
        #[ignore = "run by a parent test, in a process of its own"]
        fn api_error() {
            if !in_child() {
                return;
            }
            let outcome = call(
                htm_convert_url,
                "https://example.com/",
                "{}",
                r#"{"max_requests":1}"#,
                Some(KEY),
            );
            assert_eq!(
                (outcome.status, outcome.http_status, outcome.code.as_deref()),
                (HTM_OXYLABS_API_ERROR, 401, Some("oxylabs_api_error")),
                "{outcome:?}"
            );
            let message = outcome.message.unwrap();
            assert!(
                message.starts_with("the Oxylabs Web API answered 401 UNAUTHORIZED: bad key ***"),
                "{message}"
            );
        }

        #[test]
        #[ignore = "run by a parent test, in a process of its own"]
        fn no_key() {
            if !in_child() {
                return;
            }
            let outcome = call(htm_convert_url, "https://example.com/", "{}", "{}", None);
            assert_eq!(
                (outcome.status, outcome.code.as_deref()),
                (HTM_FALLBACK_NOT_CONFIGURED, Some("fallback_not_configured")),
                "{outcome:?}"
            );
            assert!(outcome.message.unwrap().contains("set OXYLABS_WEB_API_KEY"));
            // Refetching without a key: the conversion of the given HTML, with a warning.
            let outcome = call(htm_convert, CHALLENGE, URL, REFETCH, None);
            assert_eq!(outcome.status, HTM_OK, "{outcome:?}");
            assert!(
                warnings(&outcome).iter().any(|w| w.starts_with(
                    "fallback_not_configured: refetching is on, but no Oxylabs Web API key is set"
                )),
                "{outcome:?}"
            );
        }

        #[test]
        #[ignore = "run by a parent test, in a process of its own"]
        fn refetch() {
            if !in_child() {
                return;
            }
            let outcome = call(htm_convert_bytes, CHALLENGE, URL, REFETCH, Some(KEY));
            let json: serde_json::Value =
                serde_json::from_str(outcome.json.as_deref().unwrap()).unwrap();
            assert_eq!(json["source"]["kind"], "oxylabs", "{outcome:?}");
            // A failed refetch is a warning, not an error.
            let outcome = call(htm_convert, CHALLENGE, URL, REFETCH, Some(KEY));
            assert_eq!(
                (outcome.status, outcome.http_status),
                (HTM_OK, 0),
                "{outcome:?}"
            );
            assert!(
                warnings(&outcome).iter().any(|w| w.starts_with("fallback_failed: refetching the page through the Oxylabs Web API failed: the Oxylabs Web API answered 500")),
                "{outcome:?}"
            );
            // Without the page's URL, the message names the URL option as the caller asked.
            let names = r#"{"refetch":true,"names":{"switch":"Refetch: true","url":"URL"}}"#;
            let outcome = call(htm_convert, CHALLENGE, "{}", names, Some(KEY));
            assert!(
                warnings(&outcome)
                    .iter()
                    .any(|w| w
                        .starts_with("fallback_no_url: pass the page's URL (URL) to refetch it")),
                "{outcome:?}"
            );
            let outcome = call(htm_convert, CHALLENGE, "{}", REFETCH, Some(KEY));
            assert!(
                warnings(&outcome)
                    .iter()
                    .any(|w| w
                        .starts_with("fallback_no_url: pass the page's URL (url) to refetch it")),
                "{outcome:?}"
            );
        }

        #[test]
        #[ignore = "run by a parent test, in a process of its own"]
        fn request_limit() {
            if !in_child() {
                return;
            }
            let first = call(
                htm_convert_url,
                "https://example.com/news/wing",
                "{}",
                "{}",
                Some(KEY),
            );
            assert_eq!(first.status, HTM_OK, "{first:?}");
            let second = call(
                htm_convert_url,
                "https://example.com/news/wing",
                "{}",
                "{}",
                Some(KEY),
            );
            assert_eq!(
                (second.status, second.code.as_deref()),
                (HTM_REQUEST_LIMIT_REACHED, Some("request_limit_reached")),
                "{second:?}"
            );
        }

        /// `work`'s value with the test key in `OXYLABS_WEB_API_KEY`.
        fn with_env_key<T>(work: impl FnOnce() -> T) -> T {
            // SAFETY: a child runs one test on one thread, and the library reads the variable
            // only during the call below.
            unsafe { std::env::set_var("OXYLABS_WEB_API_KEY", KEY) };
            let value = work();
            // SAFETY: as above.
            unsafe { std::env::remove_var("OXYLABS_WEB_API_KEY") };
            value
        }
    }
}
