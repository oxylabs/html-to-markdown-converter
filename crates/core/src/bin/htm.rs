//! The `htm` command.
#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(html_to_markdown_converter::cli::run(std::env::args_os()))
}
