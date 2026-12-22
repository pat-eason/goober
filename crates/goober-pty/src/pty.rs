//! The operating-system side of a terminal: opening one, and reading and
//! writing the master descriptor.

use std::ffi::{CString, OsString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags, fstat, open};
use rustix::io::{Errno, ioctl_fionread};
use rustix::process::Pid;
use rustix::pty::{grantpt, ptsname, unlockpt};
use rustix::termios::{
    Action, InputModes, LocalModes, OptionalActions, Winsize, tcflow, tcgetattr, tcgetpgrp,
    tcgetsid, tcsetattr, tcsetwinsize,
};

use crate::error::PtyError;
use crate::screen::TermSize;
use crate::terminal::ExitStatus;

/// A pseudo-terminal that no program runs on yet.
///
/// Start a program as the leader of a session that [`device`](Self::device)
/// controls, then pass both to [`Terminal::host`](crate::Terminal::host).
pub struct Pty {
    pub(crate) master: Master,
    pub(crate) slave: Slave,
    pub(crate) size: TermSize,
    device: PathBuf,
}

impl Pty {
    /// Open one. Neither of its descriptors passes to programs that this
    /// process starts: they are marked in the same step that opens them.
    ///
    /// Fails with [`PtyError::Unavailable`] when the system is out of
    /// pseudo-terminals or of descriptors; see
    /// [`raise_nofile`](crate::raise_nofile).
    pub fn open(size: TermSize) -> Result<Self, PtyError> {
        if !size.is_valid() {
            return Err(PtyError::InvalidSize);
        }
        // Apart from lost races, this fails only when the system has run out
        // of something.
        let unavailable = |err: Errno| PtyError::Unavailable(err.to_string());
        let master = retry_lost_race(open_master).map_err(unavailable)?;
        let device = device_of(&master).map_err(unavailable)?;
        // Not for this process: without NOCTTY an engine that leads a session
        // of its own would be controlled by the first terminal it opens.
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let slave = open(&device, flags, Mode::empty()).map_err(unavailable)?;
        // Goober types UTF-8. Without this, Backspace at a plain prompt takes
        // one byte of a character away.
        let mut settings = tcgetattr(&slave).map_err(unavailable)?;
        settings.input_modes |= InputModes::IUTF8;
        tcsetattr(&slave, OptionalActions::Now, &settings).map_err(unavailable)?;
        let master = Master::new(master);
        master.resize(size)?;
        Ok(Self {
            master,
            slave: Slave(slave),
            size,
            device: PathBuf::from(OsString::from_vec(device.into_bytes())),
        })
    }

    /// The path that the program's side of it has, such as `/dev/ttys012`.
    pub fn device(&self) -> &Path {
        &self.device
    }

    /// The larger of its two descriptors. The system always gives out the
    /// lowest number that is free, so this says how close the process is to its
    /// limit.
    pub fn highest_descriptor(&self) -> u32 {
        let [master, slave] = [&self.master.fd, &self.slave.0].map(|fd| fd.as_raw_fd());
        master.max(slave).unsigned_abs()
    }
}

fn open_master() -> Result<OwnedFd, Errno> {
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    open("/dev/ptmx", flags, Mode::empty())
}

fn device_of(master: &OwnedFd) -> Result<CString, Errno> {
    grantpt(master)?;
    unlockpt(master)?;
    ptsname(master, Vec::new())
}

/// A program on a [`Pty`] that somebody else started.
///
/// Whoever implements this owns the process: it alone signals it and collects
/// its exit status. So it alone has to make sure that a process id is never
/// signalled after it was given back to the system. A
/// [`Terminal`](crate::Terminal) only says when.
pub trait Process: Send + Sync {
    /// The id of the process, which leads the terminal's session.
    fn id(&self) -> i32;

    /// Ask the process and those in its group to end. Does nothing once
    /// [`wait`](Self::wait) has collected the exit status. Must not block.
    fn end(&self, how: End);

    /// Block until the process has ended and collect its exit status. Called
    /// once, from the terminal's own thread, after everything the process
    /// printed was read. `end` can be called meanwhile.
    fn wait(&self) -> ExitStatus;
}

/// How to end a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// SIGHUP: the terminal is going away.
    HangUp,
    /// SIGKILL.
    Kill,
}

/// The program's side of the terminal, held open by this process until
/// everything the program printed has been read. Without it the last output is
/// lost whenever nobody reads for a moment.
///
/// A program that exits first closes its descriptors. If that closes the
/// terminal for the last time, macOS waits 0.6 seconds for the output to be
/// read and then throws it away. With this descriptor open it is not the last
/// time. The program goes on to give up its controlling terminal, and there
/// macOS waits for the output without a limit. After that it revokes the
/// terminal from every process, this one included, so [`Master::read`] still
/// sees the end although this descriptor is open.
///
/// Only a program that the terminal controls ends it that way; see
/// [`Master::controls`].
pub(crate) struct Slave(OwnedFd);

/// How a terminal stands with its program at one moment. Counts and numbers of
/// the system's, and nothing of what was typed or printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Bytes that were typed and that no program has read yet. While a program
    /// takes whole lines, one that was not finished does not count.
    pub unread: u64,
    /// Something was printed that has not been taken from the terminal yet.
    pub untaken: bool,
    /// Whole lines go to the program, and not each key. A shell with an editor
    /// for its command line has it so except while that editor waits for a key.
    pub by_line: bool,
    /// The process group in the foreground.
    pub foreground: i32,
    /// The system's number for this terminal, by which it knows the processes
    /// that are on it.
    pub device: u32,
}

impl Line {
    /// Read in this order: what was typed first. What comes after that is then
    /// not older than the last key that the program has read.
    pub(crate) fn read(master: &Master, slave: &Slave) -> io::Result<Self> {
        let unread = ioctl_fionread(&slave.0)?;
        // Not the same call on the master: that counts what was typed as well.
        let untaken = master.wait(PollFlags::IN, Some(Duration::ZERO))?;
        let modes = tcgetattr(&slave.0)?.local_modes;
        let foreground = tcgetpgrp(&master.fd)?.as_raw_nonzero().get();
        Ok(Self {
            unread,
            untaken,
            by_line: modes.contains(LocalModes::ICANON),
            foreground,
            device: fstat(&slave.0)?.st_rdev as u32,
        })
    }
}

/// Kill a program whose output nobody is going to read.
pub(crate) fn abandon(master: Master, slave: Slave, process: &dyn Process) {
    process.end(End::Kill);
    // The program cannot finish leaving while there is output to read. Closing
    // the master throws the output away.
    drop(master);
    process.wait();
    drop(slave);
}

/// `EREDRIVEOPEN`, a code macOS means to keep to itself: "open it again". Two
/// processes that open `/dev/ptmx` at the same moment can be given the same
/// terminal, and the second one gets this instead of a descriptor.
const LOST_RACE: i32 = -6;

/// Losing three times in a row has not been seen, even with 24 processes doing
/// nothing but opening terminals.
const OPEN_ATTEMPTS: usize = 10;

/// Call `open` again when it lost the race for a terminal, and only then.
fn retry_lost_race<T>(mut open: impl FnMut() -> Result<T, Errno>) -> Result<T, Errno> {
    for _ in 1..OPEN_ATTEMPTS {
        match open() {
            Err(err) if err.raw_os_error() == LOST_RACE => std::thread::yield_now(),
            result => return result,
        }
    }
    open()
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
    /// `fd` must not block.
    fn new(fd: OwnedFd) -> Self {
        Self {
            fd,
            writing: Mutex::new(()),
            replies: Mutex::new(Vec::new()),
            written: AtomicU64::new(0),
        }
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

    /// True when the program `pid` leads the session of this terminal, which
    /// makes macOS revoke the terminal when the program ends.
    ///
    /// Every program that was started as [`Pty`] says does, from before it runs
    /// until its output has been read. One that has printed nothing can be gone
    /// already.
    pub fn controls(&self, pid: Pid) -> bool {
        tcgetsid(&self.fd).is_ok_and(|leader| leader == pid)
    }

    /// Let output flow again after Ctrl-S. A program cannot finish leaving
    /// while its output is stopped.
    pub fn resume_output(&self) {
        let _ = tcflow(&self.fd, Action::OOn);
    }

    /// Wait for output and read some of it. Returns 0 when the terminal was
    /// revoked because its program ended, or when nobody has it open any more.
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
    fn open_after(errors: &[i32]) -> (Result<(), Errno>, usize) {
        let mut calls = 0;
        let result = retry_lost_race(|| {
            calls += 1;
            match errors.get(calls - 1) {
                Some(code) => Err(Errno::from_raw_os_error(*code)),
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

        // ENXIO, out of terminals, and EMFILE, out of descriptors.
        for code in [6, 24] {
            let (result, calls) = open_after(&[code]);
            assert!(result.is_err());
            assert_eq!(calls, 1, "{code}");
        }
    }
}
