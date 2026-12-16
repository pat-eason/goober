//! One running terminal.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use portable_pty::Child;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process, waitid};

use crate::error::PtyError;
use crate::pty::{self, CommandSpec, Master, Slave, Started};
use crate::ring::OutputRing;
use crate::screen::{Grid, Screen, TermSize};
use crate::snapshot::{Capture, LiveScreen, Snapshot};
use crate::stream::{OutputStream, Queue};

/// Raw output kept per terminal, and so the furthest back scrollback reaches
/// after a view re-attaches.
pub const RING_CAPACITY: usize = 512 * 1024;

/// Lines of scrollback rebuilt for a view when it attaches.
pub const ATTACH_HISTORY: usize = 2_000;

/// How a terminal tracks its screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GridMode {
    /// Keep the visible screen only, and rebuild scrollback from the output
    /// ring on attach. What Goober uses.
    #[default]
    ScreenOnly,
    /// Keep 2,000 lines of history in the live grid. About 6 MB per terminal at
    /// 120 columns. For comparison in benchmarks.
    Alacritty2000,
    /// No live grid: queries go unanswered. For comparison in benchmarks.
    None,
}

/// How a program ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitStatus {
    Code(u32),
    /// Ended by a signal, named as the system describes it.
    Signal(String),
    /// The system could not say.
    Unknown,
}

impl ExitStatus {
    pub fn success(&self) -> bool {
        *self == Self::Code(0)
    }
}

/// A view's starting point and everything after it.
pub struct Attachment {
    pub snapshot: Snapshot,
    /// Live output from exactly where the snapshot ends.
    pub output: OutputStream,
}

/// Counters for one terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalStats {
    /// Bytes the program has printed.
    pub output_bytes: u64,
    /// Bytes sent to the program: input and answers to queries.
    pub input_bytes: u64,
    /// Bytes held in the output ring.
    pub ring_bytes: usize,
    /// Scrollback lines held by the live grid. Zero in
    /// [`GridMode::ScreenOnly`].
    pub history_lines: usize,
}

/// A program running on a pseudo-terminal.
///
/// A thread per terminal reads output, keeps the grid and the ring current,
/// answers queries, and feeds attached views. All methods may be called from
/// any thread.
///
/// Dropping a `Terminal` kills its program at once. Use
/// [`terminate`](Self::terminate) to let it clean up.
pub struct Terminal {
    shared: Arc<Shared>,
}

struct Shared {
    pid: Pid,
    master: Master,
    session: Mutex<Session>,
    exit: Mutex<Option<ExitStatus>>,
    exited: Condvar,
}

impl Terminal {
    /// Start a program.
    ///
    /// Fails with [`PtyError::Unavailable`] when the system is out of
    /// descriptors, pseudo-terminals, processes or threads; see
    /// [`raise_nofile`](crate::raise_nofile).
    pub fn spawn(command: &CommandSpec, size: TermSize, grid: GridMode) -> Result<Self, PtyError> {
        if !size.is_valid() {
            return Err(PtyError::InvalidSize);
        }
        Self::host(pty::start(pty::builder(command)?, size)?, size, grid)
    }

    /// Look after a program that is already running.
    pub(crate) fn host(started: Started, size: TermSize, grid: GridMode) -> Result<Self, PtyError> {
        let Started {
            master,
            slave,
            child,
        } = started;
        let Some(pid) = child.process_id().and_then(|pid| Pid::from_raw(pid as i32)) else {
            pty::abandon(master, slave, child);
            return Err(PtyError::Spawn("the program has no process id".to_owned()));
        };
        let shared = Arc::new(Shared {
            pid,
            master,
            session: Mutex::new(Session::new(size, grid)),
            exit: Mutex::new(None),
            exited: Condvar::new(),
        });

        let (hand_over, take) = std::sync::mpsc::sync_channel(1);
        let reader = Arc::clone(&shared);
        let started = thread::Builder::new()
            .name(format!("pty-{}", pid.as_raw_nonzero()))
            .stack_size(READER_STACK)
            .spawn(move || {
                if let Ok((slave, child)) = take.recv() {
                    reader.run(slave, child);
                }
            });
        if let Err(err) = started {
            pty::abandon(shared, slave, child);
            return Err(PtyError::Unavailable(err.to_string()));
        }
        // Holding on to a terminal that nothing will revoke would keep it open
        // for ever.
        let slave = shared.master.controls(pid).then_some(slave);
        let _ = hand_over.send((slave, child));
        Ok(Self { shared })
    }

    /// Process id of the program, which leads the terminal's session.
    pub fn pid(&self) -> u32 {
        self.shared.pid.as_raw_nonzero().get() as u32
    }

    /// Send input exactly as given.
    ///
    /// Blocks while the program is slow to read, and gives up with
    /// [`PtyError::InputStalled`] when it takes nothing for 5 seconds.
    pub fn write_input(&self, bytes: &[u8]) -> Result<(), PtyError> {
        self.shared.master.write(bytes)
    }

    /// Change the size of the terminal and its grid.
    pub fn resize(&self, size: TermSize) -> Result<(), PtyError> {
        if !size.is_valid() {
            return Err(PtyError::InvalidSize);
        }
        let mut session = self.shared.session();
        self.shared.master.resize(size)?;
        session.resize(size);
        Ok(())
    }

    /// Attach a view: a snapshot of the terminal as it is now, then its live
    /// output. Sends nothing to the program.
    pub fn attach(&self) -> Attachment {
        let (output, queue) = OutputStream::new();
        let mut session = self.shared.session();
        let capture = session.capture();
        if session.closing {
            queue.stop_throttling();
        }
        if session.ended {
            queue.end();
        }
        session.views.retain(|view| !view.is_detached());
        session.views.push(queue);
        drop(session);
        Attachment {
            snapshot: capture.build(),
            output,
        }
    }

    /// The visible screen. `None` in [`GridMode::None`].
    pub fn screen(&self) -> Option<Screen> {
        self.shared.session().screen()
    }

    pub fn stats(&self) -> TerminalStats {
        let session = self.shared.session();
        TerminalStats {
            output_bytes: session.ring.written(),
            input_bytes: self.shared.master.bytes_written(),
            ring_bytes: session.ring.len(),
            history_lines: session.history_lines(),
        }
    }

    /// The exit status, once the program has ended and its output was read.
    pub fn exit_status(&self) -> Option<ExitStatus> {
        self.shared.exit().clone()
    }

    /// Wait up to `timeout` for the program to end.
    pub fn wait(&self, timeout: Duration) -> Option<ExitStatus> {
        let (exit, _) = self
            .shared
            .exited
            .wait_timeout_while(self.shared.exit(), timeout, |exit| exit.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        exit.clone()
    }

    /// End the program: hang up, wait up to `grace`, then kill.
    ///
    /// Signals the program itself. The system hangs up its foreground
    /// children when it dies; background ones may live on.
    pub fn terminate(&self, grace: Duration) -> ExitStatus {
        self.shared.close();
        self.shared.signal(Signal::HUP);
        if let Some(status) = self.wait(grace) {
            return status;
        }
        self.shared.signal(Signal::KILL);
        self.wait(KILL_WAIT).unwrap_or(ExitStatus::Unknown)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.shared.close();
        self.shared.signal(Signal::KILL);
    }
}

/// Virtual size; only the pages a thread touches take memory.
const READER_STACK: usize = 256 * 1024;

/// macOS hands over at most 1 KiB of terminal output per read.
const READ_BUFFER: usize = 4 * 1024;

/// How long a killed program gets to disappear.
const KILL_WAIT: Duration = Duration::from_secs(5);

impl Shared {
    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn exit(&self) -> MutexGuard<'_, Option<ExitStatus>> {
        self.exit.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The terminal's thread: read until the terminal closes, then collect the
    /// exit status. However long that takes, `slave` keeps what the program
    /// printed from being thrown away.
    fn run(&self, slave: Option<Slave>, child: Box<dyn Child + Send + Sync>) {
        let mut buf = vec![0; READ_BUFFER];
        while let Ok(n @ 1..) = self.master.read(&mut buf) {
            let (answer, views) = self.session().output(&buf[..n]);
            if !answer.is_empty() {
                self.master.reply(&answer);
            }
            for view in views {
                view.wait_for_room();
            }
        }
        drop(slave);
        self.session().end();
        self.reap(child);
    }

    fn reap(&self, mut child: Box<dyn Child + Send + Sync>) {
        // Wait without collecting first, so that the process id stays taken
        // until `exit` is set and `signal` can never hit a stranger.
        let _ = waitid(
            WaitId::Pid(self.pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        );
        let mut exit = self.exit();
        *exit = Some(match child.wait() {
            Ok(status) => match status.signal() {
                Some(name) => ExitStatus::Signal(name.to_owned()),
                None => ExitStatus::Code(status.exit_code()),
            },
            Err(_) => ExitStatus::Unknown,
        });
        self.exited.notify_all();
    }

    /// Signal the program to end. It cannot finish exiting until everything it
    /// printed has been read, so nothing may hold that up: see also
    /// [`close`](Self::close).
    fn signal(&self, signal: Signal) {
        let exit = self.exit();
        if exit.is_none() {
            let _ = kill_process(self.pid, signal);
            self.master.resume_output();
        }
    }

    /// Stop letting slow views hold back output.
    fn close(&self) {
        let mut session = self.session();
        session.closing = true;
        for view in &session.views {
            view.stop_throttling();
        }
    }
}

#[cfg(test)]
impl Terminal {
    /// Keep the terminal's thread from reading more than once until the guard
    /// is dropped.
    pub(crate) fn starve_reader(&self) -> MutexGuard<'_, Session> {
        self.shared.session()
    }

    /// The output still in the ring.
    pub(crate) fn printed(&self) -> Vec<u8> {
        self.shared.session().ring.to_vec()
    }

    /// Run `check` while the exit status cannot change.
    pub(crate) fn with_exit<R>(&self, check: impl FnOnce(Option<&ExitStatus>) -> R) -> R {
        check(self.shared.exit().as_ref())
    }
}

/// The state output flows through. Knows nothing about the pseudo-terminal:
/// the only bytes that can reach the program are the ones
/// [`output`](Self::output) returns.
pub(crate) struct Session {
    size: TermSize,
    mode: GridMode,
    grid: Option<Grid>,
    ring: OutputRing,
    views: Vec<Arc<Queue>>,
    closing: bool,
    ended: bool,
}

impl Session {
    pub(crate) fn new(size: TermSize, mode: GridMode) -> Self {
        let grid = match mode {
            GridMode::ScreenOnly => Some(Grid::new(size, 0)),
            GridMode::Alacritty2000 => Some(Grid::new(size, ATTACH_HISTORY)),
            GridMode::None => None,
        };
        Self {
            size,
            mode,
            grid,
            ring: OutputRing::new(RING_CAPACITY),
            views: Vec::new(),
            closing: false,
            ended: false,
        }
    }

    /// Take in program output. Returns the answer to any query in it, and the
    /// attached views, which may need time to catch up.
    pub(crate) fn output(&mut self, bytes: &[u8]) -> (Vec<u8>, Vec<Arc<Queue>>) {
        self.ring.push(bytes);
        let answer = match &mut self.grid {
            Some(grid) => grid.advance(bytes),
            None => Vec::new(),
        };
        self.views.retain(|view| view.push(bytes));
        (answer, self.views.clone())
    }

    fn end(&mut self) {
        self.ended = true;
        for view in &self.views {
            view.end();
        }
    }

    pub(crate) fn resize(&mut self, size: TermSize) {
        self.size = size;
        if let Some(grid) = &mut self.grid {
            grid.resize(size);
        }
    }

    /// Copy what a snapshot needs. Cannot produce an answer: the live grid is
    /// only read, and the output is replayed later on a grid of its own.
    pub(crate) fn capture(&mut self) -> Capture {
        let keeps_history = self.mode == GridMode::Alacritty2000;
        Capture {
            size: self.size,
            offset: self.ring.written(),
            history: ATTACH_HISTORY,
            raw: self.ring.to_vec(),
            raw_truncated: self.ring.is_truncated(),
            live: self
                .grid
                .as_mut()
                .map(|grid| LiveScreen::of(&mut grid.emulator, keeps_history)),
        }
    }

    pub(crate) fn screen(&self) -> Option<Screen> {
        self.grid.as_ref().map(|grid| Screen::of(&grid.emulator))
    }

    pub(crate) fn history_lines(&self) -> usize {
        self.grid
            .as_ref()
            .map_or(0, |grid| grid.emulator.term.history_size())
    }
}
