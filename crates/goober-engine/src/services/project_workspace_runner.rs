//! Runs git for `goober-worktree`, and setup commands, through the one place
//! where the engine starts processes.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_worktree::{End, Finished, Job, NotStarted, Pending, Runner};
use nix::sys::signal::Signal;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe::{Receiver, Sender};
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use crate::spawn::{Child, Environment, Program, SpawnError, Stream};

/// What git may say about an error. The rest is dropped.
const ERRORS: usize = 64 * 1024;

/// How long a program may take to end once it was asked to. Git removes a
/// worktree that it has half made.
const GRACE: Duration = Duration::from_secs(10);

/// How long to go on reading after the program has ended. Everything it printed
/// is there by then, but a daemon that it left behind can keep the pipe open.
const LINGER: Duration = Duration::from_secs(1);

/// The one [`Runner`] of the engine.
#[derive(Debug, Clone)]
pub struct ChildRunner {
    stopping: watch::Receiver<bool>,
}

impl ChildRunner {
    /// `stopping` turns true when the engine ends.
    pub fn new(stopping: watch::Receiver<bool>) -> Self {
        Self { stopping }
    }
}

impl Runner for ChildRunner {
    fn run(&self, job: Job) -> Pending<'_, Result<Finished, NotStarted>> {
        let mut stopping = self.stopping.clone();
        Box::pin(async move {
            let program = || {
                let mut env = Environment::new().inherit(job.inherit.iter().copied())?;
                for (name, value) in job.set {
                    env = env.set(&name, value)?;
                }
                Ok(Program::new(job.program, env).args(job.args).dir(job.dir))
            };
            let program = program().map_err(|err: SpawnError| {
                tracing::warn!(
                    label = job.label,
                    why = err.code(),
                    "a program did not start"
                );
                NotStarted
            })?;
            let run = Run {
                label: job.label,
                program,
                input: job.input,
                output: Output::Keep { most: job.most },
                time: job.time,
                stop_with: StopWith::Terminate,
                stop: Box::pin(async move {
                    if !job.long || stopping.wait_for(|stopping| *stopping).await.is_err() {
                        std::future::pending::<()>().await;
                    }
                }),
            };
            run.to_its_end().await
        })
    }
}

/// A program to run to its end.
pub struct Run {
    /// What this is, for the log. Not a name, a path or anything else of the
    /// user's.
    pub label: &'static str,
    pub program: Program,
    /// What it reads. Nothing at all when empty.
    pub input: Vec<u8>,
    pub output: Output,
    pub time: Duration,
    pub stop_with: StopWith,
    /// Ends it early once this is done. If it is done already, the program is
    /// not started.
    pub stop: Pending<'static, ()>,
}

/// How a program is told to end early. What is left after a while is killed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopWith {
    /// SIGTERM, and once the program itself has ended, the rest of its group is
    /// killed. For git, which takes away what it has half made and then ends.
    /// Nobody waits for a filter that does not notice: one that was starting
    /// just then may never have got the signal.
    Terminate,
    /// SIGHUP, as when a terminal is closed, and everything in the group gets
    /// its time. For a shell: one that is interactive ignores SIGTERM, and goes
    /// on with its next command after the running one was ended by it.
    HangUp,
}

pub enum Output {
    /// Keep what it prints. One that prints more than this is stopped.
    Keep { most: usize },
    /// Write it to a file, with its errors in between, and keep nothing. One
    /// that prints more is not stopped. The file then has the beginning and the
    /// end.
    Log { file: File, most: usize },
}

impl Run {
    pub async fn to_its_end(self) -> Result<Finished, NotStarted> {
        let (label, started) = (self.label, Instant::now());
        let done = run(self).await;
        let ms = started.elapsed().as_millis();
        // Not what was run: names, paths and commands are the user's.
        match &done {
            Ok(done) => tracing::debug!(label, ms, end = ?done.end, "a program has ended"),
            Err(err) => tracing::warn!(label, why = err.code(), "a program did not start"),
        }
        done.map_err(|_| NotStarted)
    }
}

/// Where the output goes.
enum Sink {
    Keep {
        most: usize,
        output: Vec<u8>,
        errors: Vec<u8>,
        /// It printed more than it may.
        over: bool,
    },
    Log(Log),
}

#[derive(Clone)]
struct Shared {
    sink: Arc<Mutex<Sink>>,
    /// Told when there is too much.
    full: Arc<Notify>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Sink> {
        self.sink.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns whether to go on reading.
    fn take(&self, is_error: bool, bytes: &[u8]) -> bool {
        match &mut *self.lock() {
            Sink::Keep { errors, .. } if is_error => {
                let room = ERRORS - errors.len();
                errors.extend_from_slice(&bytes[..bytes.len().min(room)]);
            }
            Sink::Keep {
                most, output, over, ..
            } => {
                let room = *most - output.len();
                output.extend_from_slice(&bytes[..bytes.len().min(room)]);
                if bytes.len() > room {
                    *over = true;
                    self.full.notify_one();
                    return false;
                }
            }
            Sink::Log(log) => log.add(bytes),
        }
        true
    }
}

async fn run(run: Run) -> Result<Finished, SpawnError> {
    let Run {
        mut program,
        input,
        output,
        time,
        stop_with,
        mut stop,
        ..
    } = run;
    let without_a_start = |end| {
        Ok(Finished {
            end,
            output: Vec::new(),
            errors: Vec::new(),
        })
    };
    tokio::select! {
        biased;
        () = &mut stop => return without_a_start(End::Stopped),
        () = std::future::ready(()) => {}
    }
    if !input.is_empty() {
        program = program.stdin(Stream::Pipe);
    }
    // Starting can look at the directory, and a drive can take its time. One
    // that starts after all is killed, because nobody takes it.
    let starting = tokio::task::spawn_blocking(move || start(program, output));
    let Ok(started) = timeout(time, starting).await else {
        return without_a_start(End::TimedOut);
    };
    let (mut child, pipes, sink) = started.map_err(|_| SpawnError::Directory)??;

    let shared = Shared {
        sink: Arc::new(Mutex::new(sink)),
        full: Arc::default(),
    };
    // All of them end when this function does, also if nobody waits for it.
    let mut tasks = JoinSet::new();
    for (is_error, pipe) in pipes {
        tasks.spawn(read(pipe, is_error, shared.clone()));
    }
    let writer = child.stdin.take().map(|pipe| write(pipe, input));
    let mut writing = JoinSet::new();
    writing.spawn(async move {
        if let Some(writer) = writer {
            writer.await;
        }
    });

    let end = tokio::select! {
        biased;
        () = shared.full.notified() => End::TooMuchOutput,
        () = stop => End::Stopped,
        status = child.wait() => End::Exited(status.ok().and_then(|it| it.code())),
        () = sleep(time) => End::TimedOut,
    };
    if !matches!(end, End::Exited(_)) {
        // What it prints meanwhile is still read, or it could not end.
        let (signal, grace) = match stop_with {
            StopWith::HangUp => (Signal::SIGHUP, GRACE),
            StopWith::Terminate => {
                child.signal(Signal::SIGTERM);
                // Kills the others as soon as git has ended.
                let _ = timeout(GRACE, child.wait()).await;
                (Signal::SIGKILL, Duration::ZERO)
            }
        };
        if let Err(err) = child.stop(signal, grace).await {
            tracing::warn!(%err, "could not wait for a program that was stopped");
        }
    }
    let read = async { while tasks.join_next().await.is_some() {} };
    let _ = timeout(LINGER, read).await;
    tasks.abort_all();

    let mut sink = shared.lock();
    match &mut *sink {
        Sink::Keep {
            output,
            errors,
            over,
            ..
        } => Ok(Finished {
            // It can have ended at the same moment.
            end: if *over { End::TooMuchOutput } else { end },
            output: std::mem::take(output),
            errors: std::mem::take(errors),
        }),
        Sink::Log(log) => {
            log.finish();
            Ok(Finished {
                end,
                output: Vec::new(),
                errors: Vec::new(),
            })
        }
    }
}

/// The pipes to read from, and whether errors come out of each.
type Pipes = Vec<(bool, Receiver)>;

fn start(program: Program, output: Output) -> Result<(Child, Pipes, Sink), SpawnError> {
    match output {
        Output::Keep { most } => {
            let mut child = program.stdout(Stream::Pipe).stderr(Stream::Pipe).spawn()?;
            let output = child.stdout.take().map(|pipe| (false, pipe));
            let errors = child.stderr.take().map(|pipe| (true, pipe));
            let sink = Sink::Keep {
                most,
                output: Vec::new(),
                errors: Vec::new(),
                over: false,
            };
            Ok((child, output.into_iter().chain(errors).collect(), sink))
        }
        Output::Log { file, most } => {
            // One pipe for both, so that they are in the order they came in.
            let failed = |err: io::Error| SpawnError::System("the pipe".into(), err);
            let (reader, writer) = io::pipe().map_err(failed)?;
            let reader = Receiver::from_owned_fd(reader.into()).map_err(failed)?;
            let child = program
                .stdout(Stream::File(writer.try_clone().map_err(failed)?.into()))
                .stderr(Stream::File(writer.into()))
                .spawn()?;
            let sink = Sink::Log(Log::new(file, most));
            Ok((child, vec![(false, reader)], sink))
        }
    }
}

async fn read(mut pipe: Receiver, is_error: bool, shared: Shared) {
    let mut chunk = vec![0; 64 * 1024];
    while let Ok(length) = pipe.read(&mut chunk).await {
        if length == 0 || !shared.take(is_error, &chunk[..length]) {
            return;
        }
    }
}

/// The program need not read it.
async fn write(mut pipe: Sender, input: Vec<u8>) {
    let _ = pipe.write_all(&input).await;
}

/// A log that is never larger than it may be. It has the beginning of what came
/// and the end, because that is where the reason for a failure is.
struct Log {
    file: File,
    /// How much of the beginning still fits.
    room: usize,
    end: VecDeque<u8>,
    most_at_end: usize,
    left_out: u64,
}

impl Log {
    fn new(file: File, most: usize) -> Self {
        Self {
            file,
            room: most / 2,
            end: VecDeque::new(),
            // With some space for the line between the two parts.
            most_at_end: (most - most / 2).saturating_sub(100),
            left_out: 0,
        }
    }

    fn add(&mut self, bytes: &[u8]) {
        let (first, rest) = bytes.split_at(bytes.len().min(self.room));
        self.room -= first.len();
        self.write(first);
        self.end.extend(rest);
        let over = self.end.len().saturating_sub(self.most_at_end);
        self.end.drain(..over);
        self.left_out += over as u64;
    }

    fn finish(&mut self) {
        if self.left_out > 0 {
            let line = format!("\n[... {} bytes are left out here ...]\n", self.left_out);
            self.write(line.as_bytes());
        }
        let end: Vec<u8> = std::mem::take(&mut self.end).into();
        self.write(&end);
    }

    /// A command does not fail because its log does.
    fn write(&mut self, bytes: &[u8]) {
        let _ = self.file.write_all(bytes);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Seek};

    use super::*;

    fn logged(most: usize, parts: &[&[u8]]) -> String {
        let mut file = tempfile::tempfile().expect("a file");
        let mut log = Log::new(file.try_clone().expect("copies"), most);
        for part in parts {
            log.add(part);
        }
        log.finish();
        let mut text = String::new();
        file.rewind().expect("rewinds");
        file.read_to_string(&mut text).expect("reads");
        text
    }

    #[test]
    fn a_log_keeps_both_ends() {
        assert_eq!(logged(1000, &[b"one ", b"two"]), "one two");
        assert_eq!(logged(1000, &[]), "");
        let whole = [b"a".repeat(400), b"b".repeat(200)].concat();
        assert_eq!(logged(1000, &[&whole]).as_bytes(), whole);
        let long = [b"a".repeat(600), b"b".repeat(5000), b"c".repeat(300)].concat();
        for size in [1, 7, 499, 5000] {
            let parts: Vec<_> = long.chunks(size).collect();
            let text = logged(1000, &parts);
            assert!(text.len() <= 1000, "{}", text.len());
            assert!(text.starts_with(&"a".repeat(500)));
            assert!(text.contains("[... 5000 bytes are left out here ...]"));
            assert!(text.ends_with(&format!("{}{}", "b".repeat(100), "c".repeat(300))));
        }
    }
}
