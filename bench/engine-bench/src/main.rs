//! Measures the engine's terminal and database layers. See `bench/README.md`.

mod data_dir;
mod fleet;
mod metrics;
mod protocol;
mod run;
mod server;
mod sqlite;

use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use goober_pty::GridMode;
use serde_json::Value;

type Result<T, E = Box<dyn Error + Send + Sync>> = std::result::Result<T, E>;

#[derive(Parser)]
#[command(about = "Measures the engine's terminal and database layers")]
enum Cli {
    /// Run many terminals and report memory, CPU, spawn and snapshot times.
    Run(run::Args),
    /// Run the same terminals behind a Unix socket, for the UI benchmark.
    Serve(server::Args),
    /// Append events to a database at a steady rate.
    Sqlite(sqlite::Args),
    /// The programs the terminals run. Started by the other commands.
    #[command(hide = true)]
    Loadgen {
        #[command(flatten)]
        args: loadgen::Args,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Grid {
    Screen,
    Alacritty2000,
    None,
}

impl Grid {
    fn mode(self) -> GridMode {
        match self {
            Self::Screen => GridMode::ScreenOnly,
            Self::Alacritty2000 => GridMode::Alacritty2000,
            Self::None => GridMode::None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Alacritty2000 => "alacritty2000",
            Self::None => "none",
        }
    }
}

fn main() -> ExitCode {
    let result = match Cli::parse() {
        Cli::Run(args) => run::run(args),
        Cli::Serve(args) => server::serve(args),
        Cli::Sqlite(args) => sqlite::run(args),
        Cli::Loadgen { args } => {
            loadgen::run(args);
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("engine-bench: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Write a report to a file, or to standard output.
fn report(json: Option<PathBuf>, value: &Value) -> Result<()> {
    let text = serde_json::to_string_pretty(value)? + "\n";
    match json {
        Some(path) => std::fs::write(path, text)?,
        None => print!("{text}"),
    }
    Ok(())
}
