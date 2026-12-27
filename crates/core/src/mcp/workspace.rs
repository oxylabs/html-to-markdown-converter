//! Where the tools may read and write files: the client's workspace folders (MCP roots), or the
//! server's working directory when the client shares none, and the directories in
//! `HTM_ALLOWED_DIRS`. Relative paths are resolved against the first workspace folder.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rmcp::RoleServer;
use rmcp::service::RequestContext;

use crate::mcp::tools::blocking;

/// How long the client has to answer when asked for its workspace folders. A client that
/// declares it shares them but does not answer in time is not asked again.
const ROOTS_TIMEOUT: Duration = Duration::from_secs(2);

/// The directories one call may use.
#[derive(Clone, Debug, Default)]
pub(crate) struct Dirs {
    /// The directory relative paths are resolved against, if there is one.
    pub(crate) base: Option<PathBuf>,
    /// Every directory the call may read and write, symbolic links resolved.
    pub(crate) allowed: Vec<PathBuf>,
}

/// The client's workspace folders, as far as the client shares them.
#[derive(Clone)]
enum Roots {
    Unasked,
    Known(Vec<PathBuf>),
    Unavailable,
}

pub(crate) struct Workspace {
    extra: Vec<PathBuf>,
    roots: Mutex<Roots>,
}

impl Workspace {
    pub(crate) fn new(extra: Vec<PathBuf>) -> Workspace {
        Workspace {
            extra,
            roots: Mutex::new(Roots::Unasked),
        }
    }

    /// The client said its workspace folders changed: ask again on the next call.
    pub(crate) fn forget_roots(&self) {
        if let Ok(mut roots) = self.roots.lock() {
            *roots = Roots::Unasked;
        }
    }

    /// The directories for a call that reads or writes files.
    pub(crate) async fn dirs(&self, context: &RequestContext<RoleServer>) -> Dirs {
        let mut allowed = match self.client_roots(context).await {
            roots if !roots.is_empty() => roots,
            _ => blocking(working_directory)
                .await
                .ok()
                .flatten()
                .into_iter()
                .collect(),
        };
        for dir in &self.extra {
            if !allowed.contains(dir) {
                allowed.push(dir.clone());
            }
        }
        Dirs {
            base: allowed.first().cloned(),
            allowed,
        }
    }

    /// The client's workspace folders, asked for once and again after the client says they
    /// changed.
    #[expect(
        deprecated,
        reason = "clients on protocol versions before 2026-07-28 share their workspace folders only as roots"
    )]
    async fn client_roots(&self, context: &RequestContext<RoleServer>) -> Vec<PathBuf> {
        let known = self
            .roots
            .lock()
            .map(|roots| roots.clone())
            .unwrap_or(Roots::Unavailable);
        match known {
            Roots::Known(dirs) => return dirs,
            Roots::Unavailable => return Vec::new(),
            Roots::Unasked => {}
        }
        let shares = context
            .peer
            .peer_info()
            .is_some_and(|info| info.capabilities.roots.is_some());
        let roots = if shares {
            match tokio::time::timeout(ROOTS_TIMEOUT, context.peer.list_roots()).await {
                Ok(Ok(answer)) => {
                    let uris: Vec<String> = answer.roots.into_iter().map(|root| root.uri).collect();
                    // Each folder is looked up on its disk, which may be slow to answer.
                    let dirs =
                        blocking(move || uris.iter().filter_map(|uri| root_dir(uri)).collect());
                    Roots::Known(dirs.await.unwrap_or_default())
                }
                _ => Roots::Unavailable,
            }
        } else {
            Roots::Unavailable
        };
        if let Ok(mut stored) = self.roots.lock() {
            *stored = roots.clone();
        }
        match roots {
            Roots::Known(dirs) => dirs,
            _ => Vec::new(),
        }
    }
}

/// The directory of a `file:` root URI, if it exists.
fn root_dir(uri: &str) -> Option<PathBuf> {
    let uri = crate::urls::parse(uri)?;
    if uri.scheme() != "file" {
        return None;
    }
    let path = std::fs::canonicalize(uri.to_file_path().ok()?).ok()?;
    path.is_dir().then_some(path)
}

/// The server's working directory, unless it is the file system's root or the home directory:
/// they hold far more than a workspace, and a client started from a desktop menu can run the
/// server there.
fn working_directory() -> Option<PathBuf> {
    let dir = std::fs::canonicalize(std::env::current_dir().ok()?).ok()?;
    let home = std::env::home_dir().and_then(|home| std::fs::canonicalize(home).ok());
    let too_wide = dir.parent().is_none() || Some(&dir) == home.as_ref();
    (!too_wide).then_some(dir)
}

/// Where files may be, as the instructions and the startup message state it.
pub(crate) fn describe_settings(extra: &[PathBuf]) -> String {
    let fallback = match working_directory() {
        Some(dir) => format!("this server's working directory, {}", dir.display()),
        None => "no directory".to_owned(),
    };
    let mut text = format!(
        "inside the client's workspace folders, or, when the client shares none, {fallback}"
    );
    if !extra.is_empty() {
        let extra: Vec<String> = extra.iter().map(|dir| dir.display().to_string()).collect();
        let _ = write!(text, "; also inside {}", extra.join(", "));
    }
    text
}

/// `path` made absolute against `base`.
pub(crate) fn resolve(path: &str, base: Option<&Path>) -> Result<PathBuf, String> {
    let given = Path::new(path);
    if given.is_absolute() {
        return Ok(given.to_path_buf());
    }
    match base {
        Some(base) => Ok(base.join(given)),
        None => Err(format!(
            "{} is a relative path, and there is no workspace to resolve it against; give an absolute path",
            crate::urls::shown(path)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_whose_host_is_not_ascii_is_no_directory() {
        for uri in [
            "file://Bü/tmp",
            "file://Bü@localhost/tmp",
            "file:\\\\B%C3%BC/tmp",
        ] {
            assert_eq!(root_dir(uri), None, "{uri}");
        }
        assert_eq!(root_dir("https://ex.com/"), None);
    }
}
