//! A working directory for the command outside the repository, so that no `.env` file in it or
//! above it (the developer's own, with a real key) is found.
#![cfg(test)]

use std::path::PathBuf;

/// The directory, created on first use.
pub(crate) fn outside_the_repository() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("htm-cli-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the temporary directory can be created");
    dir
}
