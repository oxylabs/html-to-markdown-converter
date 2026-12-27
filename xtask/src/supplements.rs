//! Notices that cargo-about does not find in the crates' licence files: copyright notices kept
//! in other files of a crate or in the headers of single source files, and the code that comes
//! with the toolchain rather than a crate (the Rust standard library, LLVM's unwinder in the
//! Linux packages). The texts are read from the crates' sources when the notices are written;
//! each entry was checked by hand for the version in [`CHECKED`], and a test fails when a
//! version changes, so that the entry is checked again.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::Failure;

/// The crates, at the versions whose sources these supplements were checked against.
pub(crate) const CHECKED: [(&str, &str); 18] = [
    ("chardetng", "1.0.0"),
    ("chrono", "0.4.45"),
    ("futures-channel", "0.3.34"),
    ("jni-sys-macros", "0.4.1"),
    ("napi", "3.15.0"),
    ("napi-derive", "3.6.13"),
    ("napi-derive-backend", "6.1.6"),
    ("napi-sys", "3.4.1"),
    ("pyo3", "0.30.1"),
    ("ring", "0.17.14"),
    ("rmcp", "3.10.0"),
    ("rustls-webpki", "0.103.17"),
    ("siphasher", "1.0.4"),
    ("unicode-properties", "0.1.4"),
    ("windows-link", "0.2.1"),
    ("windows-sys", "0.61.2"),
    ("windows-targets", "0.52.6"),
    ("windows_x86_64_msvc", "0.52.6"),
];

/// Further crates whose licence file is the same as `windows-sys`'s.
const WINDOWS_ALSO: [(&str, &str); 3] = [
    ("windows-sys", "0.52.0"),
    ("windows_aarch64_msvc", "0.52.6"),
    // For a target the packages are not built for, but cargo-about lists it.
    ("windows_x86_64_gnu", "0.52.6"),
];

/// Whether `crate_version` ("name version") has its notice among the supplements.
pub(crate) fn covers(crate_version: &str) -> bool {
    CHECKED
        .iter()
        .chain(&WINDOWS_ALSO)
        .any(|(name, version)| crate_version == format!("{name} {version}"))
}

/// The Rust release whose standard library notices were checked: the one in
/// `rust-toolchain.toml`, which builds every package.
pub(crate) const RUST_RELEASE: &str = "1.99.1";

/// napi-rs's licence (<https://github.com/napi-rs/napi-rs/blob/main/LICENSE>): its crates ship
/// no licence file.
const NAPI_LICENCE: &str = "MIT License

Copyright (c) 2020-present LongYinan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

MIT License

Copyright (c) 2018 GitHub

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.";

/// The LLVM Project's exception to the Apache License 2.0, from its licence file.
const LLVM_EXCEPTION: &str = "---- LLVM Exceptions to the Apache 2.0 License ----

As an exception, if, as a result of your compiling your source code, portions
of this Software are embedded into an Object form of such source code, you
may redistribute such embedded portions in such Object form without complying
with the conditions of Sections 4(a), 4(b) and 4(d) of the License.

In addition, if you combine or link compiled forms of this Software with
software that is licensed under the GPLv2 (\"Combined Software\") and if a
court of competent jurisdiction determines that the patent provision (Section
3), the indemnity provision (Section 9) or other Section of the License
conflicts with the conditions of the GPLv2, you may retroactively and
prospectively choose to deem waived or otherwise exclude such Section(s) of
the License, but only in their entirety and only with respect to the Combined
Software.";

/// Directories of a crate whose files are not compiled into the packages.
const UNCOMPILED: [&str; 8] = [
    "tests",
    "test",
    "benches",
    "examples",
    "fuzz",
    "third-party",
    "third_party",
    "doc",
];

/// The supplements, rendered as Markdown sections; `licences` holds every licence text already
/// in the notices, so copyright lines that are there are not repeated.
pub(crate) fn render(root: &Path, manifests: &[&str], licences: &str) -> Result<String, Failure> {
    let toolchain = fs::read_to_string(root.join("rust-toolchain.toml")).unwrap_or_default();
    if !toolchain.contains(&format!("channel = \"{RUST_RELEASE}\"")) {
        return Err(Failure::Failed(format!(
            "rust-toolchain.toml no longer names Rust {RUST_RELEASE}: check the standard library's notices (COPYRIGHT-library.html of the new release) and update the supplements"
        )));
    }
    if !licences.contains("UNICODE LICENSE V3") {
        return Err(Failure::Failed(
            "the notices no longer hold the Unicode License v3 text, which the supplements refer to".into(),
        ));
    }
    let dirs = crate_dirs(root, manifests)?;
    let dir = |name: &str, version: &str| -> Result<&PathBuf, Failure> {
        dirs.get(&(name.to_owned(), version.to_owned())).ok_or_else(|| {
            Failure::Failed(format!(
                "{name} {version} is not in the dependency graph any more: check its notices and update the supplements"
            ))
        })
    };
    let mut out = String::from(
        "\n## Further notices\n\nCopyright and licence notices of code in the programs and packages that the licence files above do not hold: notices in other files of a crate or in single source files, and code that comes with the toolchain.\n",
    );

    let chrono = read(dir("chrono", "0.4.45")?, "LICENSE.txt")?;
    let mit = between_fences(&chrono, "~~~~").ok_or_else(|| missing("chrono", "its MIT text"))?;
    section(&mut out, "chrono 0.4.45 (MIT)", &mit);

    let windows = dedent(&read(dir("windows-sys", "0.61.2")?, "license-mit")?);
    let mut windows_crates = Vec::new();
    for (name, version) in CHECKED.iter().chain(&WINDOWS_ALSO) {
        if !name.starts_with("windows") {
            continue;
        }
        if dedent(&read(dir(name, version)?, "license-mit")?) != windows {
            return Err(Failure::Failed(format!(
                "{name} {version} has another licence text than windows-sys"
            )));
        }
        windows_crates.push(format!("{name} {version}"));
    }
    section(
        &mut out,
        &format!("{} (MIT)", windows_crates.join(", ")),
        &windows,
    );

    let napi: Vec<String> = CHECKED
        .iter()
        .filter(|(name, _)| name.starts_with("napi"))
        .map(|(name, version)| format!("{name} {version}"))
        .collect();
    for (name, version) in CHECKED.iter().filter(|(name, _)| name.starts_with("napi")) {
        dir(name, version)?;
    }
    section(
        &mut out,
        &format!(
            "{} (MIT; the licence of their repository, napi-rs)",
            napi.join(", ")
        ),
        NAPI_LICENCE,
    );

    // jni-sys-macros ships no licence file; its repository's MIT text is the one jni-sys ships.
    dir("jni-sys-macros", "0.4.1")?;
    let jni = read(dir("jni-sys", "0.4.1")?, "LICENSE-MIT")?;
    section(
        &mut out,
        "jni-sys-macros 0.4.1 (MIT; the licence of its repository, jni-sys, the same as jni-sys 0.4.1's)",
        jni.trim(),
    );

    let siphasher = read(dir("siphasher", "1.0.4")?, "COPYING")?;
    section(
        &mut out,
        "siphasher 1.0.4 (its COPYING file)",
        siphasher.trim(),
    );

    let rmcp = read(dir("rmcp", "3.10.0")?, "LICENSE")?;
    let transition = rmcp
        .split("\n\n")
        .find(|paragraph| paragraph.starts_with("Contributions for which relicensing consent"))
        .ok_or_else(|| missing("rmcp", "its relicensing paragraph"))?;
    let rmcp_mit = rmcp
        .split("\n---\n")
        .map(str::trim)
        .find(|part| part.starts_with("MIT License"))
        .ok_or_else(|| missing("rmcp", "its MIT section"))?;
    section(
        &mut out,
        "rmcp 3.10.0 (Apache-2.0 for relicensed code, whose text is above; MIT for the rest)",
        &format!("{}\n\n{rmcp_mit}", transition.trim()),
    );

    for (name, version, licence) in [
        ("ring", "0.17.14", "LICENSE-other-bits"),
        ("rustls-webpki", "0.103.17", "LICENSE"),
    ] {
        let crate_dir = dir(name, version)?;
        let lines = isc_copyrights(crate_dir, licences)?;
        if lines.is_empty() {
            continue;
        }
        let terms = read(crate_dir, licence)?;
        let permission = isc_permission(&terms).ok_or_else(|| missing(name, "its ISC terms"))?;
        let holders: Vec<&str> = lines.iter().map(String::as_str).collect();
        section(
            &mut out,
            &format!("{name} {version} (ISC: notices of single source files)"),
            &format!("{}\n\n{permission}", holders.join("\n")),
        );
    }

    let queue = read(dir("futures-channel", "0.3.34")?, "src/mpsc/queue.rs")?;
    let bsd = block_comment(&queue)
        .ok_or_else(|| missing("futures-channel", "the header of src/mpsc/queue.rs"))?;
    section(
        &mut out,
        "futures-channel 0.3.34 (BSD-2-Clause: src/mpsc/queue.rs)",
        &bsd,
    );

    // Two data files of chardetng are dedicated to the public domain instead of being under the
    // crate's licences.
    let mut dedication = None;
    for file in ["src/data.rs", "src/tld.rs"] {
        let header = block_comment(&read(dir("chardetng", "1.0.0")?, file)?)
            .filter(|text| text.contains("https://creativecommons.org/publicdomain/zero/1.0/"))
            .ok_or_else(|| missing("chardetng", &format!("the CC0 dedication of {file}")))?;
        if dedication.as_ref().is_some_and(|first| *first != header) {
            return Err(missing(
                "chardetng",
                "the same dedication in src/data.rs and src/tld.rs",
            ));
        }
        dedication = Some(header);
    }
    section(
        &mut out,
        "chardetng 1.0.0 (CC0-1.0: src/data.rs, src/tld.rs)",
        &dedication.unwrap_or_default(),
    );

    let buffer = read(dir("pyo3", "0.30.1")?, "src/buffer.rs")?;
    let pyo3 = line_comment_from(&buffer, "// Copyright")
        .ok_or_else(|| missing("pyo3", "the header of src/buffer.rs"))?;
    section(&mut out, "pyo3 0.30.1 (MIT: src/buffer.rs)", &pyo3);

    dir("unicode-properties", "0.1.4")?;
    section(
        &mut out,
        &format!("The Rust standard library (Rust {RUST_RELEASE})"),
        &format!(
            "Compiled into every program and package. The Rust Standard Library is dual-licensed\nunder Apache 2.0 and MIT terms (texts above).\nCopyright: The Rust Project Developers (see https://thanks.rust-lang.org)\n\nIts Unicode tables (library/core/src/unicode) are under the Unicode License v3\n(text above). Copyright: 1991-2024 Unicode, Inc\n\nThe full notices of this release: COPYRIGHT-library.html of the Rust {RUST_RELEASE} toolchain."
        ),
    );
    section(
        &mut out,
        "Unicode data in unicode-properties 0.1.4",
        "Its tables are generated from the Unicode Character Database, under the Unicode\nLicense v3 (text above).",
    );
    section(
        &mut out,
        "Microsoft's C runtime start-up code (the Windows packages)",
        "Microsoft's linker adds the start-up code of the C runtime (msvcrt.lib) to every Windows\nprogram it builds. The rest of the runtime is not part of the packages: it is loaded from\nthe system (VCRUNTIME140.dll, from Microsoft's Visual C++ Redistributable; the Universal C\nRuntime, part of Windows). The start-up code is Microsoft's, under the Microsoft Software\nLicense Terms of the Visual Studio that builds the packages: Visual Studio Enterprise 2026 on\nGitHub's Windows runners (December 2026).",
    );
    section(
        &mut out,
        "LLVM's libunwind and compiler-rt",
        &format!(
            "The Linux packages are built with zig, which links LLVM's libunwind into them, and the\nRust standard library holds parts of LLVM's compiler-rt on some systems (such as Arm64\nLinux). The LLVM Project is under the Apache License v2.0 with LLVM Exceptions (Apache\nLicense text above):\n\n{LLVM_EXCEPTION}"
        ),
    );
    Ok(out)
}

/// The source directory of every package in the dependency graphs of `manifests`.
fn crate_dirs(
    root: &Path,
    manifests: &[&str],
) -> Result<BTreeMap<(String, String), PathBuf>, Failure> {
    let mut dirs = BTreeMap::new();
    for manifest in manifests {
        let output = Command::new("cargo")
            .args([
                "metadata",
                "--locked",
                "--format-version",
                "1",
                "--manifest-path",
                manifest,
            ])
            .current_dir(root)
            .output()
            .map_err(|err| Failure::Failed(format!("cannot run cargo metadata: {err}")))?;
        if !output.status.success() {
            return Err(Failure::Failed(format!(
                "cargo metadata failed for {manifest}:\n{}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        let found: Value = serde_json::from_slice(&output.stdout)
            .map_err(|err| Failure::Failed(format!("cargo metadata wrote no JSON: {err}")))?;
        for package in found
            .get("packages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let text = |key: &str| {
                package
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            if let Some(parent) = Path::new(&text("manifest_path")).parent() {
                dirs.insert((text("name"), text("version")), parent.to_path_buf());
            }
        }
    }
    Ok(dirs)
}

fn read(dir: &Path, file: &str) -> Result<String, Failure> {
    fs::read_to_string(dir.join(file))
        .map(|text| text.replace("\r\n", "\n"))
        .map_err(|err| Failure::Failed(format!("cannot read {}: {err}", dir.join(file).display())))
}

fn missing(name: &str, what: &str) -> Failure {
    Failure::Failed(format!(
        "{name}: {what} was not found; check its notices again"
    ))
}

fn section(out: &mut String, title: &str, text: &str) {
    let _ = write!(out, "\n### {title}\n\n```text\n{}\n```\n", text.trim_end());
}

/// The text between the first two lines that are exactly `fence`.
fn between_fences(text: &str, fence: &str) -> Option<String> {
    let separator = format!("\n{fence}\n");
    let mut parts = text.split(&separator);
    parts.next()?;
    let inside = parts.next()?;
    parts.next()?;
    Some(inside.trim().to_owned())
}

/// The text without the indentation all its non-empty lines share.
fn dedent(text: &str) -> String {
    let indent = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    text.lines()
        .map(|line| line.get(indent..).unwrap_or("").trim_end())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// The copyright lines of the crate's compiled ISC-licensed files that `licences` lacks.
fn isc_copyrights(dir: &Path, licences: &str) -> Result<BTreeSet<String>, Failure> {
    let known = squash(licences);
    let mut lines = BTreeSet::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        let entries = fs::read_dir(&next)
            .map_err(|err| Failure::Failed(format!("cannot list {}: {err}", next.display())))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !UNCOMPILED.contains(&name.as_str()) && !name.starts_with('.') {
                    pending.push(path);
                }
                continue;
            }
            let compiled = [".rs", ".c", ".h", ".S", ".inl", ".pl"]
                .iter()
                .any(|end| name.ends_with(end));
            if !compiled || name.ends_with("_test.c") || name == "build.rs" {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let head: String = text.chars().take(4000).collect();
            if !head.contains("Permission to use, copy, modify, and/or distribute") {
                continue;
            }
            for line in head.lines() {
                let line = line
                    .trim_start_matches(|c: char| c.is_whitespace() || "/*#".contains(c))
                    .trim();
                if (line.starts_with("Copyright") || line.starts_with("Portions Copyright"))
                    && !known.contains(&squash(line))
                {
                    lines.insert(line.to_owned());
                }
            }
        }
    }
    Ok(lines)
}

/// ISC terms: from "Permission to use" to the end of the disclaimer.
fn isc_permission(text: &str) -> Option<String> {
    let start = text.find("Permission to use")?;
    let rest = text.get(start..)?;
    let end = rest.find("SOFTWARE.").map(|at| at + "SOFTWARE.".len())?;
    Some(rest.get(..end)?.trim().to_owned())
}

/// The first `/* ... */` comment, without its markers.
fn block_comment(text: &str) -> Option<String> {
    let start = text.find("/*")?;
    let end = text.get(start..)?.find("*/")? + start;
    let inside = text.get(start + 2..end)?;
    let lines: Vec<&str> = inside
        .lines()
        .map(|line| {
            let line = line.trim_start();
            line.strip_prefix("* ")
                .or_else(|| line.strip_prefix('*'))
                .unwrap_or(line)
                .trim_end()
        })
        .collect();
    Some(lines.join("\n").trim().to_owned())
}

/// The run of `//` comment lines that starts at the first line beginning with `start`.
fn line_comment_from(text: &str, start: &str) -> Option<String> {
    let mut lines = text.lines().skip_while(|line| !line.starts_with(start));
    let first = lines.next()?;
    let mut out = vec![first.trim_start_matches("//").trim()];
    for line in lines {
        let Some(rest) = line.strip_prefix("//") else {
            break;
        };
        out.push(rest.strip_prefix(' ').unwrap_or(rest).trim_end());
    }
    Some(out.join("\n").trim().to_owned())
}

/// Text with all white space removed, for comparing notices across line breaks.
fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checked_versions_are_the_locked_ones() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let lock = fs::read_to_string(root.join("Cargo.lock")).unwrap_or_default();
        for (name, version) in CHECKED.iter().chain(&WINDOWS_ALSO) {
            let entry = format!("name = \"{name}\"\nversion = \"{version}\"\n");
            assert!(
                lock.contains(&entry),
                "{name} {version} is not in Cargo.lock: check its notices again (xtask/src/supplements.rs)"
            );
        }
        let toolchain = fs::read_to_string(root.join("rust-toolchain.toml")).unwrap_or_default();
        assert!(
            toolchain.contains(&format!("channel = \"{RUST_RELEASE}\"")),
            "the Rust release changed: check the standard library's notices (xtask/src/supplements.rs)"
        );
    }

    #[test]
    fn the_notices_hold_the_public_domain_dedication_of_chardetng() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let notices = fs::read_to_string(root.join("THIRD-PARTY-NOTICES.md")).unwrap_or_default();
        assert!(
            notices.contains("### chardetng 1.0.0 (CC0-1.0: src/data.rs, src/tld.rs)\n"),
            "THIRD-PARTY-NOTICES.md does not name chardetng's public-domain files: run `cargo xtask notices`"
        );
        assert!(
            notices.contains("https://creativecommons.org/publicdomain/zero/1.0/"),
            "THIRD-PARTY-NOTICES.md does not hold chardetng's dedication: run `cargo xtask notices`"
        );
        // unicode-segmentation runs only while compiling (in napi-derive), so its Unicode data
        // does not ship.
        assert!(
            notices.contains("### Unicode data in unicode-properties 0.1.4\n"),
            "THIRD-PARTY-NOTICES.md names Unicode data of a crate that does not ship"
        );
    }

    #[test]
    fn texts_are_taken_apart_as_written() {
        assert_eq!(
            between_fences("a\n~~~~\nb\nc\n~~~~\nd", "~~~~").as_deref(),
            Some("b\nc")
        );
        assert_eq!(dedent("    a\n      b\n\n    c\n"), "a\n  b\n\nc");
        assert_eq!(block_comment("/* x\n * y\n */\nz").as_deref(), Some("x\ny"));
        assert_eq!(
            line_comment_from("#![x]\n// Copyright A\n//\n// B\nfn", "// Copyright").as_deref(),
            Some("Copyright A\n\nB")
        );
        assert_eq!(
            isc_permission("Copyright X.\n\nPermission to use this.\nTHE SOFTWARE.\nMore")
                .as_deref(),
            Some("Permission to use this.\nTHE SOFTWARE.")
        );
    }
}
