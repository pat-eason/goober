//! Running without the program that started the engine.
//!
//! `--daemonize` starts this program again with `--detached`, waits until that
//! one is ready, and exits. Nothing forks: the new process leaves its session by
//! itself, before it has any thread.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use nix::unistd::{dup2_stderr, dup2_stdout, setsid};

use crate::error::StartError;

/// A log larger than this is set aside when an engine starts.
const MAX_LOG: u64 = 1024 * 1024;

/// Start a detached engine and pass on the line it prints once it is ready.
/// If it fails its errors go to this program's stderr, and its exit code is in
/// the error.
pub(crate) fn start() -> Result<(), StartError> {
    let mut engine = Command::new(std::env::current_exe()?)
        .arg("--detached")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut ready = String::new();
    if let Some(output) = engine.stdout.take() {
        BufReader::new(output).read_line(&mut ready)?;
    }
    if ready.is_empty() {
        return Err(StartError::Detached(engine.wait()?.code()));
    }
    // Whoever started this may not be listening.
    let _ = io::stdout().write_all(ready.as_bytes());
    Ok(())
}

/// Leave the session and the directory this process was started in.
pub(crate) fn detach() -> Result<(), StartError> {
    setsid().map_err(io::Error::from)?;
    std::env::set_current_dir("/")?;
    Ok(())
}

/// Write the log to a file from here on. Call it with the lock held.
pub(crate) fn log_to_file(data_dir: &Path) -> Result<(), StartError> {
    let dir = data_dir.join("logs");
    let path = dir.join("engine.log");
    let log = open_log(&dir, &path).map_err(|err| StartError::Io(path, err))?;
    dup2_stderr(&log).map_err(io::Error::from)?;
    Ok(())
}

fn open_log(dir: &Path, path: &PathBuf) -> io::Result<File> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    if fs::metadata(path).is_ok_and(|log| log.len() > MAX_LOG) {
        fs::rename(path, path.with_extension("log.old"))?;
    }
    OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
}

/// Let go of the pipe to the program that waited for this one.
pub(crate) fn release_stdout() -> Result<(), StartError> {
    let null = OpenOptions::new().write(true).open("/dev/null")?;
    dup2_stdout(&null).map_err(io::Error::from)?;
    Ok(())
}
