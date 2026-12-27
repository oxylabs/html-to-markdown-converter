//! `THIRD-PARTY-NOTICES.md`: the licenses of the third-party code in the shipped programs and
//! packages, from cargo-about's findings for each package root.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::Failure;
use crate::supplements;

/// The roots whose dependencies ship. Between them, the Python and Node.js packages contain the
/// core, the Oxylabs client, the command and the MCP server; the C library, which the Go, .NET,
/// Ruby and PHP packages carry, contains the core and the Oxylabs client, and the Java package's
/// library contains the same code.
const ROOTS: [&str; 4] = [
    "bindings/python/Cargo.toml",
    "bindings/node/Cargo.toml",
    "crates/ffi/Cargo.toml",
    "crates/jni/Cargo.toml",
];

/// The files the notices are written to: the repository's, and the copies the packages carry.
pub(crate) const FILES: [&str; 8] = [
    "THIRD-PARTY-NOTICES.md",
    "bindings/python/THIRD-PARTY-NOTICES.md",
    "bindings/node/THIRD-PARTY-NOTICES.md",
    "bindings/go/THIRD-PARTY-NOTICES.md",
    "bindings/dotnet/THIRD-PARTY-NOTICES.md",
    "bindings/java/THIRD-PARTY-NOTICES.md",
    "bindings/ruby/THIRD-PARTY-NOTICES.md",
    "bindings/php/THIRD-PARTY-NOTICES.md",
];

/// Code that is not a dependency but follows the work of others.
const PORTS: &str = "## Ported work\n\n`llm` mode's main-content selection (its scoring, with the outline and constants, and the class-name word lists) is derived from Readability (<https://github.com/mozilla/readability>), licensed under the Apache License, Version 2.0, whose text is above. Readability's notice:\n\n```text\nReadability\nCopyright (c) 2010 Arc90 Inc\nCopyright (c) 2010-2026 Mozilla and Contributors\n```\n";

/// A member of a JSON object, or null.
fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap_or(&Value::Null)
}

/// One license text and the crates under it.
struct Licence {
    name: String,
    crates: BTreeSet<String>,
}

pub(crate) fn write(root: &Path) -> Result<(), Failure> {
    // Keyed by license id and text, so equal texts of different crates are listed once.
    let mut licences: BTreeMap<(String, String), Licence> = BTreeMap::new();
    for manifest in ROOTS {
        let output = Command::new("cargo")
            .args([
                "about", "generate", "--locked", "--fail", "--format", "json",
            ])
            .args(["--manifest-path", manifest])
            .current_dir(root)
            .output()
            .map_err(|err| Failure::Failed(format!("cannot run cargo about: {err}")))?;
        if !output.status.success() {
            return Err(Failure::Failed(format!(
                "cargo about failed for {manifest} (install it with `cargo install cargo-about --locked --features cli`):\n{}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        let found: Value = serde_json::from_slice(&output.stdout)
            .map_err(|err| Failure::Failed(format!("cargo about wrote no JSON: {err}")))?;
        for licence in field(&found, "licenses").as_array().into_iter().flatten() {
            let text = field(licence, "text")
                .as_str()
                .unwrap_or_default()
                .replace("\r\n", "\n");
            let text = text.trim_start_matches('\n').trim_end().to_owned();
            let id = field(licence, "id").as_str().unwrap_or_default().to_owned();
            let entry = licences.entry((id, text)).or_insert_with(|| Licence {
                name: field(licence, "name")
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                crates: BTreeSet::new(),
            });
            for user in field(licence, "used_by").as_array().into_iter().flatten() {
                let package = field(user, "crate");
                entry.crates.insert(format!(
                    "{} {}",
                    field(package, "name").as_str().unwrap_or_default(),
                    field(package, "version").as_str().unwrap_or_default()
                ));
            }
        }
    }
    let texts: String = licences
        .keys()
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let further = supplements::render(root, &ROOTS, &texts)?;
    let text = render(&licences, &further)?;
    for file in FILES {
        let path = root.join(file);
        fs::write(&path, &text)
            .map_err(|err| Failure::Failed(format!("cannot write {}: {err}", path.display())))?;
    }
    let crates: BTreeSet<&String> = licences.values().flat_map(|l| &l.crates).collect();
    println!(
        "wrote {} ({} crates, {} license texts)",
        FILES.join(", "),
        crates.len(),
        licences.len()
    );
    Ok(())
}

fn render(
    licences: &BTreeMap<(String, String), Licence>,
    further: &str,
) -> Result<String, Failure> {
    let mut by_id: BTreeMap<&str, BTreeSet<&String>> = BTreeMap::new();
    for ((id, _), licence) in licences {
        by_id.entry(id).or_default().extend(&licence.crates);
    }
    let mut out = String::from(
        "# Third-party notices\n\nThe converter's programs and packages contain the following third-party code, used under the licenses below. This file is generated by `cargo xtask notices`; do not edit it.\n\n| License | Crates |\n|---|---|\n",
    );
    for (id, crates) in &by_id {
        let _ = writeln!(out, "| {id} | {} |", crates.len());
    }
    for ((id, text), licence) in licences {
        if text.contains("```") {
            return Err(Failure::Failed(format!("a {id} text holds a code fence")));
        }
        let crates: Vec<&str> = licence.crates.iter().map(String::as_str).collect();
        // cargo-about's generic text, for crates whose licence file it could not read: their
        // real notices are among the supplements, or the notices are incomplete.
        if text.contains("<copyright holders>") {
            let uncovered: Vec<&str> = crates
                .iter()
                .copied()
                .filter(|name| !supplements::covers(name))
                .collect();
            if !uncovered.is_empty() {
                return Err(Failure::Failed(format!(
                    "no copyright notice found for {}: add it to xtask/src/supplements.rs",
                    uncovered.join(", ")
                )));
            }
            continue;
        }
        let _ = write!(
            out,
            "\n## {} ({id})\n\nUsed by: {}.\n\n```text\n{text}\n```\n",
            licence.name,
            crates.join(", ")
        );
    }
    out.push_str(further);
    out.push('\n');
    out.push_str(PORTS);
    Ok(out)
}
