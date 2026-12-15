//! Background engine. Stub: only resolves the data directory, so a
//! development build already refuses to run without an isolated one.

use std::process::ExitCode;

fn main() -> ExitCode {
    match goober_paths::data_dir() {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("goober-engine: {err}");
            ExitCode::FAILURE
        }
    }
}
