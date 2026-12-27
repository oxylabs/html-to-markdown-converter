//! The fixture runner finds cases, rejects an empty case directory, and explains mismatches.
#![expect(
    clippy::expect_used,
    reason = "a failed test setup should stop the test"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use fixture_runner::{Mode, ModeRule, Outcome};

/// A fresh directory under the system temp directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> TempDir {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("fixture-runner-{}-{label}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_case(root: &Path, group: &str, id: &str, expected: &str) {
    let dir = root.join(group).join(id);
    fs::create_dir_all(&dir).expect("case dir");
    let case = format!(
        r#"{{
  "id": "{id}",
  "description": "A test case",
  "tags": ["{group}"],
  "input": "input.html",
  "options": {{}},
  "modes": ["full"],
  "expect": {{ "full": {{ "markdown": "expected.full.md" }} }}
}}
"#
    );
    fs::write(dir.join("case.json"), case).expect("case.json");
    fs::write(dir.join("input.html"), "<p>Hi</p>").expect("input");
    fs::write(dir.join("expected.full.md"), expected).expect("expected");
}

#[test]
fn an_empty_case_directory_is_an_error() {
    let tmp = TempDir::new("empty");
    let err = fixture_runner::discover(&tmp.0).expect_err("no cases must be an error");
    assert!(
        err.to_string().contains("no fixture cases"),
        "message: {err}"
    );
}

#[test]
fn discovery_finds_cases_sorted_by_group_and_id() {
    let tmp = TempDir::new("sorted");
    write_case(&tmp.0, "lists", "b-case", "Hi\n");
    write_case(&tmp.0, "blocks", "z-case", "Hi\n");
    write_case(&tmp.0, "blocks", "a-case", "Hi\n");
    let cases = fixture_runner::discover(&tmp.0).expect("discover");
    let ids: Vec<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["a-case", "z-case", "b-case"]);
    assert_eq!(cases[0].group, "blocks");
}

#[test]
fn a_mismatch_fails_with_a_unified_diff() {
    let tmp = TempDir::new("mismatch");
    write_case(&tmp.0, "blocks", "mismatch-001", "Hello\nworld\n");
    let cases = fixture_runner::discover(&tmp.0).expect("discover");
    let err = fixture_runner::check_output(
        &cases[0],
        Mode::Full,
        &Outcome::Markdown("Hello\nthere\n".into()),
    )
    .expect_err("a mismatch must fail");
    assert!(err.contains("mismatch-001"), "names the case: {err}");
    assert!(err.contains("-world"), "shows the expected line: {err}");
    assert!(err.contains("+there"), "shows the actual line: {err}");
}

#[test]
fn a_match_passes() {
    let tmp = TempDir::new("match");
    write_case(&tmp.0, "blocks", "match-001", "Hi\n");
    let cases = fixture_runner::discover(&tmp.0).expect("discover");
    fixture_runner::check_output(&cases[0], Mode::Full, &Outcome::Markdown("Hi\n".into()))
        .expect("match");
}

#[test]
fn checks_report_duplicate_ids_and_missing_files() {
    let tmp = TempDir::new("checks");
    write_case(&tmp.0, "blocks", "dup-001", "Hi\n");
    write_case(&tmp.0, "lists", "dup-001", "Hi\n");
    fs::remove_file(tmp.0.join("lists/dup-001/expected.full.md")).expect("remove");
    let cases = fixture_runner::discover(&tmp.0).expect("discover");
    let problems = fixture_runner::check_cases(&cases, ModeRule::FullOnly);
    let text = problems.join("\n");
    assert!(text.contains("duplicate id dup-001"), "{text}");
    assert!(text.contains("expected.full.md"), "{text}");
}

#[test]
fn an_unknown_field_in_case_json_is_an_error() {
    let tmp = TempDir::new("unknown");
    write_case(&tmp.0, "blocks", "unknown-001", "Hi\n");
    let path = tmp.0.join("blocks/unknown-001/case.json");
    let text = fs::read_to_string(&path)
        .expect("read")
        .replace("\"tags\"", "\"tagz\"");
    fs::write(&path, text).expect("write");
    let err = fixture_runner::discover(&tmp.0).expect_err("unknown fields are rejected");
    assert!(
        err.to_string().contains("unknown-001"),
        "names the case: {err}"
    );
}
