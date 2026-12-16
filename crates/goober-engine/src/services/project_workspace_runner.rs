//! Runs git and setup commands for `goober-worktree`, through the one place
//! where the engine starts processes.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use goober_worktree::{End, Finished, Job, NotStarted, Output, Pending, Runner, StopWith};
use nix::sys::signal::Signal;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe::{Receiver, Sender};
use tokio::sync::Notify;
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
#[derive(Debug, Clone, Copy, Default)]
pub struct ChildRunner;

impl Runner for ChildRunner {
    fn run(&self, job: Job) -> Pending<'_, Result<Finished, NotStarted>> {
        Box::pin(async move {
            let (label, started) = (job.label, Instant::now());
            let done = run(job).await;
            let ms = started.elapsed().as_millis();
            // Not what was run: names, paths and commands are the user's.
            match &done {
                Ok(done) => tracing::debug!(label, ms, end = ?done.end, "a program has ended"),
                Err(err) => tracing::warn!(label, why = err.code(), "a program did not start"),
            }
            done.map_err(|_| NotStarted)
        })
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
                if output.len() + bytes.len() > *most {
                    *over = true;
                    self.full.notify_one();
                    return false;
                }
                output.extend_from_slice(bytes);
            }
            Sink::Log(log) => log.add(bytes),
        }
        true
    }
}

async fn run(mut job: Job) -> Result<Finished, SpawnError> {
    let cancel = job.cancel.take();
    let (time, stop_with) = (job.time, job.stop_with);
    let input = std::mem::take(&mut job.input);
    // Starting looks at the directory, and a drive can take its time.
    let has_input = !input.is_empty();
    let starting = tokio::task::spawn_blocking(move || start(job, has_input));
    let Ok(Ok(started)) = timeout(time, starting).await else {
        return Err(SpawnError::Directory);
    };
    let (mut child, pipes, sink) = started?;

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

    let cancelled = async {
        match cancel {
            Some(cancel) => cancel.await,
            None => std::future::pending().await,
        }
    };
    let end = tokio::select! {
        biased;
        () = shared.full.notified() => End::TooMuchOutput,
        () = cancelled => End::Cancelled,
        status = child.wait() => End::Exited(status.ok().and_then(|it| it.code())),
        () = sleep(time) => End::TimedOut,
    };
    if !matches!(end, End::Exited(_)) {
        let signal = match stop_with {
            StopWith::Terminate => Signal::SIGTERM,
            StopWith::HangUp => Signal::SIGHUP,
        };
        // What it prints meanwhile is still read, or it could not end.
        if let Err(err) = child.stop(signal, GRACE).await {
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

fn start(job: Job, has_input: bool) -> Result<(Child, Pipes, Sink), SpawnError> {
    let mut env = Environment::new().inherit(job.inherit.iter().copied())?;
    for (name, value) in job.set {
        env = env.set(name, value)?;
    }
    let mut program = Program::new(job.program, env).args(job.args).dir(job.dir);
    if has_input {
        program = program.stdin(Stream::Pipe);
    }
    match job.output {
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
