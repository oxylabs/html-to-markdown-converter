//! The `htm` binary, run as users run it.
#![cfg(feature = "cli")]

#[path = "support/workdir.rs"]
mod workdir;

// Inside a test module, so that its helpers may panic like the tests.
#[cfg(test)]
mod cli {
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;
    use std::process::{Command, Output, Stdio};

    const PAGE: &str = "<title>Wing</title><main><h1>New wing</h1><p>The museum opens its new wing on Saturday.</p></main><footer>All rights reserved.</footer>";

    fn htm(args: &[&str], stdin: Option<&[u8]>) -> Output {
        // Never the developer's Oxylabs settings or a .env file: no test makes a paid request.
        let mut child = Command::new(env!("CARGO_BIN_EXE_htm"))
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
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("cannot start htm: {error}"));
        if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let _ = pipe.write_all(bytes);
        }
        child
            .wait_with_output()
            .unwrap_or_else(|error| panic!("htm did not finish: {error}"))
    }

    /// A fresh directory for one test's files.
    fn dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("cli")
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)
            .unwrap_or_else(|error| panic!("cannot create {}: {error}", dir.display()));
        dir
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// `-o` naming the input file, even by another path, is refused with --force too: the page
    /// would be lost. A link to it is replaced by --force, so the page stays.
    #[test]
    fn the_output_file_cannot_be_the_input_file() {
        let folder = dir("output-is-input");
        let page = folder.join("page.html");
        fs::write(&page, PAGE).unwrap();
        let page_name = page.display().to_string();
        let other_path = folder.join(".").join("page.html").display().to_string();
        for (output, force) in [(&page_name, false), (&page_name, true), (&other_path, true)] {
            let mut args = vec![page_name.as_str(), "-o", output.as_str()];
            if force {
                args.push("--force");
            }
            let refused = htm(&args, None);
            assert_eq!(refused.status.code(), Some(1), "{args:?}");
            assert!(
                text(&refused.stderr).contains("is the input file; give -o another name"),
                "{}",
                text(&refused.stderr)
            );
            assert_eq!(fs::read_to_string(&page).unwrap(), PAGE);
        }
    }

    #[test]
    fn a_second_input_is_named_as_one() {
        let folder = dir("two-inputs");
        let (a, b) = (folder.join("a.html"), folder.join("b.html"));
        fs::write(&a, PAGE).unwrap();
        fs::write(&b, PAGE).unwrap();
        let refused = htm(&[&a.display().to_string(), &b.display().to_string()], None);
        assert_eq!(refused.status.code(), Some(2));
        let message = text(&refused.stderr);
        assert!(
            message
                .starts_with("error[usage]: give one input: htm converts one page at a time, and ")
                && message.contains("b.html is a second one; run htm once for each file"),
            "{message}"
        );
        assert!(refused.stdout.is_empty());
    }

    /// A usage error never shows the user name or password of a URL typed as an argument,
    /// alone or as a flag's value, with or without `--json`.
    #[test]
    fn a_usage_error_hides_the_password_of_a_url_typed_as_an_argument() {
        let folder = dir("password-arguments");
        let page = folder.join("a.html");
        fs::write(&page, PAGE).unwrap();
        let page = page.display().to_string();
        let url = "https://user:s3cret@example.com/";
        let cases: [Vec<String>; 6] = [
            vec![page.clone(), url.into()],
            vec!["mcp".into(), url.into()],
            vec!["--mode".into(), url.into()],
            vec![format!("--links={url}")],
            vec!["--max-tokens".into(), url.into()],
            vec![page.clone(), "--http-status".into(), url.into()],
        ];
        for case in cases {
            for json in [false, true] {
                let mut args: Vec<&str> = case.iter().map(String::as_str).collect();
                if json {
                    args.push("--json");
                }
                let output = htm(&args, None);
                assert_eq!(output.status.code(), Some(2), "{args:?}");
                let shown = format!("{}{}", text(&output.stdout), text(&output.stderr));
                assert!(
                    !shown.contains("s3cret") && !shown.contains("user:") && shown.contains("***"),
                    "{args:?}: {shown}"
                );
            }
        }
    }

    /// A missing file named like a web address gets a hint to give the URL; a missing page
    /// file does not.
    #[test]
    fn a_missing_file_named_like_a_host_gets_a_hint() {
        for (input, hint) in [
            ("example.com", true),
            ("www.example.co.uk/news", true),
            ("example.com:8080/news", true),
            ("mailto:someone@example.com", false),
            ("missing-page.html", false),
            ("notes.txt", false),
            ("no-dot", false),
        ] {
            let output = htm(&[input], None);
            assert_eq!(output.status.code(), Some(1), "{input}");
            let message = text(&output.stderr);
            assert!(
                message.starts_with("error[io_error]: cannot read "),
                "{message}"
            );
            assert_eq!(
                message.contains("to fetch a page, give its URL with https://"),
                hint,
                "{message}"
            );
        }
    }

    /// A device or pipe has no size to give: only the limit is named.
    #[cfg(unix)]
    #[test]
    fn endless_input_over_the_limit_names_no_size() {
        let refused = htm(&["/dev/zero", "--max-input-bytes", "100"], None);
        assert_eq!(refused.status.code(), Some(1));
        let message = text(&refused.stderr);
        assert!(
            message.contains("the input is more than --max-input-bytes (100)"),
            "{message}"
        );
    }

    #[test]
    fn a_file_converts_in_both_modes() {
        let page = dir("file").join("page.html");
        fs::write(&page, PAGE).unwrap_or_default();
        let path = page.to_string_lossy();
        let llm = htm(&[&path], None);
        assert_eq!(llm.status.code(), Some(0));
        assert_eq!(
            text(&llm.stdout),
            "---\ntitle: \"Wing\"\n---\n\n# New wing\n\nThe museum opens its new wing on Saturday.\n"
        );
        let full = htm(&[&path, "--mode", "full"], None);
        assert_eq!(
            text(&full.stdout),
            "# New wing\n\nThe museum opens its new wing on Saturday.\n\nAll rights reserved.\n"
        );
    }

    #[test]
    fn standard_input_is_read_when_piped_or_named_with_a_dash() {
        for args in [vec!["--no-metadata"], vec!["-", "--no-metadata"]] {
            let output = htm(&args, Some(PAGE.as_bytes()));
            assert_eq!(output.status.code(), Some(0));
            assert!(text(&output.stdout).starts_with("# New wing\n"));
        }
    }

    #[test]
    fn a_local_file_never_reads_the_oxylabs_settings() {
        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("broken-dotenv");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".env"), "OXYLABS_WEB_API_KEY=two words\n").unwrap();
        std::fs::write(dir.join("page.html"), "<p>Hello</p>").unwrap();
        let run = |args: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_htm"))
                .args(args)
                .env_remove("OXYLABS_WEB_API_KEY")
                .env_remove("OXYLABS_BASE_URL")
                .env_remove("HTM_OXYLABS_TIMEOUT_SECS")
                .env_remove("HTM_OXYLABS_RATE_LIMIT")
                .current_dir(&dir)
                .output()
                .unwrap()
        };
        let local = run(&["page.html", "--no-metadata"]);
        assert_eq!(local.status.code(), Some(0), "{}", text(&local.stderr));
        assert_eq!(text(&local.stdout), "Hello\n");
        let fetch = run(&["https://example.com/"]);
        assert_eq!(fetch.status.code(), Some(2), "{}", text(&fetch.stderr));
        let message = text(&fetch.stderr);
        assert!(
            message.contains(".env: invalid OXYLABS_WEB_API_KEY"),
            "{message}"
        );
        assert!(
            message.contains(&dir.join(".env").display().to_string()),
            "{message}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn force_replaces_a_symbolic_link_instead_of_writing_through_it() {
        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("force-link");
        std::fs::create_dir_all(&dir).unwrap();
        let (page, target, link) = (
            dir.join("page.html"),
            dir.join("elsewhere.md"),
            dir.join("out.md"),
        );
        std::fs::write(&page, "<p>Hello</p>").unwrap();
        std::fs::write(&target, "not to be touched\n").unwrap();
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let output = htm(
            &[
                &page.display().to_string(),
                "--no-metadata",
                "-o",
                &link.display().to_string(),
                "--force",
            ],
            None,
        );
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "not to be touched\n"
        );
        assert!(
            !std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read_to_string(&link).unwrap(), "Hello\n");
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect();
        assert_eq!(names.len(), 3, "no temporary file left: {names:?}");
    }

    #[cfg(unix)]
    #[test]
    fn force_keeps_the_permissions_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let dir = dir("force-permissions");
        let (page, out) = (dir.join("page.html"), dir.join("private.md"));
        fs::write(&page, PAGE).unwrap_or_default();
        fs::write(&out, "private\n").unwrap_or_default();
        fs::set_permissions(&out, fs::Permissions::from_mode(0o600)).unwrap_or_default();
        let forced = htm(
            &[
                &page.to_string_lossy(),
                "-o",
                &out.to_string_lossy(),
                "--force",
            ],
            None,
        );
        assert_eq!(forced.status.code(), Some(0), "{}", text(&forced.stderr));
        let mode = fs::metadata(&out)
            .map(|m| m.permissions().mode() & 0o777)
            .unwrap_or(0);
        assert_eq!(mode, 0o600, "{mode:o}");
        assert!(
            fs::read_to_string(&out)
                .unwrap_or_default()
                .contains("# New wing")
        );
    }

    #[test]
    fn output_files_are_not_overwritten_without_force() {
        let dir = dir("output");
        let (page, out) = (dir.join("page.html"), dir.join("page.md"));
        fs::write(&page, PAGE).unwrap_or_default();
        fs::write(&out, "keep me").unwrap_or_default();
        let (page, out_name) = (page.to_string_lossy(), out.to_string_lossy());
        let refused = htm(&[&page, "-o", &out_name], None);
        assert_eq!(refused.status.code(), Some(1));
        assert!(text(&refused.stderr).contains("--force"));
        assert_eq!(fs::read_to_string(&out).unwrap_or_default(), "keep me");
        let forced = htm(&[&page, "-o", &out_name, "--force"], None);
        assert_eq!(forced.status.code(), Some(0));
        assert!(
            fs::read_to_string(&out)
                .unwrap_or_default()
                .contains("# New wing")
        );
    }

    #[test]
    fn json_prints_the_whole_result() {
        let output = htm(&["--json"], Some(PAGE.as_bytes()));
        let result: serde_json::Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("not JSON: {error}"));
        assert!(result["schema_version"].is_number());
        assert_eq!(result["mode"], "llm");
        assert!(
            result["markdown"]
                .as_str()
                .is_some_and(|m| m.contains("# New wing"))
        );
        assert_eq!(result["tokenizer"], "estimate-v1");
    }

    #[test]
    fn usage_errors_exit_with_2() {
        assert_eq!(htm(&["--no-such-flag"], Some(b"")).status.code(), Some(2));
        for flag in ["--metadata-header", "--no-metadata-header"] {
            assert_eq!(htm(&[flag], Some(b"x")).status.code(), Some(2), "{flag}");
        }
        assert_eq!(
            htm(&["--max-depth", "0"], Some(b"x")).status.code(),
            Some(2)
        );
        assert_eq!(
            htm(&["--images", "with-alt"], Some(b"x")).status.code(),
            Some(2)
        );
    }

    #[test]
    fn runtime_failures_exit_with_1() {
        let missing = htm(&["no-such-file.html"], None);
        assert_eq!(missing.status.code(), Some(1));
        assert!(
            text(&missing.stderr).starts_with("error[io_error]: cannot read no-such-file.html")
        );
        let large = htm(&["--max-input-bytes", "10"], Some(PAGE.as_bytes()));
        assert_eq!(large.status.code(), Some(1));
        assert!(text(&large.stderr).starts_with("error[input_too_large]"));
    }

    #[test]
    fn with_json_an_error_is_json_on_standard_output() {
        let out = dir("json-error");
        let taken = out.join("taken.md");
        fs::write(&taken, "kept").unwrap_or_else(|error| panic!("{error}"));
        let taken = taken.to_string_lossy().into_owned();
        // Each failing run: its arguments, standard input, exit code, error code, and the
        // start of its message.
        type Case<'a> = (&'a [&'a str], &'a [u8], i32, &'a str, &'a str);
        let cases: [Case; 8] = [
            (
                &["no-such-file.html", "--json"],
                b"",
                1,
                "io_error",
                "cannot read no-such-file.html",
            ),
            (
                &["--json", "--max-input-bytes", "10"],
                PAGE.as_bytes(),
                1,
                "input_too_large",
                "standard input: the input is",
            ),
            (
                &["--json", "--max-tokens", "x"],
                b"<p>a</p>",
                2,
                "invalid_option",
                "options: invalid --max-tokens",
            ),
            (&["--json", "-o", &taken], b"<p>a</p>", 1, "io_error", ""),
            (
                &["ftp://example.com/page.html", "--json"],
                b"",
                2,
                "invalid_url",
                "cannot read ftp://example.com/page.html",
            ),
            (
                &["--json", "--no-such-flag"],
                b"",
                2,
                "usage",
                "unexpected argument '--no-such-flag'",
            ),
            (
                &["--json", "--mode", "fast"],
                b"",
                2,
                "usage",
                "invalid value 'fast' for '--mode <MODE>'",
            ),
            (
                &["--max-tokens", "--json"],
                b"<p>a</p>",
                2,
                "usage",
                "a value is required for '--max-tokens",
            ),
        ];
        for (args, stdin, exit, code, start) in cases {
            let run = htm(args, Some(stdin));
            assert_eq!(run.status.code(), Some(exit), "{args:?}");
            assert!(run.stderr.is_empty(), "{args:?}: {}", text(&run.stderr));
            let result: serde_json::Value = serde_json::from_slice(&run.stdout)
                .unwrap_or_else(|error| panic!("{args:?}: {error}: {}", text(&run.stdout)));
            assert_eq!(result["error"]["code"], code, "{args:?}: {result}");
            let message = result["error"]["message"].as_str().unwrap_or_default();
            assert!(message.starts_with(start), "{args:?}: {message}");
            assert!(
                !message.is_empty() && !message.starts_with("error"),
                "{message}"
            );
            assert!(
                !message.contains("--help") && !message.contains("Usage"),
                "{message}"
            );
            assert_eq!(result.as_object().map(serde_json::Map::len), Some(1));
            assert_eq!(
                result["error"].as_object().map(serde_json::Map::len),
                Some(2)
            );
            assert!(text(&run.stdout).ends_with("}\n"), "{args:?}");
        }
        assert_eq!(
            fs::read_to_string(out.join("taken.md")).ok().as_deref(),
            Some("kept")
        );
        // Help is not an error, and without --json an error stays text on standard error.
        let help = htm(&["--help", "--json"], None);
        assert_eq!(help.status.code(), Some(0));
        assert!(!help.stdout.is_empty() && help.stderr.is_empty());
        let plain = htm(&["no-such-file.html"], None);
        assert!(plain.stdout.is_empty());
        assert!(text(&plain.stderr).starts_with("error[io_error]: "));
    }

    #[test]
    fn a_url_of_another_scheme_is_a_usage_error() {
        for url in [
            "ftp://example.com/page.html",
            "file:///tmp/no-such-page.html",
        ] {
            let run = htm(&[url], None);
            let stderr = text(&run.stderr);
            assert_eq!(run.status.code(), Some(2), "{url}: {stderr}");
            assert!(
                stderr.starts_with(&format!("error[invalid_url]: cannot read {url}: no such file, and only http and https URLs are fetched")),
                "{stderr}"
            );
        }
    }

    #[test]
    fn credentials_in_a_url_never_reach_the_messages() {
        for url in [
            "https://user:s3cret@exämple.com/",
            "https://user:s3cret@localhost/",
        ] {
            let out = htm(&[url], None);
            assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
            let message = text(&out.stderr);
            assert!(
                !message.contains("s3cret") && !message.contains("user:"),
                "{message}"
            );
        }
    }

    #[test]
    fn a_password_never_reaches_the_messages_however_the_url_is_written() {
        // More or fewer slashes than two, which the URL standard reads the same way, or a
        // password with a character that ends the address's user part.
        let long = format!("https:///user:s3cret@example.com/{}", "a".repeat(9000));
        for url in [
            "https:///user:s3cret@example.com/",
            "https:////user:s3cret@example.com/",
            "HTTPS:///user:s3cret@example.com/",
            "http:///user:s3cret@192.168.1.1/",
            "https:/user:s3cret@example.com/",
            "https:user:s3cret@example.com/",
            "https:\\\\user:s3cret@example.com/",
            " https://user:s3cret@example.com/",
            "https:///user:s3cret@/",
            "https://user:s3/cret@example.com/",
            "https://user:s3?cret@example.com/",
            "https://user:s3#cret@example.com/",
            "https://user:12/s3cret@example.com/",
            "https://user:s3@cret/x@example.com/",
            "https:///user:s3cret@exämple.com/",
            "ftp://user:s3cret@example.com/",
            // Another scheme, or a mistyped one, which is read as a file's name.
            "sftp:///s3cret@example.com/",
            "htps:/user:s3cret@example.com/",
            " https:/user:s3cret@example.com/",
            "https//user:s3cret@example.com/",
            "//user:s3cret@example.com/",
            long.as_str(),
        ] {
            let out = htm(&[url], None);
            let message = text(&out.stderr);
            assert_ne!(out.status.code(), Some(0), "{url}: {message}");
            assert!(out.stdout.is_empty(), "{url}");
            assert!(
                !message.contains("s3") && !message.contains("cret"),
                "{url}: {message}"
            );
        }
        for url in [
            "https://user:s3/cret@example.com/",
            "https://user:s3?cret@example.com/",
            "https:///user:s3/cret@/",
            "https//user:s3cret@example.com/",
        ] {
            let out = htm(&["--url", url], Some(b"<p>a</p>"));
            let message = text(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{url}: {message}");
            assert!(
                !message.contains("s3") && !message.contains("cret"),
                "{url}: {message}"
            );
        }
    }

    #[test]
    fn an_option_error_names_the_flag() {
        for (args, flag) in [
            (&["--max-depth", "0"][..], "--max-depth"),
            (&["--max-input-bytes", "0"][..], "--max-input-bytes"),
            (&["--http-status", "99"][..], "--http-status"),
            (
                &["--max-input-bytes", "1073741825"][..],
                "--max-input-bytes",
            ),
        ] {
            let out = htm(args, Some(b"<p>a</p>"));
            assert_eq!(out.status.code(), Some(2));
            let message = text(&out.stderr);
            assert!(message.contains(&format!("invalid {flag} ")), "{message}");
        }
    }

    #[test]
    fn a_number_flag_with_a_bad_value_is_an_option_error() {
        for (args, flag, expected) in [
            (
                &["--max-tokens", "-1"][..],
                "--max-tokens",
                "an integer of at least 1",
            ),
            (
                &["--max-tokens", "1.5"][..],
                "--max-tokens",
                "an integer of at least 1",
            ),
            (
                &["--max-tokens=x"][..],
                "--max-tokens",
                "an integer of at least 1",
            ),
            (
                &["--max-input-bytes", "-3"][..],
                "--max-input-bytes",
                "an integer from 1 to 1073741824",
            ),
            (
                &["--max-depth", "-1"][..],
                "--max-depth",
                "an integer from 1 to 1024",
            ),
            (
                &["--http-status", "70000"][..],
                "--http-status",
                "an HTTP status code from 100 to 599",
            ),
            (
                &["--max-requests", "0"][..],
                "--max-requests",
                "a number of requests from 1 to 3",
            ),
            (
                &["--max-requests", "-2"][..],
                "--max-requests",
                "a number of requests from 1 to 3",
            ),
        ] {
            let out = htm(args, Some(b"<p>a</p>"));
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            let message = text(&out.stderr);
            assert!(
                message.starts_with(&format!(
                    "error[invalid_option]: options: invalid {flag} \""
                )),
                "{args:?}: {message}"
            );
            assert!(
                message
                    .trim_end()
                    .ends_with(&format!("expected {expected}")),
                "{args:?}: {message}"
            );
        }
        // A flag after a number flag is still a flag, not its value.
        let out = htm(&["--max-tokens", "--quiet"], Some(b"<p>a</p>"));
        assert_eq!(out.status.code(), Some(2));
        assert!(
            text(&out.stderr).starts_with("error: a value is required for '--max-tokens"),
            "{}",
            text(&out.stderr)
        );
    }

    #[test]
    fn a_bad_option_is_reported_before_the_input_is_read() {
        // A limit above the largest accepted is refused before a byte of the file is read.
        let out = htm(
            &["no-such-file.html", "--max-input-bytes", "5000000000"],
            None,
        );
        assert_eq!(out.status.code(), Some(2), "{}", text(&out.stderr));
        let message = text(&out.stderr);
        assert!(message.contains("invalid --max-input-bytes "), "{message}");
        assert!(!message.contains("io_error"), "{message}");
    }

    #[test]
    fn output_dash_is_standard_output() {
        let out = htm(&["--mode", "full", "-o", "-"], Some(b"<p>a</p>"));
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(text(&out.stdout), "a\n");
        // Not a file named "-" in the directory htm ran in.
        assert!(!crate::workdir::outside_the_repository().join("-").exists());
    }

    #[test]
    fn a_file_over_the_input_limit_is_reported_with_its_real_size() {
        let dir = std::env::temp_dir().join(format!("htm-size-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let page = dir.join("page.html");
        fs::write(&page, "x".repeat(600)).expect("written");
        let out = htm(
            &[page.to_str().expect("utf-8"), "--max-input-bytes", "10"],
            None,
        );
        assert_eq!(out.status.code(), Some(1));
        let message = text(&out.stderr);
        assert!(message.contains("600 bytes"), "{message}");
        assert!(message.contains("--max-input-bytes (10)"), "{message}");
    }

    #[test]
    fn a_directory_is_never_the_output_file() {
        let dir = std::env::temp_dir().join(format!("htm-out-dir-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let shown = dir.to_str().expect("utf-8");
        for force in [false, true] {
            let mut args = vec!["-o", shown];
            if force {
                args.push("--force");
            }
            let out = htm(&args, Some(b"<p>a</p>"));
            assert_eq!(out.status.code(), Some(1), "force {force}");
            assert_eq!(
                text(&out.stderr),
                format!("error[io_error]: {shown} is a directory; give -o a file name\n"),
                "force {force}"
            );
            assert!(dir.is_dir());
        }
    }

    #[test]
    fn quiet_hides_warnings() {
        // A page, not a fragment: an almost empty page warns.
        let loud = htm(&[], Some(b"<!doctype html><p>x</p>"));
        assert!(text(&loud.stderr).contains("warning[content_unusable]"));
        let quiet = htm(&["--quiet"], Some(b"<!doctype html><p>x</p>"));
        assert_eq!(text(&quiet.stderr), "");
    }

    #[test]
    fn only_warnings_users_can_act_on_are_printed() {
        let page = format!(
            "<main><p><a href=\"javascript:go()\">go</a> {}</p></main>",
            "Some words of the page. ".repeat(30)
        );
        let output = htm(&["--url", "https://example.com/"], Some(page.as_bytes()));
        assert_eq!(text(&output.stderr), "");
        let json = htm(
            &["--url", "https://example.com/", "--json"],
            Some(page.as_bytes()),
        );
        assert!(text(&json.stdout).contains("unsafe_url_removed"));
    }

    #[test]
    fn output_has_lf_line_endings() {
        let output = htm(&["--mode", "full"], Some(b"<p>a</p>\r\n<p>b</p>"));
        assert_eq!(text(&output.stdout), "a\n\nb\n");
    }

    fn repo(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path)
    }

    fn sorted(dir: &PathBuf) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()))
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            // Files the system leaves there (`.DS_Store`) are no cases.
            .filter(|path| path.is_dir())
            .collect();
        paths.sort();
        paths
    }

    /// The first case of each group that has no options: the binary gives the core's output.
    #[test]
    fn fixtures_convert_as_in_the_core() {
        let mut checked = 0;
        for group in sorted(&repo("fixtures/cases")) {
            let Some(case) = sorted(&group).into_iter().find(|case| {
                let text = fs::read_to_string(case.join("case.json")).unwrap_or_default();
                let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                json["options"]
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty)
                    && json["input_kind"] == "text"
            }) else {
                continue;
            };
            let input = case.join("input.html");
            for mode in ["llm", "full"] {
                let Ok(expected) = fs::read(case.join(format!("expected.{mode}.md"))) else {
                    continue;
                };
                let output = htm(&[&input.to_string_lossy(), "--mode", mode], None);
                assert_eq!(
                    text(&output.stdout),
                    text(&expected),
                    "{} ({mode})",
                    case.display()
                );
                checked += 1;
            }
        }
        assert!(checked >= 40, "only {checked} fixture outputs checked");
    }

    #[test]
    fn json_output_follows_the_schema() {
        let text_of_schema = fs::read_to_string(repo("schema/result.schema.json"))
            .unwrap_or_else(|error| panic!("cannot read the schema: {error}"));
        let schema: serde_json::Value = serde_json::from_str(&text_of_schema)
            .unwrap_or_else(|error| panic!("invalid schema: {error}"));
        let validator =
            jsonschema::validator_for(&schema).unwrap_or_else(|error| panic!("{error}"));
        assert!(!validator.is_valid(&serde_json::json!({"markdown": 1})));
        let challenge = "<title>Just a moment...</title><p>Checking your browser.</p>";
        for (args, input) in [
            (vec!["--json"], PAGE),
            (vec!["--json", "--mode", "full"], PAGE),
            (vec!["--json", "--max-tokens", "5"], PAGE),
            (vec!["--json", "--url", "https://example.com/"], challenge),
            (vec!["--json", "--http-status", "404"], "<p>Not found</p>"),
        ] {
            let output = htm(&args, Some(input.as_bytes()));
            let result: serde_json::Value = serde_json::from_slice(&output.stdout)
                .unwrap_or_else(|error| panic!("{args:?}: not JSON: {error}"));
            let errors: Vec<String> = validator
                .iter_errors(&result)
                .map(|e| e.to_string())
                .collect();
            assert!(errors.is_empty(), "{args:?}: {errors:?}");
        }
    }

    #[test]
    fn a_page_saved_still_compressed_is_refused_and_nothing_is_written() {
        // As `curl -H 'Accept-Encoding: gzip'` saves a page: the gzip header, then compressed
        // data, which has every byte value.
        let mut bytes = vec![0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03];
        let mut state: u32 = 0x9e37_79b9;
        for _ in 0..50_000 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            bytes.push(state.to_be_bytes()[0]);
        }
        let folder = dir("compressed");
        let page = folder.join("page.html");
        fs::write(&page, &bytes).unwrap_or_default();
        let path = page.to_string_lossy();
        let out = folder.join("page.md");
        let out_name = out.to_string_lossy();
        let output = htm(&[&path, "-o", &out_name], None);
        assert_eq!(output.status.code(), Some(1));
        let stderr = text(&output.stderr);
        assert!(
            stderr.starts_with("error[binary_input]: ")
                && stderr.contains("pass the page's raw HTML"),
            "{stderr}"
        );
        assert!(!out.exists());
        let output = htm(&[&path, "--json"], None);
        assert_eq!(output.status.code(), Some(1));
        let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
        assert_eq!(error["error"]["code"], "binary_input");
        // Small compressed data, below what the count of control characters finds, too.
        let small = htm(
            &["--json"],
            Some(b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03abc"),
        );
        let error: serde_json::Value = serde_json::from_slice(&small.stdout).unwrap_or_default();
        assert_eq!(error["error"]["code"], "binary_input");
    }

    #[test]
    fn invalid_bytes_are_converted() {
        let output = htm(
            &["--mode", "full", "--charset", "utf-8", "--json"],
            Some(b"<p>caf\xc3\xa9 \xff\xfe ok</p>"),
        );
        assert_eq!(output.status.code(), Some(0));
        let result: serde_json::Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("not JSON: {error}"));
        assert_eq!(result["markdown"], "caf\u{e9} \u{fffd}\u{fffd} ok\n");
        assert!(text(&output.stdout).contains("invalid_bytes_replaced"));
        let guessed = htm(&["--mode", "full"], Some(b"<p>\xff\x00 caf\xe9</p>"));
        assert_eq!(guessed.status.code(), Some(0));
        let markdown = String::from_utf8(guessed.stdout)
            .unwrap_or_else(|error| panic!("output is not UTF-8: {error}"));
        assert!(
            !markdown.contains('\0') && markdown.contains("caf"),
            "{markdown:?}"
        );
    }

    #[test]
    fn a_closed_pipe_ends_quietly() {
        let page = format!(
            "<main>{}</main>",
            "<p>Some words of the page.</p>".repeat(50_000)
        );
        let mut child = Command::new(env!("CARGO_BIN_EXE_htm"))
            .current_dir(crate::workdir::outside_the_repository())
            .args(["--mode", "full", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("cannot start htm: {error}"));
        // Like `htm page.html | head -c 0`: the reader is gone before the first write.
        drop(child.stdout.take());
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(page.as_bytes());
        }
        let output = child
            .wait_with_output()
            .unwrap_or_else(|error| panic!("htm did not finish: {error}"));
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert_eq!(text(&output.stderr), "");
    }

    /// The help text, as `tests/help.txt` records it (`cargo xtask bless help` rewrites it).
    #[test]
    fn the_help_text_is_as_recorded() {
        let output = htm(&["--help"], None);
        assert_eq!(output.status.code(), Some(0));
        let help = text(&output.stdout).replace("htm.exe", "htm");
        let recorded = fs::read_to_string(repo("crates/core/tests/help.txt")).unwrap_or_default();
        assert!(
            help == recorded,
            "the help text changed; run `cargo xtask bless help` and review the diff of crates/core/tests/help.txt\n{help}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn paths_that_are_not_utf8_work() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let dir = dir("path");
        let page = dir.join(OsStr::from_bytes(b"page-\xff.html"));
        if fs::write(&page, PAGE).is_err() {
            // Some file systems (APFS) refuse names that are not UTF-8.
            return;
        }
        let output = Command::new(env!("CARGO_BIN_EXE_htm"))
            .current_dir(crate::workdir::outside_the_repository())
            .arg(&page)
            .output()
            .unwrap_or_else(|error| panic!("cannot start htm: {error}"));
        assert_eq!(output.status.code(), Some(0));
    }

    #[test]
    fn a_url_needs_the_oxylabs_key() {
        let output = htm(&["https://example.com/"], None);
        assert_eq!(output.status.code(), Some(1));
        let error = text(&output.stderr);
        assert!(
            error.starts_with("error[fallback_not_configured]: https://example.com/:")
                && error.contains("OXYLABS_WEB_API_KEY"),
            "{error}"
        );
    }

    #[test]
    fn a_blocked_page_without_a_key_says_what_to_do_with_the_flag_names() {
        let output = htm(
            &["--url", "https://example.com/"],
            Some(b"<title>Just a moment...</title><p>Checking your browser.</p>"),
        );
        assert_eq!(output.status.code(), Some(0));
        let warnings = text(&output.stderr);
        assert!(
            warnings.contains("warning[content_unusable]: the HTML looks like a verification")
                && warnings.contains("warning[fallback_not_configured]: fetch the page again yourself, or refetch it through the Oxylabs Web API with --refetch (it needs OXYLABS_WEB_API_KEY)"),
            "{warnings}"
        );
    }
}
