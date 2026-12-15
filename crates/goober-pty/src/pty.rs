//! The operating-system side of a terminal: starting the program, and reading
//! and writing the master descriptor.

use std::ffi::OsString;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};
use std::{fmt, io};

use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::io::Errno;
use rustix::termios::{Winsize, tcsetwinsize};

use crate::error::PtyError;
use crate::screen::TermSize;

/// The program to run in a terminal.
#[derive(Clone)]
pub struct CommandSpec {
    /// Program and arguments. Passed on exactly as given; no shell is involved.
    /// A bare program name is looked up in the `PATH` given in `env`.
    pub argv: Vec<OsString>,
    /// The program's entire environment. Nothing is inherited from this
    /// process, so nothing can leak from it. `SHELL` is filled in from the
    /// user database when missing.
    pub env: Vec<(OsString, OsString)>,
    /// Working directory. Must exist.
    pub cwd: PathBuf,
}

/// Environment values can be tokens, so only their names are shown.
impl fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.env.iter().map(|(name, _)| name).collect();
        f.debug_struct("CommandSpec")
            .field("argv", &self.argv)
            .field("env_names", &names)
            .field("cwd", &self.cwd)
            .finish()
    }
}

/// Start `command` on a new pseudo-terminal.
pub(crate) fn spawn(
    command: &CommandSpec,
    size: TermSize,
) -> Result<(Master, Box<dyn Child + Send + Sync>), PtyError> {
    if command.argv.is_empty() {
        return Err(PtyError::EmptyArgv);
    }
    // portable-pty would fall back to the home directory without a word.
    if !command.cwd.is_dir() {
        return Err(PtyError::WorkingDirectory(command.cwd.clone()));
    }
    let mut builder = CommandBuilder::from_argv(command.argv.clone());
    builder.env_clear();
    for (key, value) in &command.env {
        builder.env(key, value);
    }
    builder.cwd(&command.cwd);

    // Apart from lost races, allocating a pseudo-terminal fails only when the
    // system has run out of them or of descriptors, and portable-pty reports
    // that as plain text.
    let pair = retry_lost_race(|| {
        native_pty_system().openpty(PtySize {
            rows: size.rows,
            cols: size.cols,
            ..PtySize::default()
        })
    })
    .map_err(|err| PtyError::Unavailable(format!("{err:#}")))?;
    let raw = pair
        .master
        .as_raw_fd()
        .ok_or_else(|| PtyError::Unavailable("no descriptor".to_owned()))?;
    let master = Master::new(duplicate(raw)?)?;
    let child = pair
        .slave
        .spawn_command(builder)
        .map_err(PtyError::from_spawn)?;
    Ok((master, child))
}

/// `EREDRIVEOPEN`, a code macOS means to keep to itself: "open it again". Two
/// processes that open `/dev/ptmx` at the same moment can be given the same
/// terminal, and the second one gets this instead of a descriptor.
const LOST_RACE: i32 = -6;

/// Losing three times in a row has not been seen, even with 24 processes doing
/// nothing but opening terminals.
const OPEN_ATTEMPTS: usize = 10;

/// Call `open` again when it lost the race for a terminal, and only then.
fn retry_lost_race<T>(mut open: impl FnMut() -> anyhow::Result<T>) -> anyhow::Result<T> {
    // portable-pty passes the system's error on as text.
    let lost = format!("{:?}", io::Error::from_raw_os_error(LOST_RACE));
    for _ in 1..OPEN_ATTEMPTS {
        match open() {
            Err(err) if format!("{err:#}").contains(&lost) => std::thread::yield_now(),
            result => return result,
        }
    }
    open()
}

/// Duplicate the master so this crate owns a descriptor it can read, write and
/// resize, and portable-pty's own handles can be dropped.
///
/// Its writer is deliberately not used: when dropped it types a newline and an
/// end-of-file into the terminal, and a newline can accept a prompt.
#[allow(unsafe_code)]
fn duplicate(raw: i32) -> io::Result<OwnedFd> {
    // SAFETY: `raw` belongs to the `MasterPty` the caller still holds, so it is
    // open for the whole of this function, and the borrow ends here.
    unsafe { BorrowedFd::borrow_raw(raw) }.try_clone_to_owned()
}

/// How long input may make no progress before it is abandoned.
const INPUT_STALL: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

/// Answers kept while a write is in progress. A program that asks for more
/// than this without reading is not waiting for the answers.
const MAX_QUEUED_REPLIES: usize = 4 * 1024;

/// The master side of a pseudo-terminal.
pub(crate) struct Master {
    fd: OwnedFd,
    /// Held for the whole of one write, so writes never interleave.
    writing: Mutex<()>,
    replies: Mutex<Vec<u8>>,
    written: AtomicU64,
}

impl Master {
    fn new(fd: OwnedFd) -> Result<Self, PtyError> {
        let flags = fcntl_getfl(&fd)?;
        fcntl_setfl(&fd, flags | OFlags::NONBLOCK)?;
        Ok(Self {
            fd,
            writing: Mutex::new(()),
            replies: Mutex::new(Vec::new()),
            written: AtomicU64::new(0),
        })
    }

    pub fn resize(&self, size: TermSize) -> io::Result<()> {
        tcsetwinsize(
            &self.fd,
            Winsize {
                ws_row: size.rows,
                ws_col: size.cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )?;
        Ok(())
    }

    /// Wait for output and read some of it. Returns 0 when the program and
    /// everything it started have let go of the terminal.
    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match rustix::io::read(&self.fd, &mut *buf) {
                Ok(n) => return Ok(n),
                Err(Errno::IO) => return Ok(0),
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => {
                    self.wait(PollFlags::IN, None)?;
                }
                Err(err) => return Err(err.into()),
            }
        }
    }

    /// Write all of `bytes`, waiting for the program to read if it must.
    pub fn write(&self, bytes: &[u8]) -> Result<(), PtyError> {
        let result = {
            let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
            self.write_all(bytes)
        };
        self.flush_replies();
        result
    }

    fn write_all(&self, mut bytes: &[u8]) -> Result<(), PtyError> {
        while !bytes.is_empty() {
            match self.write_some(bytes) {
                Ok(n) => bytes = &bytes[n..],
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => {
                    if !self.wait(PollFlags::OUT, Some(INPUT_STALL))? {
                        return Err(PtyError::InputStalled);
                    }
                }
                Err(err) => return Err(err.into()),
            }
        }
        Ok(())
    }

    /// Send the emulator's answer to a query without ever blocking.
    ///
    /// Called from the thread that reads output. If that thread waited for the
    /// program to read its input while the program waited for its output to be
    /// read, neither would move again. So when the input buffer is full the
    /// rest of the answer is dropped.
    pub fn reply(&self, bytes: &[u8]) {
        let mut queue = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
        if queue.len() + bytes.len() <= MAX_QUEUED_REPLIES {
            queue.extend_from_slice(bytes);
        }
        drop(queue);
        self.flush_replies();
    }

    /// Bytes the terminal has accepted as input, whoever sent them.
    pub fn bytes_written(&self) -> u64 {
        self.written.load(Ordering::Relaxed)
    }

    /// The only place that writes to the program.
    fn write_some(&self, bytes: &[u8]) -> Result<usize, Errno> {
        let n = rustix::io::write(&self.fd, bytes)?;
        self.written.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }

    fn flush_replies(&self) {
        let queued = || {
            let mut queue = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *queue)
        };
        let empty = || {
            let queue = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
            queue.is_empty()
        };
        // Whoever holds `writing` comes back here when done, so a reply queued
        // meanwhile is not forgotten.
        while !empty() {
            let _writing = match self.writing.try_lock() {
                Ok(guard) => guard,
                Err(TryLockError::Poisoned(err)) => err.into_inner(),
                Err(TryLockError::WouldBlock) => return,
            };
            let mut bytes = &queued()[..];
            while !bytes.is_empty() {
                match self.write_some(bytes) {
                    Ok(n) => bytes = &bytes[n..],
                    Err(Errno::INTR) => {}
                    Err(_) => break,
                }
            }
        }
    }

    /// Returns false on timeout.
    fn wait(&self, flags: PollFlags, timeout: Option<Duration>) -> io::Result<bool> {
        let deadline = timeout.map(|timeout| Instant::now() + timeout);
        loop {
            let left = deadline.map(|at| at.saturating_duration_since(Instant::now()));
            let left = left.map(|left| Timespec {
                tv_sec: left.as_secs() as i64,
                tv_nsec: left.subsec_nanos().into(),
            });
            let mut fds = [PollFd::from_borrowed_fd(self.fd.as_fd(), flags)];
            match poll(&mut fds, left.as_ref()) {
                Ok(ready) => return Ok(ready > 0),
                Err(Errno::INTR) => {}
                Err(err) => return Err(err.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fail with `errors` in turn, then succeed. Returns the outcome and the
    /// number of calls.
    fn open_after(errors: &[i32]) -> (anyhow::Result<()>, usize) {
        let mut calls = 0;
        let result = retry_lost_race(|| {
            calls += 1;
            match errors.get(calls - 1) {
                // How portable-pty reports it.
                Some(code) => anyhow::bail!(
                    "failed to openpty: {:?}",
                    io::Error::from_raw_os_error(*code)
                ),
                None => Ok(()),
            }
        });
        (result, calls)
    }

    #[test]
    fn only_a_lost_race_is_tried_again() {
        let (result, calls) = open_after(&[LOST_RACE, LOST_RACE]);
        assert!(result.is_ok());
        assert_eq!(calls, 3);

        let (result, calls) = open_after(&[LOST_RACE; 1_000]);
        assert!(result.is_err());
        assert_eq!(calls, OPEN_ATTEMPTS);

        // ENXIO, out of terminals, and EMFILE, out of descriptors. -60 is not
        // a real code, but it starts like the one that counts.
        for code in [6, 24, -60] {
            let (result, calls) = open_after(&[code]);
            assert!(result.is_err());
            assert_eq!(calls, 1, "{code}");
        }
    }
}
