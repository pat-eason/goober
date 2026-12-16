//! How a program is run. The engine has the only implementation that is used:
//! it starts every process in one place, with rules of its own.

use std::ffi::OsString;
use std::fmt;
use std::fs::File;
use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A program to run to its end.
pub struct Job {
    /// What this is, for a log. Not a name, a path or anything else of the
    /// user's.
    pub label: &'static str,
    /// An absolute path.
    pub program: PathBuf,
    /// Given to the program as they are. No shell looks at them.
    pub args: Vec<OsString>,
    /// The variables it gets from the engine's own environment, if they are set
    /// there. It gets no other.
    pub inherit: &'static [&'static str],
    /// Variables that are set to a value.
    pub set: Vec<(&'static str, OsString)>,
    pub dir: PathBuf,
    /// What it reads. Nothing at all when empty.
    pub input: Vec<u8>,
    pub output: Output,
    /// How long it may take.
    pub time: Duration,
    pub stop_with: StopWith,
    /// Ends it early once this is done.
    pub cancel: Option<Pending<'static, ()>>,
}

/// Leaves out everything that can be the user's.
impl fmt::Debug for Job {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Job")
            .field("label", &self.label)
            .field("args", &self.args.len())
            .field("time", &self.time)
            .finish_non_exhaustive()
    }
}

pub enum Output {
    /// Keep what it prints. One that prints more than this is stopped.
    Keep { most: usize },
    /// Write it to a file, with its errors in between. One that prints more is
    /// not stopped. The file then has the beginning and the end.
    Log { file: File, most: usize },
}

/// The first signal for its process group. What is left after a while is
/// killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopWith {
    /// SIGTERM. Git removes what it has half made.
    Terminate,
    /// SIGHUP, as when a terminal is closed. A shell that was started as an
    /// interactive one ignores SIGTERM, and goes on with its next command after
    /// the running one was ended by it.
    HangUp,
}

/// How it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// With this code, or without one when a signal ended it.
    Exited(Option<i32>),
    TimedOut,
    TooMuchOutput,
    Cancelled,
}

pub struct Finished {
    pub end: End,
    /// Both are empty for a job with a log.
    pub output: Vec<u8>,
    pub errors: Vec<u8>,
}

/// What it printed can be anybody's.
impl fmt::Debug for Finished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Finished")
            .field("end", &self.end)
            .field("output", &self.output.len())
            .field("errors", &self.errors.len())
            .finish()
    }
}

/// There is no such program, its directory is gone, or the system refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotStarted;

pub trait Runner: Send + Sync {
    /// Run it, and leave nothing of its process group behind.
    fn run(&self, job: Job) -> Pending<'_, Result<Finished, NotStarted>>;
}
