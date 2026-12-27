//! Discovers, checks and runs the language-neutral fixture cases (development only).
//!
//! A case is a directory `<cases>/<group>/<id>/` holding `case.json`, the input file and the
//! expected output of each mode it runs in. Every language package runs the same cases, and
//! expected Markdown is compared byte for byte.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub mod inputs;

/// The environment variable that points the runners at another fixtures directory.
pub const FIXTURES_DIR_ENV: &str = "HTM_FIXTURES_DIR";

/// A conversion mode, as the fixtures name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The whole page.
    Full,
    /// Only the main content.
    Llm,
}

impl Mode {
    /// The canonical name: `full` or `llm`.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Llm => "llm",
        }
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How the input file reaches the converter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    /// Read as UTF-8 text and passed to `convert`.
    #[default]
    Text,
    /// Passed as bytes to `convert_bytes`, which detects the encoding.
    Bytes,
}

/// What one mode of a case expects: either Markdown (and optionally parts of the result) or an
/// error code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Expectation {
    /// The file holding the byte-exact expected Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    /// The file holding the expected parts of the result; only the fields present are compared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// The expected error code, for a case that must fail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The contents of `case.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct CaseFile {
    /// Stable, unique and kebab-case; the same as the case's directory name. Never reused.
    pub id: String,
    /// What the case checks, in one sentence.
    pub description: String,
    /// Labels for filtering.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The input file, relative to the case directory.
    pub input: String,
    /// How the input reaches the converter.
    #[serde(default)]
    pub input_kind: InputKind,
    /// Options by their canonical names. The runner sets `mode` itself.
    #[serde(default)]
    pub options: Map<String, Value>,
    /// The modes the case runs in.
    #[serde(default = "both_modes")]
    pub modes: Vec<Mode>,
    /// The expectation for each mode in `modes`.
    pub expect: BTreeMap<Mode, Expectation>,
}

fn both_modes() -> Vec<Mode> {
    vec![Mode::Full, Mode::Llm]
}

/// A discovered case.
#[derive(Clone, Debug)]
pub struct Case {
    /// The group: the name of the directory that holds the case.
    pub group: String,
    /// The case id, from `case.json`.
    pub id: String,
    /// The case directory.
    pub dir: PathBuf,
    /// The parsed `case.json`.
    pub file: CaseFile,
}

impl Case {
    /// Reads the input file, byte-exact.
    ///
    /// # Errors
    ///
    /// When the file cannot be read.
    pub fn read_input(&self) -> io::Result<Vec<u8>> {
        fs::read(self.dir.join(&self.file.input))
    }

    /// The expectation for `mode`, if the case runs in that mode.
    pub fn expectation(&self, mode: Mode) -> Option<&Expectation> {
        if self.file.modes.contains(&mode) {
            self.file.expect.get(&mode)
        } else {
            None
        }
    }
}

/// Why the cases could not be discovered.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The directory holds no case; an empty suite must never pass.
    NoCases(PathBuf),
    /// A directory or file could not be read.
    Io(PathBuf, io::Error),
    /// A `case.json` is not valid.
    Parse(PathBuf, serde_json::Error),
    /// A case directory has no `case.json`.
    MissingCaseFile(PathBuf),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoCases(dir) => write!(f, "no fixture cases found in {}", dir.display()),
            Error::Io(path, err) => write!(f, "cannot read {}: {err}", path.display()),
            Error::Parse(path, err) => write!(f, "invalid {}: {err}", path.display()),
            Error::MissingCaseFile(dir) => write!(f, "{} has no case.json", dir.display()),
        }
    }
}

impl std::error::Error for Error {}

/// The fixtures directory: the one named by [`FIXTURES_DIR_ENV`], or `default`.
pub fn fixtures_dir(default: &Path) -> PathBuf {
    std::env::var_os(FIXTURES_DIR_ENV).map_or_else(|| default.to_path_buf(), PathBuf::from)
}

/// Finds every case under `cases_dir` (`<group>/<id>/case.json`), sorted by group, then id.
///
/// # Errors
///
/// When a directory or `case.json` cannot be read or parsed, a case directory has no
/// `case.json`, or no case exists at all.
pub fn discover(cases_dir: &Path) -> Result<Vec<Case>, Error> {
    let mut cases = Vec::new();
    for group_dir in sorted_subdirs(cases_dir)? {
        let group = dir_name(&group_dir);
        for case_dir in sorted_subdirs(&group_dir)? {
            let path = case_dir.join("case.json");
            if !path.is_file() {
                return Err(Error::MissingCaseFile(case_dir));
            }
            let text = fs::read_to_string(&path).map_err(|err| Error::Io(path.clone(), err))?;
            let file: CaseFile =
                serde_json::from_str(&text).map_err(|err| Error::Parse(path, err))?;
            cases.push(Case {
                group: group.clone(),
                id: file.id.clone(),
                dir: case_dir,
                file,
            });
        }
    }
    if cases.is_empty() {
        return Err(Error::NoCases(cases_dir.to_path_buf()));
    }
    Ok(cases)
}

fn sorted_subdirs(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let entries = fs::read_dir(dir).map_err(|err| Error::Io(dir.to_path_buf(), err))?;
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| Error::Io(dir.to_path_buf(), err))?;
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.sort();
    Ok(dirs)
}

fn dir_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The groups that show what `llm` mode does: under `ModeRule::FullOnly` they still cover both
/// modes.
const LLM_GROUPS: [&str; 2] = ["llm-extraction", "llm-policies"];

/// Which modes every case must cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeRule {
    /// Every case runs in `full` mode only, except the groups
    /// that show what `llm` mode does, which run in both.
    FullOnly,
    /// Every case runs in both modes.
    Both,
}

/// Checks the structure of the cases. Returns one line per problem; empty means all is well.
pub fn check_cases(cases: &[Case], rule: ModeRule) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: BTreeMap<&str, &Path> = BTreeMap::new();
    for case in cases {
        let f = &case.file;
        let here = case.dir.display();
        if let Some(first) = seen.insert(f.id.as_str(), case.dir.as_path()) {
            problems.push(format!(
                "duplicate id {}: {} and {here}",
                f.id,
                first.display()
            ));
        }
        if !is_kebab_case(&f.id) {
            problems.push(format!("{here}: id {:?} is not kebab-case", f.id));
        }
        if dir_name(&case.dir) != f.id {
            problems.push(format!(
                "{here}: id {} differs from the directory name",
                f.id
            ));
        }
        if f.description.trim().is_empty() {
            problems.push(format!("{here}: description is empty"));
        }
        if !case.dir.join(&f.input).is_file() {
            problems.push(format!("{here}: input file {} is missing", f.input));
        }
        if f.options.contains_key("mode") {
            problems.push(format!(
                "{here}: options must not set mode; list the modes in \"modes\""
            ));
        }
        let modes: BTreeSet<Mode> = f.modes.iter().copied().collect();
        if modes.is_empty() || modes.len() != f.modes.len() {
            problems.push(format!("{here}: modes must list each mode once"));
        }
        let wanted: BTreeSet<Mode> = match rule {
            ModeRule::FullOnly if !LLM_GROUPS.contains(&case.group.as_str()) => [Mode::Full].into(),
            ModeRule::FullOnly | ModeRule::Both => [Mode::Full, Mode::Llm].into(),
        };
        if modes != wanted {
            let names: Vec<&str> = wanted.iter().map(|m| m.as_str()).collect();
            problems.push(format!("{here}: modes must be {names:?}"));
        }
        for mode in &modes {
            let Some(expect) = f.expect.get(mode) else {
                problems.push(format!("{here}: no expectation for mode {mode}"));
                continue;
            };
            match (&expect.markdown, &expect.error) {
                (Some(_), Some(_)) => problems.push(format!(
                    "{here}: mode {mode} expects both Markdown and an error"
                )),
                (None, None) => problems.push(format!(
                    "{here}: mode {mode} expects neither Markdown nor an error"
                )),
                _ => {}
            }
            for file in [&expect.markdown, &expect.result].into_iter().flatten() {
                if !case.dir.join(file).is_file() {
                    problems.push(format!(
                        "{here}: expected file {file} (mode {mode}) is missing"
                    ));
                }
            }
        }
        for mode in f.expect.keys() {
            if !modes.contains(mode) {
                problems.push(format!(
                    "{here}: has an expectation for mode {mode}, which it does not run"
                ));
            }
        }
    }
    problems
}

/// Whether `id` is kebab-case: lower-case letters and digits in words joined by single hyphens.
pub fn is_kebab_case(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// What a converter produced for one case and mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The converted Markdown.
    Markdown(String),
    /// The conversion failed with this error code.
    Error(String),
    /// The converter cannot run this case, for the reason given.
    Unsupported(String),
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Markdown(md) => write!(f, "Markdown ({} bytes)", md.len()),
            Outcome::Error(code) => write!(f, "error {code}"),
            Outcome::Unsupported(why) => write!(f, "unsupported: {why}"),
        }
    }
}

/// Compares an outcome with the case's expectation for `mode`.
///
/// # Errors
///
/// A message naming the case and mode, with a unified diff when the Markdown differs.
pub fn check_output(case: &Case, mode: Mode, actual: &Outcome) -> Result<(), String> {
    let id = &case.id;
    let Some(expect) = case.expectation(mode) else {
        return Err(format!("{id} ({mode}): the case does not run in this mode"));
    };
    match (&expect.error, &expect.markdown, actual) {
        (Some(code), _, Outcome::Error(got)) if got == code => Ok(()),
        (Some(code), _, other) => Err(format!("{id} ({mode}): expected error {code}, got {other}")),
        (None, Some(file), Outcome::Markdown(got)) => {
            let expected = read_utf8(&case.dir.join(file))?;
            if expected == *got {
                Ok(())
            } else {
                Err(format!(
                    "{id} ({mode}): Markdown differs from {file}\n{}",
                    unified_diff(&expected, got)
                ))
            }
        }
        (None, Some(_), other) => Err(format!("{id} ({mode}): expected Markdown, got {other}")),
        (None, None, _) => Err(format!(
            "{id} ({mode}): the expectation names neither Markdown nor an error"
        )),
    }
}

/// Writes a missing expected result for `mode`: the actual result, cut to the fields the other
/// mode's expected result checks. Existing expected results are never rewritten. Returns
/// whether it wrote a file.
///
/// # Errors
///
/// A message naming the case when no other mode has an expected result, or a file cannot be
/// read or written.
pub fn bless_missing_result(case: &Case, mode: Mode, actual: &Value) -> Result<bool, String> {
    let Some(file) = case.expectation(mode).and_then(|e| e.result.as_ref()) else {
        return Ok(false);
    };
    let path = case.dir.join(file);
    if path.exists() {
        return Ok(false);
    }
    let template = case
        .file
        .modes
        .iter()
        .filter(|&&other| other != mode)
        .find_map(|&other| case.expectation(other)?.result.as_ref())
        .ok_or_else(|| format!("{} ({mode}): no other expected result to follow", case.id))?;
    let text = read_utf8(&case.dir.join(template))?;
    let template: Value = serde_json::from_str(&text)
        .map_err(|err| format!("{}: invalid {template}: {err}", case.id))?;
    let mut out = serde_json::to_string_pretty(&project(&template, actual))
        .map_err(|err| format!("{}: {err}", case.id))?;
    out.push('\n');
    fs::write(&path, out).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(true)
}

/// `actual` cut to the shape of `template`: an object keeps the template's keys, an array's
/// items take the shape of the template's first item, anything else is the actual value.
fn project(template: &Value, actual: &Value) -> Value {
    match (template, actual) {
        (Value::Object(want), Value::Object(got)) => Value::Object(
            want.iter()
                .filter_map(|(key, shape)| Some((key.clone(), project(shape, got.get(key)?))))
                .collect(),
        ),
        (Value::Array(want), Value::Array(got)) => match want.first() {
            Some(shape) => Value::Array(got.iter().map(|item| project(shape, item)).collect()),
            None => actual.clone(),
        },
        _ => actual.clone(),
    }
}

/// Compares a converted result with the case's expected parts of the result, if it has any.
/// Objects are compared field by field, and only the fields present in the expectation count;
/// lists must have the same length and are compared item by item.
///
/// # Errors
///
/// A message naming the case, the mode and the first differing field.
pub fn check_result(case: &Case, mode: Mode, actual: &Value) -> Result<(), String> {
    let Some(file) = case.expectation(mode).and_then(|e| e.result.as_ref()) else {
        return Ok(());
    };
    let text = read_utf8(&case.dir.join(file))?;
    let expected: Value =
        serde_json::from_str(&text).map_err(|err| format!("{}: invalid {file}: {err}", case.id))?;
    subset(&expected, actual, "result").map_err(|why| format!("{} ({mode}): {why}", case.id))
}

fn subset(expected: &Value, actual: &Value, path: &str) -> Result<(), String> {
    match (expected, actual) {
        (Value::Object(want), Value::Object(got)) => {
            for (key, want_value) in want {
                let field = format!("{path}.{key}");
                match got.get(key) {
                    Some(got_value) => subset(want_value, got_value, &field)?,
                    None => return Err(format!("{field} is missing")),
                }
            }
            Ok(())
        }
        (Value::Array(want), Value::Array(got)) if want.len() == got.len() => {
            for (index, (want_item, got_item)) in want.iter().zip(got).enumerate() {
                subset(want_item, got_item, &format!("{path}[{index}]"))?;
            }
            Ok(())
        }
        _ if expected == actual => Ok(()),
        _ => Err(format!("{path}: expected {expected}, got {actual}")),
    }
}

/// Writes `markdown` as the expected Markdown of a case and mode.
/// Returns whether the file changed.
///
/// # Errors
///
/// When the case expects no Markdown in that mode, or the file cannot be written.
pub fn bless(case: &Case, mode: Mode, markdown: &str) -> Result<bool, String> {
    let Some(file) = case.expectation(mode).and_then(|e| e.markdown.as_ref()) else {
        return Err(format!(
            "{} ({mode}): no expected Markdown file to bless",
            case.id
        ));
    };
    let path = case.dir.join(file);
    if fs::read(&path).ok().as_deref() == Some(markdown.as_bytes()) {
        return Ok(false);
    }
    fs::write(&path, markdown).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(true)
}

/// A unified diff from `expected` to `actual`, line by line.
pub fn unified_diff(expected: &str, actual: &str) -> String {
    similar::TextDiff::from_lines(expected, actual)
        .unified_diff()
        .context_radius(3)
        .header("expected", "actual")
        .to_string()
}

fn read_utf8(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8", path.display()))
}

/// The JSON Schema of `case.json`, as committed in `fixtures/schema/case.schema.json`.
///
/// # Errors
///
/// When the schema cannot be serialized.
#[cfg(feature = "schema")]
pub fn case_schema() -> Result<String, serde_json::Error> {
    let schema = schemars::schema_for!(CaseFile);
    let mut text = serde_json::to_string_pretty(&schema)?;
    text.push('\n');
    Ok(text)
}

/// Runs a case in `mode` through the core's `convert`, with the case's options.
#[cfg(feature = "convert")]
pub fn convert_case(case: &Case, mode: Mode) -> Outcome {
    convert_case_with_result(case, mode).0
}

/// Like [`convert_case`], and also returns the serialized result of a successful conversion.
#[cfg(feature = "convert")]
pub fn convert_case_with_result(case: &Case, mode: Mode) -> (Outcome, Option<Value>) {
    use html_to_markdown_converter as core;
    let unsupported = |why: String| (Outcome::Unsupported(why), None);
    let input = match case.read_input() {
        Ok(bytes) => bytes,
        Err(err) => return unsupported(format!("cannot read the input: {err}")),
    };
    let options: core::Options =
        match serde_json::from_value(Value::Object(case.file.options.clone())) {
            Ok(options) => options,
            Err(err) => return unsupported(format!("invalid options: {err}")),
        };
    let options = options.with_mode(match mode {
        Mode::Full => core::Mode::Full,
        Mode::Llm => core::Mode::Llm,
    });
    let converted = match case.file.input_kind {
        InputKind::Text => {
            let Ok(html) = String::from_utf8(input) else {
                return unsupported("a text input must be UTF-8".into());
            };
            core::convert(&html, &options)
        }
        InputKind::Bytes => core::convert_bytes(&input, &options),
    };
    match converted {
        Ok(conversion) => {
            let result = serde_json::to_value(&conversion).ok();
            (Outcome::Markdown(conversion.into_markdown()), result)
        }
        Err(err) => (Outcome::Error(err.code().into()), None),
    }
}
