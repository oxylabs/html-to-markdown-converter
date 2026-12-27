//! Runs every fixture case in each mode it lists, one test each, comparing byte-exact Markdown.
//!
//! The cases live in `fixtures/cases/` at the repository root, or in the directory named by
//! `HTM_FIXTURES_DIR`.

use std::path::Path;

use fixture_runner::{Case, Mode};
use libtest_mimic::{Arguments, Failed, Trial};

fn main() {
    let args = Arguments::from_args();
    let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let cases_dir = fixture_runner::fixtures_dir(&default).join("cases");
    let trials = match fixture_runner::discover(&cases_dir) {
        Ok(cases) => cases
            .into_iter()
            .flat_map(|case| {
                case.file.modes.clone().into_iter().map(move |mode| {
                    let case = case.clone();
                    Trial::test(format!("{}::{}::{mode}", case.group, case.id), move || {
                        run(&case, mode)
                    })
                })
            })
            .collect(),
        Err(err) => vec![Trial::test("fixtures::discover", move || {
            Err(Failed::from(err.to_string()))
        })],
    };
    libtest_mimic::run(&args, trials).exit();
}

fn run(case: &Case, mode: Mode) -> Result<(), Failed> {
    let (outcome, result) = fixture_runner::convert_case_with_result(case, mode);
    fixture_runner::check_output(case, mode, &outcome).map_err(Failed::from)?;
    if let Some(result) = result {
        fixture_runner::check_result(case, mode, &result).map_err(Failed::from)?;
    }
    Ok(())
}
