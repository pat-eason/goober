//! One running terminal.

use std::future::poll_fn;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use rustix::process::Pid;

use crate::error::PtyError;
use crate::pty::{self, End, Line, Master, Process, Pty, Slave};
use crate::ring::OutputRing;
use crate::screen::{Grid, Screen, TermSize, Title};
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
    process: Box<dyn Process>,
    master: Master,
    /// Until everything that the program printed has been read. None as well for
    /// a program that the terminal does not control.
    slave: Mutex<Option<Slave>>,
    session: Mutex<Session>,
    exit: Mutex<Exit>,
    exited: Condvar,
    titled: Mutex<Titled>,
}

/// What the program calls its terminal.
#[derive(Default)]
struct Titled {
    title: Title,
    /// Tasks that wait for another one.
    waiting: Vec<Waker>,
}

#[derive(Default)]
struct Exit {
    status: Option<ExitStatus>,
    /// Tasks that wait for it.
    waiting: Vec<Waker>,
}

impl Terminal {
    /// Look after `process`, a program that was just started on `pty`.
    ///
    /// Fails with [`PtyError::Unavailable`] when the system has no thread
    /// left. The program is killed and collected then.
    pub fn host(pty: Pty, process: Box<dyn Process>, grid: GridMode) -> Result<Self, PtyError> {
        let Pty {
            master,
            slave,
            size,
            ..
        } = pty;
        let pid = process.id();
        // What the terminal's thread works on reaches it only once there is
        // one. Without, it is still here to be cleaned up.
        let (hand_over, take) = std::sync::mpsc::sync_channel::<Arc<Shared>>(1);
        let started = thread::Builder::new()
            .name(format!("pty-{pid}"))
            .stack_size(READER_STACK)
            .spawn(move || {
                if let Ok(shared) = take.recv() {
                    shared.run();
                }
            });
        if let Err(err) = started {
            pty::abandon(master, slave, &*process);
            return Err(PtyError::Unavailable(err.to_string()));
        }
        // Holding on to a terminal that nothing will revoke would keep it open
        // for ever.
        let controlled = Pid::from_raw(pid).is_some_and(|pid| master.controls(pid));
        let shared = Arc::new(Shared {
            process,
            master,
            slave: Mutex::new(controlled.then_some(slave)),
            session: Mutex::new(Session::new(size, grid)),
            exit: Mutex::default(),
            exited: Condvar::new(),
            titled: Mutex::default(),
        });
        let _ = hand_over.send(Arc::clone(&shared));
        Ok(Self { shared })
    }

    /// How the terminal stands with its program right now. Fails when nobody can
    /// tell any more, because the program has ended.
    pub fn line(&self) -> io::Result<Line> {
        let slave = self.shared.slave();
        let slave = slave.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        Line::read(&self.shared.master, slave)
    }

    /// Process id of the program, which leads the terminal's session.
    pub fn pid(&self) -> u32 {
        self.shared.process.id().unsigned_abs()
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

    pub fn size(&self) -> TermSize {
        self.shared.session().size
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

    /// Wait until the title is another one than `known`, and return it. None is no
    /// title. It is what the program says, whatever is in it.
    ///
    /// Only the last one counts: whoever asks late does not hear of the others.
    pub async fn next_title(&self, known: Option<&str>) -> Option<String> {
        poll_fn(|cx| {
            let mut titled = self.shared.titled();
            if titled.title.as_deref() != known {
                return Poll::Ready(titled.title.clone());
            }
            if !titled.waiting.iter().any(|it| it.will_wake(cx.waker())) {
                titled.waiting.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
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
        self.shared.exit().status.clone()
    }

    /// Wait up to `timeout` for the program to end.
    pub fn wait(&self, timeout: Duration) -> Option<ExitStatus> {
        let (exit, _) = self
            .shared
            .exited
            .wait_timeout_while(self.shared.exit(), timeout, |exit| exit.status.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        exit.status.clone()
    }

    /// [`wait`](Self::wait) for async code, without a limit.
    pub async fn ended(&self) -> ExitStatus {
        poll_fn(|cx| self.poll_ended(cx)).await
    }

    fn poll_ended(&self, cx: &mut Context<'_>) -> Poll<ExitStatus> {
        let mut exit = self.shared.exit();
        if let Some(status) = &exit.status {
            return Poll::Ready(status.clone());
        }
        if !exit.waiting.iter().any(|it| it.will_wake(cx.waker())) {
            exit.waiting.push(cx.waker().clone());
        }
        Poll::Pending
    }

    /// Ask the program to end, or make it. Returns at once, and from here on
    /// neither a slow view nor Ctrl-S holds back what it still prints.
    ///
    /// What the system does besides: when the program ends it hangs up the
    /// group in the foreground. A job in the background that ignores that
    /// lives on, as it would in any other terminal.
    pub fn end(&self, how: End) {
        self.shared.end(how);
    }

    /// End the program: hang up, wait up to `grace`, then kill.
    pub fn terminate(&self, grace: Duration) -> ExitStatus {
        self.end(End::HangUp);
        if let Some(status) = self.wait(grace) {
            return status;
        }
        self.end(End::Kill);
        self.wait(KILL_WAIT).unwrap_or(ExitStatus::Unknown)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.end(End::Kill);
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

    fn exit(&self) -> MutexGuard<'_, Exit> {
        self.exit.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn titled(&self) -> MutexGuard<'_, Titled> {
        self.titled.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn slave(&self) -> MutexGuard<'_, Option<Slave>> {
        self.slave.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The terminal's thread: read until the terminal closes, then collect the
    /// exit status. However long that takes, `slave` keeps what the program
    /// printed from being thrown away.
    fn run(&self) {
        let mut buf = vec![0; READ_BUFFER];
        while let Ok(n @ 1..) = self.master.read(&mut buf) {
            let (answer, views, title) = {
                let mut session = self.session();
                let (answer, views) = session.output(&buf[..n]);
                (answer, views, session.new_title())
            };
            if !answer.is_empty() {
                self.master.reply(&answer);
            }
            if let Some(title) = title {
                let waiting = {
                    let mut titled = self.titled();
                    titled.title = title;
                    std::mem::take(&mut titled.waiting)
                };
                waiting.into_iter().for_each(Waker::wake);
            }
            for view in views {
                view.wait_for_room();
            }
        }
        self.slave().take();
        self.session().end();
        let status = self.process.wait();
        let waiting = {
            let mut exit = self.exit();
            exit.status = Some(status);
            std::mem::take(&mut exit.waiting)
        };
        self.exited.notify_all();
        waiting.into_iter().for_each(Waker::wake);
    }

    /// End the program. It cannot finish exiting until everything it printed
    /// has been read, so nothing may hold that up any longer.
    fn end(&self, how: End) {
        let mut session = self.session();
        session.closing = true;
        for view in &session.views {
            view.stop_throttling();
        }
        drop(session);
        self.process.end(how);
        self.master.resume_output();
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

    /// The title of the terminal, if the program has set it since the last time.
    pub(crate) fn new_title(&mut self) -> Option<Title> {
        self.grid.as_mut()?.new_title()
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
