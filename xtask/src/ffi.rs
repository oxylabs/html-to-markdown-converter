//! `cargo xtask ffi`: builds the C library (`--profile dist`), checks what it exports and links,
//! compiles the header as C++17, and runs the C smoke test linked dynamically and statically,
//! under the sanitizers where the compiler has them. `cargo xtask ffi exports DIR` checks the
//! exports of a library built elsewhere, such as a cross build in `target/TRIPLE/dist`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Failure;

pub(crate) fn run(root: &Path, args: &[&str]) -> Result<(), Failure> {
    match args {
        [] => all(root),
        ["exports", dir] => exports(root, Path::new(dir)),
        _ => Err(Failure::Usage("unknown ffi command".into())),
    }
}

fn all(root: &Path) -> Result<(), Failure> {
    let ffi = root.join("crates/ffi");
    // `--print native-static-libs` names what a program must link along with the static
    // library; cargo replays the note when the build is fresh. Without colours, which
    // CARGO_TERM_COLOR=always (as in CI) would put into the names.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let build = Command::new(cargo)
        .args(["rustc", "--locked", "--color", "never", "--profile", "dist"])
        .args(["-p", "html-to-markdown-converter-ffi", "--lib"])
        .args(["--", "--print", "native-static-libs"])
        .current_dir(root)
        .output()
        .map_err(|err| Failure::Failed(format!("cannot run cargo: {err}")))?;
    let log = String::from_utf8_lossy(&build.stderr);
    if !build.status.success() {
        return Err(Failure::Failed(format!("the build failed:\n{log}")));
    }
    let native: Vec<String> = log
        .lines()
        .find_map(|line| line.split_once("native-static-libs: "))
        .map(|(_, libs)| libs.split_whitespace().map(str::to_owned).collect())
        .ok_or_else(|| Failure::Failed("cargo did not print native-static-libs".into()))?;
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let lib = target.join("dist");
    exports(root, &lib)?;

    let work = std::env::temp_dir().join(format!("htm-ffi-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&work)
        .map_err(|err| Failure::Failed(format!("cannot create {}: {err}", work.display())))?;
    // The smoke test reads the environment's key: no `.env` file may be found from its directory.
    if let Some(found) = work
        .ancestors()
        .map(|dir| dir.join(".env"))
        .find(|env| env.exists())
    {
        return Err(Failure::Failed(format!(
            "{} exists; run elsewhere",
            found.display()
        )));
    }
    let include = ffi.join("include");
    let smoke = ffi.join("tests/smoke.c");
    let header_cpp = work.join("header.cpp");
    std::fs::write(
        &header_cpp,
        "#include \"htm.h\"\nstatic_assert(sizeof(htm_view) == 312, \"\");\nint main() { return htm_abi_version() == 2 && htm_result_view(nullptr) == nullptr ? 0 : 1; }\n",
    )
    .map_err(|err| Failure::Failed(format!("cannot write {}: {err}", header_cpp.display())))?;
    let programs = compile(&work, &include, &smoke, &header_cpp, &lib, &native)?;
    for program in programs {
        let status = Command::new(&program)
            .current_dir(&work)
            .env_remove("OXYLABS_WEB_API_KEY")
            .env_remove("HTM_OXYLABS_RATE_LIMIT")
            .env_remove("HTM_OXYLABS_TIMEOUT_SECS")
            // Even a key found by mistake could reach nothing: a closed port of this computer.
            .env("OXYLABS_BASE_URL", "http://127.0.0.1:9")
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .status()
            .map_err(|err| Failure::Failed(format!("cannot run {}: {err}", program.display())))?;
        if !status.success() {
            return Err(Failure::Failed(format!(
                "{} failed: {status}",
                program.display()
            )));
        }
    }
    println!("the C library, its header and the smoke test pass");
    Ok(())
}

/// Runs `command`; its standard output, or a failure with its error output.
fn output(command: &mut Command) -> Result<String, Failure> {
    let shown = format!("{command:?}");
    let output = command
        .output()
        .map_err(|err| Failure::Failed(format!("cannot run {shown}: {err}")))?;
    if !output.status.success() {
        return Err(Failure::Failed(format!(
            "{shown} failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The smoke test, linked dynamically and statically; the header compiled as C++17.
#[cfg(not(windows))]
fn compile(
    work: &Path,
    include: &Path,
    smoke: &Path,
    header_cpp: &Path,
    lib: &Path,
    native: &[String],
) -> Result<Vec<PathBuf>, Failure> {
    let strict = ["-Wall", "-Wextra", "-Werror", "-pedantic"];
    let checks = [
        "-g",
        "-fno-omit-frame-pointer",
        "-fsanitize=address,undefined",
    ];
    let cc = |out: &Path| {
        let mut command = Command::new(std::env::var_os("CC").unwrap_or_else(|| "cc".into()));
        command
            .arg("-std=c99")
            .args(strict)
            .args(checks)
            .arg("-I")
            .arg(include)
            .arg(smoke);
        command.arg("-o").arg(out);
        command
    };
    let dynamic = work.join("smoke-dynamic");
    output(
        cc(&dynamic)
            .arg("-L")
            .arg(lib)
            .arg("-lhtm")
            .arg(format!("-Wl,-rpath,{}", lib.display()))
            .arg("-lpthread"),
    )?;
    let fixed = work.join("smoke-static");
    output(
        cc(&fixed)
            .arg(lib.join("libhtm.a"))
            .args(native)
            .arg("-lpthread"),
    )?;
    output(
        Command::new(std::env::var_os("CXX").unwrap_or_else(|| "c++".into()))
            .arg("-std=c++17")
            .args(strict)
            .arg("-fsyntax-only")
            .arg("-I")
            .arg(include)
            .arg(header_cpp),
    )?;
    Ok(vec![dynamic, fixed])
}

/// The same with MSVC, from a developer command prompt (`cl` on the path).
#[cfg(windows)]
fn compile(
    work: &Path,
    include: &Path,
    smoke: &Path,
    header_cpp: &Path,
    lib: &Path,
    native: &[String],
) -> Result<Vec<PathBuf>, Failure> {
    let cl = |out: &Path| {
        let mut command = Command::new("cl");
        // AddressSanitizer only: MSVC has no UndefinedBehaviorSanitizer.
        command.args([
            "/nologo",
            "/std:c11",
            "/W4",
            "/WX",
            "/MD",
            "/Zi",
            "/fsanitize=address",
        ]);
        command
            .arg("/I")
            .arg(include)
            .arg(smoke)
            .arg(format!("/Fe:{}", out.display()));
        command
            .arg(format!("/Fo:{}\\", work.display()))
            .arg(format!("/Fd:{}\\", work.display()));
        command
    };
    let dynamic = work.join("smoke-dynamic.exe");
    output(cl(&dynamic).arg("/link").arg(lib.join("htm.dll.lib")))?;
    std::fs::copy(lib.join("htm.dll"), work.join("htm.dll"))
        .map_err(|err| Failure::Failed(format!("cannot copy htm.dll: {err}")))?;
    let fixed = work.join("smoke-static.exe");
    output(
        cl(&fixed)
            .arg("/link")
            .arg(lib.join("htm.lib"))
            .args(native),
    )?;
    output(
        Command::new("cl")
            .args([
                "/nologo",
                "/std:c++17",
                "/W4",
                "/WX",
                "/Zs",
                "/TP",
                "/permissive-",
            ])
            .arg("/I")
            .arg(include)
            .arg(header_cpp),
    )?;
    Ok(vec![dynamic, fixed])
}

/// The functions `include/htm.h` declares.
fn header_names(root: &Path) -> Result<BTreeSet<String>, Failure> {
    let path = root.join("crates/ffi/include/htm.h");
    let header = std::fs::read_to_string(&path)
        .map_err(|err| Failure::Failed(format!("cannot read {}: {err}", path.display())))?;
    let mut code = String::new();
    let mut rest = header.as_str();
    while let Some((before, after)) = rest.split_once("/*") {
        code.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, after)| after);
    }
    code.push_str(rest);
    // Each name right before a "(": the last piece follows the last "(" and names nothing.
    let mut pieces: Vec<&str> = code.split('(').collect();
    pieces.pop();
    Ok(pieces
        .into_iter()
        .filter_map(|before| {
            before
                .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
        })
        .filter(|name| name.starts_with("htm_"))
        .map(str::to_owned)
        .collect())
}

/// Checks the library in `dir`: it exports exactly the header's functions, is found by its
/// file name, and links only the system's libraries.
fn exports(root: &Path, dir: &Path) -> Result<(), Failure> {
    let expected = header_names(root)?;
    let wrong = |what: String| Failure::Failed(format!("{}: {what}", dir.display()));
    let (path, exported) = if dir.join("libhtm.dylib").exists() {
        let path = dir.join("libhtm.dylib");
        let names = output(Command::new("nm").arg("-gU").arg(&path))?;
        let install = output(Command::new("otool").arg("-D").arg(&path))?;
        if install.lines().nth(1) != Some("@rpath/libhtm.dylib") {
            return Err(wrong(format!(
                "install name is not @rpath/libhtm.dylib:\n{install}"
            )));
        }
        let linked = output(Command::new("otool").arg("-L").arg(&path))?;
        let foreign: Vec<&str> = linked
            .lines()
            .skip(1)
            .filter_map(|line| line.split_whitespace().next())
            .filter(|lib| *lib != "@rpath/libhtm.dylib")
            .filter(|lib| !lib.starts_with("/usr/lib/") && !lib.starts_with("/System/Library/"))
            .collect();
        if !foreign.is_empty() {
            return Err(wrong(format!(
                "links libraries outside the system: {foreign:?}"
            )));
        }
        let names = names
            .lines()
            .filter_map(|line| line.split_whitespace().last());
        (
            path,
            names
                .map(|name| name.trim_start_matches('_').to_owned())
                .collect(),
        )
    } else if dir.join("libhtm.so").exists() {
        let path = dir.join("libhtm.so");
        let names = output(Command::new("nm").args(["-D", "--defined-only"]).arg(&path))?;
        let dynamic = output(Command::new("objdump").arg("-p").arg(&path))?;
        let field = |name: &str| -> Vec<String> {
            dynamic
                .lines()
                .filter_map(|line| line.trim().strip_prefix(name))
                .map(|value| value.trim().to_owned())
                .collect()
        };
        if field("SONAME") != ["libhtm.so"] {
            return Err(wrong(format!(
                "soname is not libhtm.so: {:?}",
                field("SONAME")
            )));
        }
        // DF_1_NODELETE (0x8): never unloaded (crates/ffi/build.rs).
        let nodelete = field("FLAGS_1").iter().any(|flags| {
            u64::from_str_radix(flags.trim_start_matches("0x"), 16)
                .is_ok_and(|flags| flags & 0x8 != 0)
        });
        if !nodelete {
            return Err(wrong(format!(
                "is not marked to stay loaded (-z nodelete): FLAGS_1 {:?}",
                field("FLAGS_1")
            )));
        }
        let system = [
            "libc.",
            "libm.",
            "libdl.",
            "libpthread.",
            "librt.",
            "libgcc_s.",
            "ld-",
        ];
        let foreign: Vec<String> = field("NEEDED")
            .into_iter()
            .filter(|lib| !system.iter().any(|prefix| lib.starts_with(prefix)))
            .collect();
        if !foreign.is_empty() {
            return Err(wrong(format!(
                "needs libraries outside the system: {foreign:?}"
            )));
        }
        let names = names
            .lines()
            .filter_map(|line| line.split_whitespace().last());
        (path, names.map(str::to_owned).collect())
    } else if dir.join("htm.dll").exists() {
        let path = dir.join("htm.dll");
        let table = output(Command::new("dumpbin").arg("/exports").arg(&path))?;
        let names = dumpbin_exports(&table);
        if names.is_empty() {
            return Err(wrong(format!(
                "no exports found in dumpbin's output:\n{table}"
            )));
        }
        (path, names.into_iter().collect())
    } else {
        return Err(wrong("no libhtm.dylib, libhtm.so or htm.dll".into()));
    };
    let exported: BTreeSet<String> = exported;
    if exported != expected {
        return Err(Failure::Failed(format!(
            "{} exports {exported:?}, but htm.h declares {expected:?}",
            path.display()
        )));
    }
    println!(
        "{} exports the {} functions of htm.h",
        path.display(),
        expected.len()
    );
    Ok(())
}

/// The exported names in `dumpbin /exports` output: in the rows after the "ordinal hint RVA
/// name" heading, the word after a decimal ordinal and a hexadecimal hint and RVA. A row may end
/// in "= symbol" (when the PDB is beside the DLL); the summary's rows have two words.
fn dumpbin_exports(table: &str) -> Vec<String> {
    let hex = |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_hexdigit());
    table
        .lines()
        .skip_while(|line| !line.contains("ordinal hint"))
        .skip(1)
        .filter_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                [ordinal, hint, rva, name, ..]
                    if ordinal.chars().all(|c| c.is_ascii_digit()) && hex(hint) && hex(rva) =>
                {
                    Some((*name).to_owned())
                }
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::dumpbin_exports;

    const HEAD: &str = "Dump of file htm.dll\n\nFile Type: DLL\n\n  Section contains the following exports for htm.dll\n\n    00000000 characteristics\n          10 number of functions\n\n    ordinal hint RVA      name\n\n";
    const TAIL: &str = "\n  Summary\n\n        1000 .data\n        2000 .pdata\n";

    #[test]
    fn dumpbin_rows_with_and_without_symbol_names() {
        // With the PDB beside the DLL, dumpbin adds "= symbol" to each row.
        for rows in [
            "          1    0 00001000 htm_abi_version\n          2    1 00001010 htm_convert\n",
            "          1    0 00001000 htm_abi_version = htm_abi_version\n          2    1 00001010 htm_convert = htm_convert\n",
        ] {
            let table = format!("{HEAD}{rows}{TAIL}");
            assert_eq!(dumpbin_exports(&table), ["htm_abi_version", "htm_convert"]);
        }
    }
}
