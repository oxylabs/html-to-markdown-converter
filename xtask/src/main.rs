//! Developer commands for this repository: `cargo xtask <command>`. Not part of any published
//! package.

mod ffi;
mod notices;
mod supplements;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fixture_runner::{Case, Mode as CaseMode, ModeRule, Outcome};
use html_to_markdown_converter::{Conversion, Mode, Options};

/// Every case covers both modes.
const MODE_RULE: ModeRule = ModeRule::Both;

const USAGE: &str = "usage:
  cargo xtask fixtures check
      validate every fixture case and the committed case schema
  cargo xtask fixtures schema
      regenerate fixtures/schema/case.schema.json
  cargo xtask schema [--check]
      regenerate schema/options.schema.json and schema/result.schema.json, or check them
  cargo xtask bless [--group GROUP] [--id ID] [--mode full|llm]
      rewrite expected Markdown from the current converter (never in CI; review the diff)
  cargo xtask bless help
      rewrite crates/core/tests/help.txt from `htm --help` (review the diff)
  cargo xtask notices
      write THIRD-PARTY-NOTICES.md and the packages' copies with cargo-about (needs network)
  cargo xtask ffi
      build the C library (dist profile), check its exports, and run the C smoke test linked
      dynamically and statically under the sanitizers
  cargo xtask ffi exports DIR
      check that the C library in DIR exports exactly the functions of htm.h
  cargo xtask convert FILE [--mode llm|full] [--url URL] [--http-status N] [--json]
      print the Markdown of an HTML file, or with --json the whole result";

pub(crate) enum Failure {
    Usage(String),
    Failed(String),
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["fixtures", "check"] => fixtures_check(),
        ["fixtures", "schema"] => fixtures_schema(),
        ["notices"] => notices::write(&repo_root()),
        ["schema"] => schema(false),
        ["schema", "--check"] => schema(true),
        ["bless", "help"] => bless_help(&repo_root()),
        ["bless", rest @ ..] => bless(rest),
        ["convert", rest @ ..] => convert_file(rest),
        ["ffi", rest @ ..] => ffi::run(&repo_root(), rest),
        _ => Err(Failure::Usage("unknown command".into())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(why)) => {
            eprintln!("cargo xtask: {why}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Failed(why)) => {
            eprintln!("cargo xtask: {why}");
            ExitCode::FAILURE
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixtures_dir() -> PathBuf {
    fixture_runner::fixtures_dir(&repo_root().join("fixtures"))
}

fn schema_path() -> PathBuf {
    fixtures_dir().join("schema").join("case.schema.json")
}

fn load_cases() -> Result<Vec<Case>, Failure> {
    fixture_runner::discover(&fixtures_dir().join("cases"))
        .map_err(|err| Failure::Failed(err.to_string()))
}

fn generated_schema() -> Result<String, Failure> {
    fixture_runner::case_schema()
        .map_err(|err| Failure::Failed(format!("cannot generate the case schema: {err}")))
}

fn fixtures_check() -> Result<(), Failure> {
    let cases = load_cases()?;
    let mut problems = fixture_runner::check_cases(&cases, MODE_RULE);
    let committed = fs::read_to_string(schema_path()).unwrap_or_default();
    if committed != generated_schema()? {
        problems.push(format!(
            "{} is out of date: run `cargo xtask fixtures schema`",
            schema_path().display()
        ));
    }
    if problems.is_empty() {
        println!("{} fixture cases are valid", cases.len());
        Ok(())
    } else {
        Err(Failure::Failed(problems.join("\n")))
    }
}

fn fixtures_schema() -> Result<(), Failure> {
    let path = schema_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)
            .map_err(|err| Failure::Failed(format!("cannot create {}: {err}", dir.display())))?;
    }
    fs::write(&path, generated_schema()?)
        .map_err(|err| Failure::Failed(format!("cannot write {}: {err}", path.display())))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// The JSON Schemas of the canonical options and result: file name and contents.
fn api_schemas() -> Result<[(&'static str, String); 2], Failure> {
    let text = |schema: schemars::Schema| {
        serde_json::to_string_pretty(&schema)
            .map(|text| text + "\n")
            .map_err(|err| Failure::Failed(format!("cannot serialize a schema: {err}")))
    };
    Ok([
        ("options.schema.json", text(schemars::schema_for!(Options))?),
        (
            "result.schema.json",
            text(schemars::schema_for!(Conversion))?,
        ),
    ])
}

/// Writes the schemas of the options and the result, or with `check` only compares them with the
/// committed files.
fn schema(check: bool) -> Result<(), Failure> {
    let dir = repo_root().join("schema");
    let mut stale = Vec::new();
    for (name, text) in api_schemas()? {
        let path = dir.join(name);
        if fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
            continue;
        }
        if check {
            stale.push(format!(
                "{} is out of date: run `cargo xtask schema`",
                path.display()
            ));
            continue;
        }
        fs::create_dir_all(&dir)
            .map_err(|err| Failure::Failed(format!("cannot create {}: {err}", dir.display())))?;
        fs::write(&path, text)
            .map_err(|err| Failure::Failed(format!("cannot write {}: {err}", path.display())))?;
        println!("wrote {}", path.display());
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(Failure::Failed(stale.join("\n")))
    }
}

/// Reads `--name value` pairs; every name must be in `allowed`.
fn flags<'a>(args: &[&'a str], allowed: &[&str]) -> Result<Vec<(&'a str, &'a str)>, Failure> {
    let mut pairs = Vec::new();
    let mut rest = args.iter();
    while let Some(name) = rest.next() {
        if !allowed.contains(name) {
            return Err(Failure::Usage(format!("unexpected argument {name}")));
        }
        let value = rest
            .next()
            .ok_or_else(|| Failure::Usage(format!("{name} needs a value")))?;
        pairs.push((*name, *value));
    }
    Ok(pairs)
}

fn case_mode(name: &str) -> Result<CaseMode, Failure> {
    match name {
        "full" => Ok(CaseMode::Full),
        "llm" => Ok(CaseMode::Llm),
        other => Err(Failure::Usage(format!(
            "unknown mode {other:?} (expected full or llm)"
        ))),
    }
}

fn bless(args: &[&str]) -> Result<(), Failure> {
    let (mut group, mut id, mut only_mode) = (None, None, None);
    for (name, value) in flags(args, &["--group", "--id", "--mode"])? {
        match name {
            "--group" => group = Some(value),
            "--id" => id = Some(value),
            _ => only_mode = Some(case_mode(value)?),
        }
    }
    let (mut changed, mut unchanged, mut skipped) = (0usize, 0usize, Vec::new());
    for case in load_cases()? {
        if group.is_some_and(|g| g != case.group) || id.is_some_and(|i| i != case.id) {
            continue;
        }
        for &mode in &case.file.modes {
            if only_mode.is_some_and(|m| m != mode)
                || case.expectation(mode).is_none_or(|e| e.markdown.is_none())
            {
                continue;
            }
            match fixture_runner::convert_case_with_result(&case, mode) {
                (Outcome::Markdown(markdown), result) => {
                    if fixture_runner::bless(&case, mode, &markdown).map_err(Failure::Failed)? {
                        println!("blessed {}::{}::{mode}", case.group, case.id);
                        changed += 1;
                    } else {
                        unchanged += 1;
                    }
                    if let Some(result) = result
                        && fixture_runner::bless_missing_result(&case, mode, &result)
                            .map_err(Failure::Failed)?
                    {
                        println!(
                            "wrote the expected result of {}::{}::{mode}",
                            case.group, case.id
                        );
                        changed += 1;
                    }
                }
                (other, _) => {
                    skipped.push(format!("{}::{}::{mode}: {other}", case.group, case.id));
                }
            }
        }
    }
    println!("{changed} expected file(s) rewritten, {unchanged} unchanged");
    if skipped.is_empty() {
        Ok(())
    } else {
        Err(Failure::Failed(format!(
            "not blessed:\n{}",
            skipped.join("\n")
        )))
    }
}

/// Records the CLI's help text, which a test of the CLI compares with `htm --help`.
fn bless_help(root: &Path) -> Result<(), Failure> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(cargo)
        .args([
            "run",
            "--locked",
            "--quiet",
            "-p",
            "html-to-markdown-converter",
            "--features",
            "cli",
        ])
        .args(["--bin", "htm", "--", "--help"])
        .current_dir(root)
        .output()
        .map_err(|err| Failure::Failed(format!("cannot run cargo: {err}")))?;
    if !output.status.success() {
        return Err(Failure::Failed(format!(
            "htm --help failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let help = String::from_utf8(output.stdout)
        .map_err(|err| Failure::Failed(format!("the help text is not UTF-8: {err}")))?
        .replace("htm.exe", "htm");
    let path = root.join("crates/core/tests/help.txt");
    if fs::read_to_string(&path).ok().as_deref() == Some(help.as_str()) {
        println!("the help text is unchanged");
    } else {
        fs::write(&path, help)
            .map_err(|err| Failure::Failed(format!("cannot write {}: {err}", path.display())))?;
        println!("rewrote {}", path.display());
    }
    Ok(())
}

fn convert_file(args: &[&str]) -> Result<(), Failure> {
    let (file, rest) = args
        .split_first()
        .ok_or_else(|| Failure::Usage("convert needs a FILE".into()))?;
    let json = rest.contains(&"--json");
    let rest: Vec<&str> = rest
        .iter()
        .copied()
        .filter(|arg| *arg != "--json")
        .collect();
    let mut mode = Mode::default();
    let mut options = serde_json::Map::new();
    for (name, value) in flags(&rest, &["--mode", "--url", "--http-status"])? {
        match name {
            "--mode" => {
                mode = match case_mode(value)? {
                    CaseMode::Full => Mode::Full,
                    CaseMode::Llm => Mode::Llm,
                }
            }
            "--http-status" => {
                let status: u16 = value.parse().map_err(|_| {
                    Failure::Usage(format!("--http-status {value} is not a number"))
                })?;
                options.insert("http_status".into(), status.into());
            }
            _ => {
                options.insert("url".into(), value.into());
            }
        }
    }
    let options: Options = serde_json::from_value(serde_json::Value::Object(options))
        .map_err(|err| Failure::Failed(format!("invalid option: {err}")))?;
    // Bytes, as the CLI reads them: the encoding is detected.
    let html =
        fs::read(file).map_err(|err| Failure::Failed(format!("cannot read {file}: {err}")))?;
    let conversion = html_to_markdown_converter::convert_bytes(&html, &options.with_mode(mode))
        .map_err(|err| Failure::Failed(format!("{}: {err}", err.code())))?;
    if json {
        let text = serde_json::to_string_pretty(&conversion)
            .map_err(|err| Failure::Failed(format!("cannot serialize the result: {err}")))?;
        println!("{text}");
    } else {
        print!("{conversion}");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    /// The committed schemas match the types; `cargo test` runs this in CI.
    #[test]
    fn committed_schemas_are_current() {
        if let Err(super::Failure::Failed(why) | super::Failure::Usage(why)) = super::schema(true) {
            panic!("{why}");
        }
    }
}
