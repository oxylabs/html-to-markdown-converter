//! ABI 2 view checks: C layout, view-vs-JSON parity across every fixture in both modes, rich
//! metadata/signals/warnings coverage, present empty texts, NULL/error results, and thread-safe
//! lazy JSON generation.
// Miri cannot run these tests: they walk fixture files and convert full HTML pages.
#![cfg(not(miri))]

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::mem::{align_of, offset_of, size_of};
    use std::path::{Path, PathBuf};
    use std::ptr;

    use htm_ffi_core::*;
    use html_to_markdown_converter::{Mode, Options};
    use serde::Deserialize;
    use serde_json::Value;
    use serde_json::value::RawValue;

    /// A result handle freed when dropped.
    struct Owned(*mut HtmResult);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: handle came from this library and is freed once.
            unsafe { htm_result_free(self.0) };
        }
    }

    impl Owned {
        fn status(&self) -> i32 {
            // SAFETY: handle is live.
            unsafe { htm_result_status(self.0) }
        }

        fn view(&self) -> *const HtmView {
            // SAFETY: handle is live.
            unsafe { htm_result_view(self.0) }
        }

        fn json_raw(&self) -> (*const u8, usize) {
            let mut len = usize::MAX;
            // SAFETY: handle is live and `len` is writable.
            let ptr = unsafe { htm_result_json(self.0, &raw mut len) };
            (ptr, len)
        }

        fn json(&self) -> Option<String> {
            let (ptr, len) = self.json_raw();
            if ptr.is_null() {
                assert_eq!(len, 0);
                return None;
            }
            // SAFETY: `ptr` points to `len` valid UTF-8 bytes owned by `self`.
            let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
            Some(String::from_utf8(bytes.to_vec()).unwrap())
        }
    }

    /// Reads an `HtmStr` as `Option<&str>`, checking the non-NULL invariant for present values.
    ///
    /// # Safety
    ///
    /// `s` comes from a live `HtmView` whose owning `HtmResult` outlives `'a`.
    unsafe fn read_str<'a>(s: HtmStr) -> Option<&'a str> {
        if s.ptr.is_null() {
            assert_eq!(s.len, 0, "NULL htm_str must have len 0");
            return None;
        }
        // SAFETY: `s.ptr` is non-NULL and valid for `s.len` readable UTF-8 bytes.
        let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
        Some(std::str::from_utf8(bytes).expect("htm_str must be valid UTF-8"))
    }

    /// Reads an `HtmStr` that must be present (non-NULL even if empty).
    ///
    /// # Safety
    ///
    /// Same as [`read_str`].
    unsafe fn read_required_str<'a>(s: HtmStr, field: &str) -> &'a str {
        assert!(!s.ptr.is_null(), "{field} must have a non-NULL ptr");
        // SAFETY: caller upholds `read_str` contract.
        unsafe { read_str(s) }.unwrap()
    }

    /// Reads a view slice, asserting the pointer is NULL when `len == 0` and non-NULL otherwise.
    ///
    /// # Safety
    ///
    /// `(ptr, len)` comes from a live `HtmView` whose owning `HtmResult` outlives `'a`.
    unsafe fn read_slice<'a, T>(ptr: *const T, len: usize, field: &str) -> &'a [T] {
        if len == 0 {
            assert!(ptr.is_null(), "{field} with len 0 must have a NULL pointer");
            return &[];
        }
        assert!(!ptr.is_null(), "{field} with len {len} must be non-NULL");
        // SAFETY: `ptr` is non-NULL, properly aligned, and valid for `len` initialized items.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }

    #[derive(Deserialize)]
    struct JsonResult {
        schema_version: u64,
        mode: String,
        markdown: String,
        metadata: JsonMetadata,
        signals: JsonSignals,
        warnings: Vec<JsonWarning>,
        token_count: Option<u64>,
        tokenizer: Option<String>,
        truncated: bool,
        source: JsonSource,
    }

    #[derive(Deserialize)]
    struct JsonMetadata {
        title: Option<String>,
        description: Option<String>,
        language: Option<String>,
        canonical_url: Option<String>,
        url: Option<String>,
        open_graph: BTreeMap<String, Vec<String>>,
        json_ld: Vec<Box<RawValue>>,
    }

    #[derive(Deserialize)]
    struct JsonSignals {
        verdict: String,
        refetch: bool,
        visible_text_chars: u64,
        reasons: Vec<JsonReason>,
    }

    #[derive(Deserialize)]
    struct JsonReason {
        code: String,
        detail: String,
    }

    #[derive(Deserialize)]
    struct JsonWarning {
        code: String,
        message: String,
        count: u64,
    }

    #[derive(Deserialize)]
    struct JsonSource {
        kind: String,
        final_url: Option<String>,
        request_id: Option<String>,
        requests: u64,
    }

    /// Checks that every field of `htm_result_view` equals the matching member of
    /// `htm_result_json`, and that `htm_result_json` gives the same pointer and bytes on every
    /// call and leaves the view as it was.
    fn assert_view_matches_json(result: &Owned, label: &str) -> String {
        assert_eq!(result.status(), HTM_OK, "{label}");
        let view_ptr_before = result.view();
        assert!(!view_ptr_before.is_null(), "{label}: view must be non-NULL");

        let (json_ptr_1, json_len_1) = result.json_raw();
        assert!(!json_ptr_1.is_null(), "{label}: json must be non-NULL");
        let (json_ptr_2, json_len_2) = result.json_raw();
        assert_eq!(
            (json_ptr_1, json_len_1),
            (json_ptr_2, json_len_2),
            "{label}: htm_result_json must cache the same buffer"
        );

        let view_ptr_after = result.view();
        assert_eq!(
            view_ptr_before, view_ptr_after,
            "{label}: htm_result_view pointer must remain stable"
        );

        let json_text = result.json().unwrap();
        let parsed: JsonResult = serde_json::from_str(&json_text).unwrap();
        let raw_value: Value = serde_json::from_str(&json_text).unwrap();

        // SAFETY: `view_ptr_after` points to the live `HtmView` owned by `result`.
        let view = unsafe { &*view_ptr_after };

        // SAFETY: every pointer in `view` lives as long as `result`.
        unsafe {
            assert_eq!(view.schema_version, parsed.schema_version, "{label}");
            assert_eq!(read_required_str(view.mode, "mode"), parsed.mode, "{label}");
            assert_eq!(
                read_required_str(view.markdown, "markdown"),
                parsed.markdown,
                "{label}"
            );
            assert_eq!(
                read_str(view.title),
                parsed.metadata.title.as_deref(),
                "{label}: title"
            );
            assert_eq!(
                read_str(view.description),
                parsed.metadata.description.as_deref(),
                "{label}: description"
            );
            assert_eq!(
                read_str(view.language),
                parsed.metadata.language.as_deref(),
                "{label}: language"
            );
            assert_eq!(
                read_str(view.canonical_url),
                parsed.metadata.canonical_url.as_deref(),
                "{label}: canonical_url"
            );
            assert_eq!(
                read_str(view.url),
                parsed.metadata.url.as_deref(),
                "{label}: url"
            );

            let og = read_slice(view.open_graph, view.open_graph_len, "open_graph");
            let expected_og: Vec<(&String, &Vec<String>)> =
                parsed.metadata.open_graph.iter().collect();
            assert_eq!(og.len(), expected_og.len(), "{label}: open_graph len");
            for (got, (exp_name, exp_values)) in og.iter().zip(expected_og.iter()) {
                assert_eq!(
                    read_required_str(got.name, "open_graph.name"),
                    exp_name.as_str(),
                    "{label}: open_graph key"
                );
                let vals = read_slice(got.values, got.values_len, "open_graph.values");
                assert_eq!(
                    vals.len(),
                    exp_values.len(),
                    "{label}: open_graph values len"
                );
                for (gv, ev) in vals.iter().zip(exp_values.iter()) {
                    assert_eq!(
                        read_required_str(*gv, "open_graph.value"),
                        ev.as_str(),
                        "{label}: open_graph value"
                    );
                }
            }

            let json_ld = read_slice(view.json_ld, view.json_ld_len, "json_ld");
            assert_eq!(
                json_ld.len(),
                parsed.metadata.json_ld.len(),
                "{label}: json_ld len"
            );
            for (got, exp) in json_ld.iter().zip(parsed.metadata.json_ld.iter()) {
                assert_eq!(
                    read_required_str(*got, "json_ld"),
                    exp.get(),
                    "{label}: json_ld raw JSON text"
                );
            }

            assert_eq!(
                read_required_str(view.verdict, "verdict"),
                parsed.signals.verdict,
                "{label}: verdict"
            );
            assert!(
                view.refetch == 0 || view.refetch == 1,
                "{label}: refetch must be 0 or 1"
            );
            assert_eq!(
                view.refetch != 0,
                parsed.signals.refetch,
                "{label}: refetch"
            );
            assert_eq!(
                view.visible_text_chars, parsed.signals.visible_text_chars,
                "{label}: visible_text_chars"
            );

            let reasons = read_slice(view.reasons, view.reasons_len, "reasons");
            assert_eq!(
                reasons.len(),
                parsed.signals.reasons.len(),
                "{label}: reasons len"
            );
            for (got, exp) in reasons.iter().zip(parsed.signals.reasons.iter()) {
                assert_eq!(
                    read_required_str(got.code, "reason.code"),
                    exp.code,
                    "{label}: reason.code"
                );
                assert_eq!(
                    read_required_str(got.detail, "reason.detail"),
                    exp.detail,
                    "{label}: reason.detail"
                );
            }

            let warnings = read_slice(view.warnings, view.warnings_len, "warnings");
            assert_eq!(
                warnings.len(),
                parsed.warnings.len(),
                "{label}: warnings len"
            );
            for (got, exp) in warnings.iter().zip(parsed.warnings.iter()) {
                assert_eq!(
                    read_required_str(got.code, "warning.code"),
                    exp.code,
                    "{label}: warning.code"
                );
                assert_eq!(
                    read_required_str(got.message, "warning.message"),
                    exp.message,
                    "{label}: warning.message"
                );
                assert_eq!(got.count, exp.count, "{label}: warning.count");
            }

            assert!(
                view.truncated == 0 || view.truncated == 1,
                "{label}: truncated must be 0 or 1"
            );
            assert_eq!(view.truncated != 0, parsed.truncated, "{label}: truncated");

            assert_eq!(
                read_required_str(view.source_kind, "source_kind"),
                parsed.source.kind,
                "{label}: source_kind"
            );
            assert_eq!(
                read_str(view.source_final_url),
                parsed.source.final_url.as_deref(),
                "{label}: source_final_url"
            );
            assert_eq!(
                read_str(view.source_request_id),
                parsed.source.request_id.as_deref(),
                "{label}: source_request_id"
            );
            assert_eq!(
                view.source_requests, parsed.source.requests,
                "{label}: source_requests"
            );

            let has_tc_in_json = raw_value.get("token_count").is_some_and(|v| !v.is_null());
            assert!(
                view.has_token_count == 0 || view.has_token_count == 1,
                "{label}: has_token_count must be 0 or 1"
            );
            assert_eq!(
                view.has_token_count != 0,
                has_tc_in_json,
                "{label}: has_token_count"
            );
            assert_eq!(
                if view.has_token_count != 0 {
                    Some(view.token_count)
                } else {
                    assert_eq!(view.token_count, 0);
                    None
                },
                parsed.token_count,
                "{label}: token_count"
            );
            assert_eq!(
                read_str(view.tokenizer),
                parsed.tokenizer.as_deref(),
                "{label}: tokenizer"
            );
        }

        json_text
    }

    fn convert_call(bytes_api: bool, input: &[u8], options: &str, fallback: &str) -> Owned {
        let (in_p, in_l) = if input.is_empty() {
            (ptr::null(), 0)
        } else {
            (input.as_ptr(), input.len())
        };
        let (opt_p, opt_l) = if options.is_empty() {
            (ptr::null(), 0)
        } else {
            (options.as_ptr(), options.len())
        };
        let (fb_p, fb_l) = if fallback.is_empty() {
            (ptr::null(), 0)
        } else {
            (fallback.as_ptr(), fallback.len())
        };
        // SAFETY: every buffer is NULL with length 0 or points to a live slice.
        let handle = unsafe {
            if bytes_api {
                htm_convert_bytes(in_p, in_l, opt_p, opt_l, fb_p, fb_l, ptr::null(), 0)
            } else {
                htm_convert(in_p, in_l, opt_p, opt_l, fb_p, fb_l, ptr::null(), 0)
            }
        };
        assert!(!handle.is_null());
        Owned(handle)
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn c_layout_of_view_structs_matches_abi_2() {
        assert_eq!(size_of::<HtmStr>(), 16);
        assert_eq!(align_of::<HtmStr>(), 8);
        assert_eq!(offset_of!(HtmStr, ptr), 0);
        assert_eq!(offset_of!(HtmStr, len), 8);

        assert_eq!(size_of::<HtmProperty>(), 32);
        assert_eq!(align_of::<HtmProperty>(), 8);
        assert_eq!(offset_of!(HtmProperty, name), 0);
        assert_eq!(offset_of!(HtmProperty, values), 16);
        assert_eq!(offset_of!(HtmProperty, values_len), 24);

        assert_eq!(size_of::<HtmReason>(), 32);
        assert_eq!(align_of::<HtmReason>(), 8);
        assert_eq!(offset_of!(HtmReason, code), 0);
        assert_eq!(offset_of!(HtmReason, detail), 16);

        assert_eq!(size_of::<HtmWarning>(), 40);
        assert_eq!(align_of::<HtmWarning>(), 8);
        assert_eq!(offset_of!(HtmWarning, code), 0);
        assert_eq!(offset_of!(HtmWarning, message), 16);
        assert_eq!(offset_of!(HtmWarning, count), 32);

        assert_eq!(size_of::<HtmView>(), 312);
        assert_eq!(align_of::<HtmView>(), 8);
        assert_eq!(offset_of!(HtmView, schema_version), 0);
        assert_eq!(offset_of!(HtmView, mode), 8);
        assert_eq!(offset_of!(HtmView, markdown), 24);
        assert_eq!(offset_of!(HtmView, title), 40);
        assert_eq!(offset_of!(HtmView, description), 56);
        assert_eq!(offset_of!(HtmView, language), 72);
        assert_eq!(offset_of!(HtmView, canonical_url), 88);
        assert_eq!(offset_of!(HtmView, url), 104);
        assert_eq!(offset_of!(HtmView, open_graph), 120);
        assert_eq!(offset_of!(HtmView, open_graph_len), 128);
        assert_eq!(offset_of!(HtmView, json_ld), 136);
        assert_eq!(offset_of!(HtmView, json_ld_len), 144);
        assert_eq!(offset_of!(HtmView, verdict), 152);
        assert_eq!(offset_of!(HtmView, refetch), 168);
        assert_eq!(offset_of!(HtmView, visible_text_chars), 176);
        assert_eq!(offset_of!(HtmView, reasons), 184);
        assert_eq!(offset_of!(HtmView, reasons_len), 192);
        assert_eq!(offset_of!(HtmView, warnings), 200);
        assert_eq!(offset_of!(HtmView, warnings_len), 208);
        assert_eq!(offset_of!(HtmView, truncated), 216);
        assert_eq!(offset_of!(HtmView, source_kind), 224);
        assert_eq!(offset_of!(HtmView, source_final_url), 240);
        assert_eq!(offset_of!(HtmView, source_request_id), 256);
        assert_eq!(offset_of!(HtmView, source_requests), 272);
        assert_eq!(offset_of!(HtmView, has_token_count), 280);
        assert_eq!(offset_of!(HtmView, token_count), 288);
        assert_eq!(offset_of!(HtmView, tokenizer), 296);
    }

    #[test]
    fn rich_page_with_og_jsonld_warnings_reasons_tokens_and_absent_values() {
        let html = concat!(
            "<!DOCTYPE html><html><head>",
            "<title>Rich Title</title>",
            "<meta property=\"og:title\" content=\"OG Title\">",
            "<meta property=\"og:image\" content=\"https://example.com/1.png\">",
            "<meta property=\"og:image\" content=\"https://example.com/2.png\">",
            "<meta property=\"article:tag\" content=\"rust\">",
            "<script type=\"application/ld+json\">{\"@context\":\"https://schema.org\",\"@type\":\"Article\",\"name\":\"A\"}</script>",
            "<script type=\"application/ld+json\">[1, 2, 3]</script>",
            "<script type=\"application/ld+json\">{broken</script>",
            "</head><body>",
            "<p><a href=\"javascript:alert(1)\">Short</a> text.</p>",
            "</body></html>",
        );

        for options in [
            r#"{"mode":"llm","max_tokens":1}"#,
            r#"{"mode":"full","max_tokens":1}"#,
        ] {
            let result = convert_call(false, html.as_bytes(), options, "");
            assert_view_matches_json(&result, options);

            // SAFETY: `view` is live while `result` is in scope.
            let view = unsafe { &*result.view() };
            // SAFETY: pointers in `view` are owned by `result`.
            unsafe {
                assert_eq!(view.schema_version, 1);
                assert_eq!(read_str(view.title), Some("Rich Title"));
                assert_eq!(read_str(view.description), None);
                assert_eq!(read_str(view.language), None);
                assert_eq!(read_str(view.canonical_url), None);
                assert_eq!(read_str(view.url), None);
                assert_eq!(read_str(view.source_final_url), None);
                assert_eq!(read_str(view.source_request_id), None);
                assert_eq!(view.open_graph_len, 3);
                assert_eq!(view.json_ld_len, 2);
                assert!(view.reasons_len >= 1, "expected thin-page reasons");
                assert!(
                    view.warnings_len >= 2,
                    "expected invalid json_ld + unsafe_url warnings"
                );
                assert_eq!(view.has_token_count, 1);
                assert_eq!(read_str(view.tokenizer), Some("estimate-v1"));
            }
        }
    }

    #[test]
    fn present_empty_text_has_non_null_ptr_and_errors_give_null_view() {
        // SAFETY: NULL is permitted for `htm_result_view`.
        assert!(unsafe { htm_result_view(ptr::null()) }.is_null());

        let err = convert_call(false, b"<p>hi</p>", "{", "");
        assert_eq!(err.status(), HTM_INVALID_OPTION);
        assert!(err.view().is_null());

        let empty = convert_call(false, b"", "", "");
        assert_view_matches_json(&empty, "empty");
        // SAFETY: `empty` succeeded so view is non-NULL and live.
        let view = unsafe { &*empty.view() };
        assert!(
            !view.markdown.ptr.is_null(),
            "present empty markdown must have a non-NULL ptr"
        );
        assert_eq!(view.markdown.len, 0);
        assert!(view.title.ptr.is_null() && view.title.len == 0);
        assert!(view.open_graph.is_null() && view.open_graph_len == 0);
        assert!(view.json_ld.is_null() && view.json_ld_len == 0);
    }

    #[derive(Deserialize)]
    struct FixtureCase {
        id: String,
        input: String,
        #[serde(default)]
        input_kind: String,
        #[serde(default)]
        options: BTreeMap<String, Box<RawValue>>,
        modes: Vec<String>,
        expect: BTreeMap<String, FixtureExpect>,
    }

    #[derive(Deserialize)]
    struct FixtureExpect {
        #[serde(default)]
        error: String,
    }

    fn discover_fixture_cases() -> Vec<(PathBuf, FixtureCase)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cases");
        let mut groups: Vec<PathBuf> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| {
                let p = e.unwrap().path();
                p.is_dir().then_some(p)
            })
            .collect();
        groups.sort();

        let mut cases = Vec::new();
        for group in groups {
            let mut dirs: Vec<PathBuf> = fs::read_dir(&group)
                .unwrap()
                .filter_map(|e| {
                    let p = e.unwrap().path();
                    p.is_dir().then_some(p)
                })
                .collect();
            dirs.sort();
            for dir in dirs {
                let case_path = dir.join("case.json");
                if !case_path.exists() {
                    continue;
                }
                let spec: FixtureCase =
                    serde_json::from_str(&fs::read_to_string(&case_path).unwrap()).unwrap();
                cases.push((dir, spec));
            }
        }
        cases
    }

    #[test]
    fn every_fixture_view_matches_json_and_json_matches_core() {
        let cases = discover_fixture_cases();
        let mut total_runs = 0usize;

        for (dir, spec) in cases {
            let input_bytes = fs::read(dir.join(&spec.input)).unwrap();
            let bytes_api = spec.input_kind == "bytes";
            for mode in &spec.modes {
                total_runs += 1;
                let expect = spec.expect.get(mode).unwrap();
                let mut opts_map = serde_json::Map::new();
                for (k, v) in &spec.options {
                    opts_map.insert(k.clone(), serde_json::from_str(v.get()).unwrap());
                }
                opts_map.insert("mode".to_owned(), Value::String(mode.clone()));
                let opts_json = serde_json::to_string(&Value::Object(opts_map)).unwrap();
                let label = format!("{}/{mode}", spec.id);

                let result = convert_call(bytes_api, &input_bytes, &opts_json, "");
                if !expect.error.is_empty() {
                    assert_ne!(result.status(), HTM_OK, "{label}: expected error");
                    assert!(
                        result.view().is_null(),
                        "{label}: error must give NULL view"
                    );
                    assert_eq!(result.json(), None, "{label}: error must give NULL json");
                    continue;
                }

                let got_json = assert_view_matches_json(&result, &label);

                // The JSON is, byte for byte, what the core's result serializes to.
                let mut core_opts: Options = serde_json::from_str(&opts_json).unwrap();
                core_opts = core_opts.with_mode(match mode.as_str() {
                    "llm" => Mode::Llm,
                    "full" => Mode::Full,
                    other => panic!("unexpected mode {other}"),
                });
                let expected_conv = if bytes_api {
                    html_to_markdown_converter::convert_bytes(&input_bytes, &core_opts).unwrap()
                } else {
                    let lossy = String::from_utf8_lossy(&input_bytes);
                    html_to_markdown_converter::convert(&lossy, &core_opts).unwrap()
                };
                let expected_json = serde_json::to_string(&expected_conv).unwrap();
                assert_eq!(
                    got_json, expected_json,
                    "{label}: htm_result_json differs from core canonical JSON"
                );
            }
        }

        assert!(
            total_runs >= 900,
            "expected at least 900 fixture runs, saw {total_runs}"
        );
    }

    #[test]
    fn concurrent_view_and_lazy_json_reads() {
        let html = concat!(
            "<html><head><title>Shared</title>",
            "<meta property=\"og:title\" content=\"OG Shared\">",
            "<script type=\"application/ld+json\">{\"@type\":\"WebPage\"}</script>",
            "</head><body><p>Hello world.</p></body></html>",
        );
        let result = convert_call(false, html.as_bytes(), "", "");
        assert_eq!(result.status(), HTM_OK);

        // SAFETY: `result` stays alive across the entire thread scope.
        let shared: &HtmResult = unsafe { &*result.0 };
        let expected_json = {
            let core = html_to_markdown_converter::convert(html, &Options::new()).unwrap();
            serde_json::to_string(&core).unwrap()
        };

        let first_view_addr = std::sync::atomic::AtomicUsize::new(0);
        let first_json_addr = std::sync::atomic::AtomicUsize::new(0);

        std::thread::scope(|scope| {
            for _ in 0..64 {
                scope.spawn(|| {
                    let ptr = ptr::from_ref(shared);
                    for _ in 0..16 {
                        // SAFETY: `ptr` points to live `shared` result.
                        let view_ptr = unsafe { htm_result_view(ptr) };
                        assert!(!view_ptr.is_null());
                        let view_addr = view_ptr as usize;
                        let prev = first_view_addr.compare_exchange(
                            0,
                            view_addr,
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        if let Err(existing) = prev {
                            assert_eq!(existing, view_addr);
                        }
                        // SAFETY: `view_ptr` lives as long as `shared`.
                        let view = unsafe { &*view_ptr };
                        // SAFETY: view strings live as long as `shared`.
                        unsafe {
                            assert_eq!(read_str(view.title), Some("Shared"));
                            assert_eq!(view.open_graph_len, 1);
                            assert_eq!(view.json_ld_len, 1);
                        }

                        let mut len = 0;
                        // SAFETY: `ptr` is live and `len` is writable.
                        let json_ptr = unsafe { htm_result_json(ptr, &raw mut len) };
                        assert!(!json_ptr.is_null());
                        let json_addr = json_ptr as usize;
                        let prev_json = first_json_addr.compare_exchange(
                            0,
                            json_addr,
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                        );
                        if let Err(existing) = prev_json {
                            assert_eq!(existing, json_addr);
                        }
                        // SAFETY: `json_ptr` is valid for `len` bytes while `shared` lives.
                        let bytes = unsafe { std::slice::from_raw_parts(json_ptr, len) };
                        assert_eq!(bytes, expected_json.as_bytes());
                    }
                });
            }
        });
    }
}
