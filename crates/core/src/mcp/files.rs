//! The files the tools read and write: only inside the allowed directories, after symbolic links
//! are resolved.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::mcp::ALLOWED_DIRS_VARIABLE;
use crate::mcp::workspace::{self, Dirs};

/// The second half of a refusal: where files may be, and how the user allows another
/// directory.
fn where_files_may_be(allowed: &[PathBuf]) -> String {
    let how = format!(
        "the user can allow another directory in {ALLOWED_DIRS_VARIABLE} in this server's MCP configuration"
    );
    if allowed.is_empty() {
        return format!("no directory is allowed yet; {how}");
    }
    let dirs: Vec<String> = allowed
        .iter()
        .map(|dir| dir.display().to_string())
        .collect();
    format!("the allowed directories are {}; {how}", dirs.join(", "))
}

/// Reads at most `limit + 1` bytes of the file at `path`, so the core can report a file that
/// is too large. Inside the allowed directories, a missing file and a directory are told
/// apart; outside them, a missing path and an existing one get the same message, so it tells
/// nothing about files there. A `.env` file, or `key_file` (where the server's own key is) by
/// any name, is never read: they hold secrets.
pub(crate) fn read(
    dirs: &Dirs,
    path: &str,
    limit: u64,
    key_file: Option<&Path>,
) -> Result<Vec<u8>, String> {
    if path.trim().is_empty() {
        return Err("path is empty; give the path of an HTML file".into());
    }
    let given = workspace::resolve(path, dirs.base.as_deref())?;
    // A URL given by mistake may hold a password: it is named as a message shows a URL.
    let path = crate::urls::shown(path);
    let refused = || {
        format!(
            "{path} is not a readable file inside the allowed directories: {}",
            where_files_may_be(&dirs.allowed)
        )
    };
    let inside = |path: &Path| dirs.allowed.iter().any(|dir| path.starts_with(dir));
    let Ok(resolved) = std::fs::canonicalize(&given) else {
        // Missing: said so only when the nearest directory that exists is an allowed one.
        let parent_inside = given
            .ancestors()
            .skip(1)
            .find(|dir| dir.is_dir())
            .and_then(|dir| std::fs::canonicalize(dir).ok())
            .is_some_and(|dir| inside(&dir));
        return Err(if parent_inside {
            format!("{path} does not exist; check the name and the folder")
        } else {
            refused()
        });
    };
    if !inside(&resolved) {
        return Err(refused());
    }
    if resolved.is_dir() {
        return Err(format!(
            "{path} is a directory, not a file; give the path of an HTML file in it"
        ));
    }
    let secret =
        || format!("{path} is a .env file, which holds secrets; this server never reads one");
    if is_env_file(&resolved) {
        return Err(secret());
    }
    let file = open_without_waiting(&resolved).map_err(|_| refused())?;
    let Ok(metadata) = file.metadata() else {
        return Err(refused());
    };
    if !metadata.is_file() {
        return Err(refused());
    }
    if key_file.is_some_and(|key_file| is_same_file(&resolved, &metadata, key_file)) {
        return Err(secret());
    }
    // Told with the file's own size: the tools take no limit to raise.
    if metadata.len() > limit {
        return Err(format!(
            "input_too_large: {path} is {} bytes, more than the {limit} this server converts; the htm command converts larger files with --max-input-bytes",
            metadata.len()
        ));
    }
    // Room for the whole file at once, so the buffer does not grow to twice the input.
    let room = metadata.len().min(limit.saturating_add(1));
    let mut bytes = Vec::with_capacity(usize::try_from(room).unwrap_or(0).saturating_add(1));
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read {path}: {error}"))?;
    Ok(bytes)
}

/// Whether the file is named `.env` or `.env.` and more, as `.env.local`: where tools keep
/// secrets. The name is compared [folded], as `.ENV` is the file a tool opens as
/// `.env` on a case-insensitive file system.
fn is_env_file(path: &Path) -> bool {
    path.file_name()
        .map(|name| folded(&name.to_string_lossy()))
        .is_some_and(|name| name == ".env" || name.starts_with(".env."))
}

/// Whether the file at `path`, with `metadata`, is `other`: the same path once links are
/// resolved, or, on Unix, the same file under another name (a hard link: the same device and
/// inode).
fn is_same_file(path: &Path, metadata: &std::fs::Metadata, other: &Path) -> bool {
    let Ok(other_path) = std::fs::canonicalize(other) else {
        return false;
    };
    if other_path == path {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(other) = std::fs::metadata(&other_path) {
            return other.dev() == metadata.dev() && other.ino() == metadata.ino();
        }
    }
    let _ = metadata;
    false
}

/// Opens a file for reading without waiting: on Unix, opening a named pipe waits for a program
/// to write to it, which would stop the server, so the file is opened with `O_NONBLOCK`.
/// Reading a regular file is not changed.
fn open_without_waiting(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    options.open(path)
}

/// The starts of names of files that coding agents read as instructions (`CLAUDE.md`,
/// `CLAUDE.local.md`, `AGENTS.md`, `AGENTS.override.md`, `AGENT.md`, `GEMINI.md`...), compared
/// [folded]: never written, as page text there would become instructions to the next
/// agent in the folder.
const INSTRUCTION_PREFIXES: [&str; 4] = ["claude.", "agents.", "agent.", "gemini."];

/// Other names of instruction files, compared folded.
const INSTRUCTION_FILES: [&str; 2] = ["skill.md", "copilot-instructions.md"];

/// `name` folded for comparison: in lower case, with the characters that fold or upper-case to
/// ASCII letters (the long s, the dotless i, the Kelvin sign and the ligatures) written as those
/// letters. `AGENT\u{17f}.md` opens `AGENTS.md` on macOS (case-insensitive APFS). In Unicode the
/// long s and the dotless i upper-case to `S` and `I`, so they are folded too.
fn folded(name: &str) -> String {
    let mut folded = String::with_capacity(name.len());
    for ch in name.chars() {
        match ch {
            '\u{17f}' => folded.push('s'),
            '\u{131}' => folded.push('i'),
            '\u{df}' | '\u{1e9e}' => folded.push_str("ss"),
            '\u{fb00}' => folded.push_str("ff"),
            '\u{fb01}' => folded.push_str("fi"),
            '\u{fb02}' => folded.push_str("fl"),
            '\u{fb03}' => folded.push_str("ffi"),
            '\u{fb04}' => folded.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => folded.push_str("st"),
            // The Kelvin sign's lower case is `k`.
            _ => folded.extend(ch.to_lowercase()),
        }
    }
    folded
}

/// Why `path`, below the allowed directory `dir`, is never written: it lies in a folder whose
/// name starts with a dot (where coding agents keep instructions, skills and rules, and other
/// tools their settings), or it names an instruction file. Folders in `dir`'s own path do not
/// count.
fn never_written(path: &Path, dir: &Path) -> Option<&'static str> {
    let below = path.strip_prefix(dir).unwrap_or(path);
    let in_dot_folder = below.parent().into_iter().flat_map(Path::components).any(
        |part| matches!(part, Component::Normal(part) if part.as_encoded_bytes().starts_with(b".")),
    );
    if in_dot_folder {
        return Some(
            "is inside a folder whose name starts with a dot, where coding agents keep instructions and other tools their settings",
        );
    }
    let name = folded(&below.file_name()?.to_string_lossy());
    let instructions = INSTRUCTION_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || INSTRUCTION_FILES.contains(&name.as_str());
    instructions.then_some("names a file that coding agents read as instructions")
}

/// Whether a file can be made in the directory `dir`: one is made there and removed at once.
/// Checked before a page is fetched, so a folder that cannot take the output costs no request.
pub(crate) fn can_create_in(dir: &Path) -> std::io::Result<()> {
    static CHECKS: AtomicU64 = AtomicU64::new(0);
    let check = CHECKS.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(".htm-check.{}.{check}", std::process::id()));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        // Left by an earlier process that had the same number: the folder takes files.
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// The extensions a written Markdown file may have.
const MARKDOWN_EXTENSIONS: [&str; 2] = ["md", "markdown"];

/// Whether `path` ends in one of the Markdown extensions, in any case.
fn markdown_name(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            MARKDOWN_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
}

/// Whether `name` is longer than a file or folder name may be: 255 bytes on Unix systems, 255
/// UTF-16 units on Windows.
fn too_long(name: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        name.encode_wide().count() > 255
    }
    #[cfg(not(windows))]
    {
        name.as_encoded_bytes().len() > 255
    }
}

/// A file checked for writing: inside the allowed directories, named as Markdown, not a
/// symbolic link, and new unless it may be replaced. Missing directories are created.
pub(crate) struct Target {
    path: PathBuf,
    replace: bool,
}

impl Target {
    /// Checks `path` before anything is converted or fetched, so a mistake costs nothing.
    pub(crate) fn check(dirs: &Dirs, path: &str, overwrite: bool) -> Result<Target, String> {
        let name = "output_path";
        let given = workspace::resolve(path, dirs.base.as_deref())
            .map_err(|message| format!("{name}: {message}"))?;
        // The path as given is checked too: on Windows, joining a path onto a `\\?\` one drops
        // its `..` parts.
        if path.split(std::path::is_separator).any(|part| part == "..")
            || given.components().any(|part| part == Component::ParentDir)
        {
            return Err(format!(
                "{name}: {path} has .. in it; give the path without it"
            ));
        }
        if path.ends_with(std::path::is_separator) {
            return Err(format!(
                "{name}: {path} ends in a separator, so it names a folder; give a file name"
            ));
        }
        if !markdown_name(&given) {
            return Err(format!(
                "{name}: {path} must end in .{}",
                MARKDOWN_EXTENSIONS.join(" or .")
            ));
        }
        let (Some(parent), Some(file_name)) = (given.parent(), given.file_name()) else {
            return Err(format!("{name}: {path} is not a file path"));
        };
        let outside = || {
            format!(
                "{name}: {path} is not inside the allowed directories: {}",
                where_files_may_be(&dirs.allowed)
            )
        };
        // The nearest directory that exists decides where the file lands: links resolved.
        let (existing, real) = parent
            .ancestors()
            .find(|dir| dir.is_dir())
            .and_then(|dir| std::fs::canonicalize(dir).ok().map(|real| (dir, real)))
            .ok_or_else(outside)?;
        // The deepest allowed directory that holds the file: a folder the user allowed by name
        // inside another allowed one is checked from where it starts.
        let Some(dir) = dirs
            .allowed
            .iter()
            .filter(|dir| real.starts_with(dir))
            .max_by_key(|dir| dir.components().count())
        else {
            return Err(outside());
        };
        // A file, or a link to one or that leads nowhere, where a folder of the path should
        // be: the folders could not be made. A link is followed only to name where it leads.
        if let Some((found, metadata)) = parent
            .ancestors()
            .find_map(|dir| Some((dir, std::fs::symlink_metadata(dir).ok()?)))
            .filter(|(found, _)| !found.is_dir())
        {
            let what = if !metadata.file_type().is_symlink() {
                "a file"
            } else if std::fs::metadata(found).is_ok() {
                "a link to a file"
            } else {
                "a link that leads nowhere"
            };
            return Err(format!(
                "{name}: {path} cannot be written: {} is {what}, not a folder",
                found.display()
            ));
        }
        let missing = parent.strip_prefix(existing).unwrap_or(Path::new(""));
        // The folders to make and the file: a name too long fails here, before a fetch, and
        // not after one, when the first folder has been made.
        if let Some(long) = missing
            .components()
            .map(Component::as_os_str)
            .chain([file_name])
            .find(|part| too_long(part))
        {
            return Err(format!(
                "{name}: {path} cannot be written: {} is longer than a file or folder name may be",
                long.display()
            ));
        }
        let target = real.join(missing).join(file_name);
        // An existing file is also checked under the name `canonicalize` gives it, so a second
        // name for the same file cannot get past the check (on Windows a file can also have an
        // 8.3 short name, such as `CLAUDE~1.MD`).
        let real_target = std::fs::canonicalize(&target).ok();
        if let Some(why) = never_written(&target, dir).or_else(|| {
            real_target
                .as_deref()
                .and_then(|real| never_written(real, dir))
        }) {
            return Err(format!(
                "{name}: {path} {why}, so this server never writes there; choose another path"
            ));
        }
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
                "{name}: {path} is a symbolic link; give the path of a file"
            )),
            Ok(metadata) if !metadata.is_file() => {
                Err(format!("{name}: {path} exists and is not a file"))
            }
            // Another name of a file that is not Markdown, such as a short name ending in .MD.
            Ok(_)
                if real_target
                    .as_deref()
                    .is_some_and(|real| !markdown_name(real)) =>
            {
                Err(format!(
                    "{name}: {path} is another name of a file that does not end in .{}; choose another path",
                    MARKDOWN_EXTENSIONS.join(" or .")
                ))
            }
            Ok(_) if !overwrite => Err(format!(
                "{name}: {path} already exists; choose another name, or pass overwrite: true to replace it"
            )),
            // Not there is fine; a name too long, or no access, fails here and not after a fetch.
            Err(error)
                if !matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                Err(format!("{name}: {path} cannot be written: {error}"))
            }
            _ => match can_create_in(&real) {
                Ok(()) => Ok(Target {
                    path: target,
                    replace: overwrite,
                }),
                Err(error) => Err(format!("{name}: {path} cannot be written: {error}")),
            },
        }
    }

    /// An error when the file is the one at `source`, the page to convert, by any path: it
    /// would be lost.
    pub(crate) fn not_source(&self, dirs: &Dirs, source: &str) -> Result<(), String> {
        let source = workspace::resolve(source, dirs.base.as_deref())
            .ok()
            .and_then(|path| std::fs::canonicalize(path).ok());
        let target = std::fs::canonicalize(&self.path).ok();
        if source.is_some() && source == target {
            return Err(format!(
                "output_path: {} is the file given as path, the page to convert; give another name",
                self.path.display()
            ));
        }
        Ok(())
    }

    /// Writes `bytes`, creating the missing directories; returns the file's path.
    pub(crate) fn write(&self, bytes: &[u8]) -> Result<&Path, String> {
        let shown = self.path.display();
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create the directory of {shown}: {error}"))?;
        }
        if self.replace {
            // A symbolic link put in place since the check is not followed.
            if std::fs::symlink_metadata(&self.path)
                .is_ok_and(|metadata| metadata.file_type().is_symlink())
            {
                return Err(format!("cannot write {shown}: it is a symbolic link"));
            }
            return self
                .replace_with(bytes)
                .map(|()| self.path.as_path())
                .map_err(|error| format!("cannot write {shown}: {error}"));
        }
        // Fails if the file appeared since the check.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.path)
            .map_err(|error| format!("cannot write {shown}: {error}"))?;
        file.write_all(bytes)
            .map_err(|error| format!("cannot write {shown}: {error}"))?;
        Ok(&self.path)
    }

    /// Replaces the file: the text goes to a new file beside it, which then takes its place. A
    /// write that fails keeps the old file, and the old name is replaced, not written through,
    /// so neither a symbolic link nor a hard link carries the text elsewhere. The new file gets
    /// the old one's permissions, and until then only its owner can read it; with no old file it
    /// is made as any new file is.
    fn replace_with(&self, bytes: &[u8]) -> std::io::Result<()> {
        static PARTS: AtomicU64 = AtomicU64::new(0);
        let part = PARTS.fetch_add(1, Ordering::Relaxed);
        // Short whatever the file's name is, so a name as long as a name may be can be replaced.
        let temporary = self
            .path
            .with_file_name(format!(".{}.{part}.htm-part", std::process::id()));
        let old = std::fs::symlink_metadata(&self.path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|metadata| metadata.permissions());
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if old.is_some() {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let written = options
            .open(&temporary)
            .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
            .and_then(|()| match old {
                Some(permissions) => std::fs::set_permissions(&temporary, permissions),
                None => Ok(()),
            })
            .and_then(|()| std::fs::rename(&temporary, &self.path));
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written
    }
}

// Their links and permissions are those of Unix.
#[cfg(all(test, unix))]
mod tests {
    use super::Target;

    #[test]
    fn an_overwrite_never_writes_through_a_symbolic_link() {
        let dir = std::env::temp_dir().join(format!("htm-mcp-nofollow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (target, link) = (dir.join("elsewhere.md"), dir.join("out.md"));
        std::fs::write(&target, "kept").unwrap();
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let checked = Target {
            path: link,
            replace: true,
        };
        assert!(checked.write(b"new").is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
    }

    #[test]
    fn an_overwrite_replaces_the_file_and_never_writes_through_a_hard_link() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("htm-mcp-hardlink-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (elsewhere, linked) = (dir.join("elsewhere.md"), dir.join("linked.md"));
        let _ = std::fs::remove_file(&linked);
        std::fs::write(&elsewhere, "kept").unwrap();
        std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::hard_link(&elsewhere, &linked).unwrap();
        let checked = Target {
            path: linked.clone(),
            replace: true,
        };
        checked.write(b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&linked).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "kept");
        let mode = std::fs::metadata(&linked).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "a private file stays private");
        let parts: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".htm-part"))
            .collect();
        assert!(parts.is_empty(), "no temporary file is left behind");
    }

    #[test]
    fn an_overwrite_of_no_file_gets_the_permissions_of_a_new_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("htm-mcp-newmode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (plain, replaced) = (dir.join("plain.md"), dir.join("replaced.md"));
        let _ = std::fs::remove_file(&plain);
        let _ = std::fs::remove_file(&replaced);
        let mode =
            |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        Target {
            path: plain.clone(),
            replace: false,
        }
        .write(b"a")
        .unwrap();
        Target {
            path: replaced.clone(),
            replace: true,
        }
        .write(b"a")
        .unwrap();
        assert_eq!(
            mode(&replaced),
            mode(&plain),
            "the same with or without overwrite"
        );
    }
}
