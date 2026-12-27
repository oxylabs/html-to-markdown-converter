//! `htm` with the Oxylabs Web API: URL input and the fallback, against a scripted server.
#![cfg(feature = "cli")]

#[path = "support/workdir.rs"]
mod workdir;

mod support;

#[cfg(test)]
mod oxylabs {
    use std::io::Write;
    use std::process::{Command, Output, Stdio};

    use std::time::Duration;

    use crate::support::{ARTICLE, Answer, CHALLENGE, Server};

    /// `htm` with a test key and the server as the Web API (or no key with `server: None`).
    fn htm(
        server: Option<&Server>,
        env: &[(&str, &str)],
        args: &[&str],
        stdin: Option<&[u8]>,
    ) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_htm"));
        command
            .args(args)
            .env_remove("OXYLABS_WEB_API_KEY")
            .env_remove("OXYLABS_BASE_URL")
            .env_remove("HTM_OXYLABS_TIMEOUT_SECS")
            .env_remove("HTM_OXYLABS_RATE_LIMIT")
            .current_dir(crate::workdir::outside_the_repository())
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(server) = server {
            command
                .env("OXYLABS_WEB_API_KEY", "cli-test-key")
                .env("OXYLABS_BASE_URL", &server.base_url);
        }
        for (name, value) in env {
            command.env(name, value);
        }
        let mut child = command.spawn().unwrap();
        if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let _ = pipe.write_all(bytes);
        }
        child.wait_with_output().unwrap()
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn a_url_is_fetched_and_converted() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[],
            &["https://example.com/wing", "--no-metadata"],
            None,
        );
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert!(text(&output.stdout).starts_with("# The museum opens its new wing\n"));
        let warnings = text(&output.stderr);
        // The mock server is not the Web API's own address, so the note names it.
        assert!(
            warnings.contains("warning[fetched_via_oxylabs]: the page was fetched through the Oxylabs Web API at http://127.0.0.1:")
                && warnings.contains(", set by OXYLABS_BASE_URL: https://example.com/wing (1 request, request req-cli)\n"),
            "{warnings}"
        );
        // The note already names the URL, so the line does not end with it again.
        assert_eq!(
            warnings.matches("https://example.com/wing").count(),
            1,
            "{warnings}"
        );
        assert_eq!(server.bodies()[0]["url"], "https://example.com/wing");
    }

    #[test]
    fn an_output_file_that_exists_stops_before_any_request() {
        let server = Server::start(vec![ARTICLE]);
        let out = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("htm-exists.md");
        std::fs::write(&out, "kept\n").unwrap();
        let out_name = out.display().to_string();
        let output = htm(
            Some(&server),
            &[],
            &["https://example.com/wing", "-o", &out_name],
            None,
        );
        assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
        assert!(
            text(&output.stderr).contains("--force"),
            "{}",
            text(&output.stderr)
        );
        assert!(server.bodies().is_empty(), "no paid request");
        assert_eq!(std::fs::read_to_string(&out).unwrap_or_default(), "kept\n");
    }

    #[test]
    fn an_output_folder_that_cannot_take_the_file_stops_before_any_request() {
        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("htm-output-folder");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a-file"), "x").unwrap();
        let outputs = vec![
            dir.join("no-such-folder").join("page.md"),
            dir.join("a-file").join("page.md"),
            // A path that ends in a separator names a folder, not a file.
            std::path::PathBuf::from(format!("{}/", dir.join("no-such-folder").display())),
        ];
        #[cfg(unix)]
        let outputs = {
            use std::os::unix::fs::PermissionsExt;
            let mut outputs = outputs;
            // A name longer than a file name may be.
            outputs.push(dir.join(format!("{}.md", "a".repeat(300))));
            let read_only = dir.join("read-only");
            std::fs::create_dir(&read_only).unwrap();
            std::fs::set_permissions(&read_only, std::fs::Permissions::from_mode(0o555)).unwrap();
            // Unless the tests run as root, which may write anywhere.
            if std::fs::write(read_only.join("probe"), "").is_err() {
                outputs.push(read_only.join("page.md"));
            }
            outputs
        };
        for out in &outputs {
            let out_name = out.display().to_string();
            for args in [
                &["https://example.com/wing", "-o", &out_name, "--json"][..],
                &["https://example.com/wing", "-o", &out_name, "--force"][..],
                &[
                    "-",
                    "--url",
                    "https://example.com/",
                    "--refetch",
                    "-o",
                    &out_name,
                ][..],
            ] {
                let server = Server::start(vec![ARTICLE]);
                let output = htm(Some(&server), &[], args, Some(CHALLENGE));
                // With --json the error is JSON on standard output, and standard error is empty.
                let (message, other) = if args.contains(&"--json") {
                    let error: serde_json::Value =
                        serde_json::from_slice(&output.stdout).unwrap_or_default();
                    let error = &error["error"];
                    (
                        format!(
                            "error[{}]: {}",
                            error["code"].as_str().unwrap_or_default(),
                            error["message"].as_str().unwrap_or_default()
                        ),
                        &output.stderr,
                    )
                } else {
                    (text(&output.stderr), &output.stdout)
                };
                assert_eq!(output.status.code(), Some(1), "{args:?}: {message}");
                assert!(
                    message.starts_with(&format!("error[io_error]: cannot write {out_name}: ")),
                    "{args:?}: {message}"
                );
                assert!(other.is_empty(), "{args:?}: {}", text(other));
                assert!(server.bodies().is_empty(), "{args:?}: no paid request");
            }
        }
        assert!(!dir.join("no-such-folder").exists(), "no folder is made");
    }

    // File names have at most 255 bytes on Unix systems.
    #[cfg(unix)]
    #[test]
    fn force_replaces_a_file_whose_name_is_long_but_allowed() {
        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("htm-long-name");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join(format!("{}.md", "a".repeat(250)));
        std::fs::write(&out, "old\n").unwrap();
        let out_name = out.display().to_string();
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[],
            &["https://example.com/wing", "-o", &out_name, "--force"],
            None,
        );
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert_eq!(server.bodies().len(), 1);
        let written = std::fs::read_to_string(&out).unwrap_or_default();
        assert!(written.contains("museum"), "{written}");
    }

    #[test]
    fn a_broken_proxy_setting_is_an_error_before_any_request() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[("HTTPS_PROXY", "http://user:secret@[bad")],
            &["https://example.com/wing"],
            None,
        );
        assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
        let message = text(&output.stderr);
        assert!(message.contains("invalid HTTPS_PROXY"), "{message}");
        assert!(!message.contains("secret"), "{message}");
        assert!(server.bodies().is_empty(), "nothing goes out directly");
    }

    #[test]
    fn a_socks_proxy_setting_is_an_error_before_any_request() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[("HTTPS_PROXY", "socks5://user:secret@127.0.0.1:1080")],
            &["https://example.com/wing"],
            None,
        );
        assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
        let message = text(&output.stderr);
        assert!(message.contains("invalid HTTPS_PROXY"), "{message}");
        assert!(message.contains("http or https proxy URL"), "{message}");
        assert!(!message.contains("secret"), "{message}");
        assert!(!message.contains("report this bug"), "{message}");
        assert!(server.bodies().is_empty(), "nothing goes out directly");
    }

    #[test]
    fn a_blocked_page_is_not_fetched_without_the_switch() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[],
            &["--url", "https://example.com/"],
            Some(CHALLENGE),
        );
        assert_eq!(output.status.code(), Some(0));
        let warnings = text(&output.stderr);
        // Without --refetch the key is not even read: the advice names both.
        assert!(
            warnings.contains("warning[fallback_not_configured]")
                && warnings.contains("with --refetch (it needs OXYLABS_WEB_API_KEY)"),
            "{warnings}"
        );
        assert!(server.bodies().is_empty());
    }

    #[test]
    fn the_flag_fetches_a_blocked_page() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[],
            &["--url", "https://example.com/", "--refetch", "--json"],
            Some(CHALLENGE),
        );
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["source"]["kind"], "oxylabs");
        assert_eq!(result["source"]["request_id"], "req-cli");
        assert_eq!(server.bodies().len(), 1);
    }

    #[test]
    fn only_the_flag_turns_the_fallback_on() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[("HTM_REFETCH", "1")],
            &["--url", "https://example.com/"],
            Some(CHALLENGE),
        );
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert!(
            text(&output.stderr).contains("refetch it through the Oxylabs Web API with --refetch")
        );
        assert!(server.bodies().is_empty());
    }

    #[test]
    fn javascript_country_and_the_request_limit_reach_the_api() {
        let server = Server::start(vec![ARTICLE]);
        let output = htm(
            Some(&server),
            &[],
            &[
                "https://example.com/",
                "--js-render",
                "--location",
                "de",
                "--max-requests",
                "1",
            ],
            None,
        );
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        let body = &server.bodies()[0];
        assert_eq!(
            (&body["run_js"], &body["location"]),
            (&serde_json::json!(true), &serde_json::json!("DE"))
        );
    }

    #[test]
    fn bad_oxylabs_settings_are_usage_errors() {
        for args in [
            vec!["https://example.com/", "--max-requests", "4"],
            vec!["https://example.com/", "--location", "Germany"],
            vec!["https://example.com/", "--url", "https://example.com/"],
            vec!["http://localhost:8080/"],
        ] {
            let server = Server::start(vec![]);
            let output = htm(Some(&server), &[], &args, None);
            assert_eq!(
                output.status.code(),
                Some(2),
                "{args:?}: {}",
                text(&output.stderr)
            );
        }
        for flag in ["--no-refetch", "--no-js-render"] {
            let output = htm(
                None,
                &[],
                &["--url", "https://example.com/", flag],
                Some(CHALLENGE),
            );
            assert_eq!(output.status.code(), Some(2), "{flag}");
        }
    }

    const REFUSED: &str = r##"{"status":400,"title":"INVALID_BODY_PROPERTY","detail":"The request is not valid.","errors":[{"pointer":"#/url","detail":"Value not supported."}]}"##;

    #[test]
    fn a_failed_request_exits_with_1_for_a_url_and_warns_for_the_fallback() {
        let server = Server::script(vec![
            Answer::Status(400, REFUSED),
            Answer::Status(400, REFUSED),
        ]);
        let url = htm(Some(&server), &[], &["https://example.com/"], None);
        assert_eq!(url.status.code(), Some(1));
        let error = text(&url.stderr);
        assert!(
            error.starts_with("error[oxylabs_api_error]: https://example.com/:")
                && error.contains("Value not supported"),
            "{error}"
        );
        let fallback = htm(
            Some(&server),
            &[],
            &[
                "--url",
                "https://example.com/",
                "--refetch",
                "--mode",
                "full",
            ],
            Some(CHALLENGE),
        );
        assert_eq!(fallback.status.code(), Some(0));
        assert!(
            text(&fallback.stderr).contains("warning[fallback_failed]"),
            "{}",
            text(&fallback.stderr)
        );
        assert!(text(&fallback.stdout).contains("Checking your browser"));
        for output in [&url, &fallback] {
            assert!(
                !text(&output.stdout).contains("cli-test-key")
                    && !text(&output.stderr).contains("cli-test-key")
            );
        }
    }

    #[test]
    fn quiet_still_shows_that_a_refetch_failed() {
        let server = Server::script(vec![
            Answer::Status(400, REFUSED),
            Answer::Status(400, REFUSED),
        ]);
        let output = htm(
            Some(&server),
            &[],
            &["--url", "https://example.com/", "--refetch", "-q"],
            Some(CHALLENGE),
        );
        assert_eq!(output.status.code(), Some(0));
        let warnings = text(&output.stderr);
        assert!(warnings.contains("warning[fallback_failed]"), "{warnings}");
        assert!(
            warnings
                .lines()
                .all(|line| line.starts_with("warning[fallback_failed]")),
            "only that warning: {warnings}"
        );
    }

    #[test]
    fn a_request_that_takes_too_long_exits_with_1() {
        let server = Server::script(vec![Answer::Silence(Duration::from_secs(30))]);
        let output = htm(
            Some(&server),
            &[("HTM_OXYLABS_TIMEOUT_SECS", "1")],
            &["https://example.com/"],
            None,
        );
        assert_eq!(output.status.code(), Some(1));
        assert!(
            text(&output.stderr).starts_with("error[oxylabs_timeout]"),
            "{}",
            text(&output.stderr)
        );
    }
}
