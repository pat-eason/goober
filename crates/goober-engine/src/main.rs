use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use goober_engine::{
    Secrets, StartError, VERSION, data_dir, describe_protocol, run, start_detached,
};
use goober_secrets::SecretError;

const USAGE: &str = "\
Usage: goober-engine [OPTION]

Runs the engine in the foreground until SIGTERM or SIGINT.

  --daemonize       start the engine in the background and exit once it is ready
  --version         print the version
  --print-protocol  print the protocol version and every method, as JSON
  --print-data-dir  print the data directory the engine would use
  --help            print this

GOOBER_DATA_DIR selects the data directory. GOOBER_LOG is one of error, warn,
info, debug and trace.";

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args.iter().map(|arg| arg.to_str()).collect();
    match args[..] {
        [] => report(run(false, keychain)),
        // What `--daemonize` starts. Not for use by hand.
        [Some("--detached")] => report(run(true, keychain)),
        [Some("--daemonize")] => report(start_detached()),
        [Some("--version")] => {
            println!("goober-engine {VERSION}");
            ExitCode::SUCCESS
        }
        [Some("--print-protocol")] => {
            println!("{:#}", describe_protocol());
            ExitCode::SUCCESS
        }
        [Some("--print-data-dir")] => report(data_dir().and_then(|dir| {
            // The bytes as they are: a path need not be text.
            let mut out = std::io::stdout();
            out.write_all(dir.as_os_str().as_bytes())?;
            Ok(out.write_all(b"\n")?)
        })),
        [Some("--help")] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The only place in the engine that names the Keychain. Opening it works out
/// which entries belong to the data directory and looks at none of them.
#[cfg(not(feature = "test-providers"))]
fn keychain(data_dir: &Path) -> Result<Secrets, SecretError> {
    Ok(Arc::new(goober_secrets::KeychainStore::open(data_dir)?))
}

/// An engine for end-to-end tests forgets its keys when it ends, and never
/// makes macOS ask the user about the Keychain.
#[cfg(feature = "test-providers")]
fn keychain(_: &Path) -> Result<Secrets, SecretError> {
    Ok(Arc::new(goober_secrets::MemoryStore::new()))
}

fn report(result: Result<(), StartError>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("goober-engine: {err}");
            ExitCode::from(err.exit_code())
        }
    }
}
