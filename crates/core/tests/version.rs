//! The `htm` binary starts and reports its name and version.
#![cfg(feature = "cli")]

use std::process::Command;

#[test]
fn prints_name_and_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_htm"))
        .arg("--version")
        .output()
        .expect("the binary should start");

    assert!(output.status.success(), "exit status: {}", output.status);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("htm {}\n", env!("CARGO_PKG_VERSION"))
    );
}
