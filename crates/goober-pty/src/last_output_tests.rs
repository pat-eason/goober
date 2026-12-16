//! Tests that a program's last output survives a reader that comes late, and
//! that programs with unread output can still be ended.
//!
//! The programs are Perl scripts, not shell ones. Every shell opens `/dev/tty`,
//! and macOS never notices that this is closed again. So when a shell exits,
//! the terminal does not count as closed, and the loss these tests look for
//! does not happen.
//!
//! Waiting a fixed time here can only make a test miss the bug on a slow
//! machine. It cannot make one fail.

use std::path::Path;
use std::time::{Duration, Instant};

use rustix::process::{Pid, test_kill_process};
use tempfile::TempDir;

use crate::pty;
use crate::stream::{HIGH_WATERMARK, OutputStream, Received};
use crate::terminal::{ExitStatus, GridMode, Terminal};
use crate::terminal_tests::{LONG, SIZE, command, eventually, spawn};

/// How long nobody reads. Five times as long as macOS keeps the output of a
/// program that has closed its terminal.
const LATE: Duration = Duration::from_secs(3);

/// Where the scripts find `await(NAME)`, which waits until a file of that name
/// is in the directory given as the first argument.
const PRELUDE: &str =
    "$| = 1; sub await { until (-e \"$ARGV[0]/$_[0]\") { select(undef, undef, undef, 0.01) } } ";

/// A directory through which a test tells its program when to go on. Nothing
/// is typed for that, because the terminal would print it.
struct Cues(TempDir);

impl Cues {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("temp dir"))
    }

    fn path(&self) -> &str {
        self.0.path().to_str().expect("UTF-8 path")
    }

    fn give(&self, name: &str) {
        std::fs::write(self.0.path().join(name), b"").expect("cue");
    }

    fn file(&self, name: &str) -> std::path::PathBuf {
        self.0.path().join(name)
    }

    fn spawn(&self, script: &str) -> Terminal {
        spawn(&["perl", "-e", &format!("{PRELUDE}{script}"), self.path()])
    }
}

fn pid_of(terminal: &Terminal) -> Pid {
    Pid::from_raw(terminal.pid() as i32).expect("pid")
}

fn is_gone(pid: Pid) -> bool {
    test_kill_process(pid).is_err()
}

#[test]
fn output_waits_for_a_reader_that_comes_late() {
    // The reader gets no further than the first line or two. All of it fits
    // into what macOS buffers, so the program can end.
    let count = 80;
    let script = |end: &str| {
        format!(
            "for (1..{count}) {{ print \"line $_\\n\"; select(undef, undef, undef, 0.005) }} {end}"
        )
    };
    let expected: String = (1..=count).map(|i| format!("line {i}\r\n")).collect();
    let cues = Cues::new();
    let terminals = ["exit 7", "kill 'KILL', $$; sleep 60"].map(|end| cues.spawn(&script(end)));

    let starved = terminals.each_ref().map(Terminal::starve_reader);
    std::thread::sleep(LATE + Duration::from_secs(1));
    // Output first, then the exit status.
    assert_eq!(
        terminals.each_ref().map(Terminal::exit_status),
        [None, None]
    );
    drop(starved);

    let [exited, killed] = terminals;
    assert_eq!(exited.wait(LONG), Some(ExitStatus::Code(7)));
    assert!(matches!(killed.wait(LONG), Some(ExitStatus::Signal(_))));
    for terminal in [exited, killed] {
        assert_eq!(String::from_utf8_lossy(&terminal.printed()), expected);
    }
}

/// A view that is as far behind as it may be, and a program that then printed
/// its last lines and ended with status 7.
struct Behind {
    terminal: Terminal,
    view: OutputStream,
    /// Everything the view should get to see.
    expected: String,
    _cues: Cues,
}

impl Behind {
    fn new() -> Self {
        // 16 bytes each on the terminal, so that the first part fills the view
        // exactly and all of the second is left unread.
        let line = |i: usize, end: &str| format!("{i:014}{end}");
        let full = HIGH_WATERMARK / 16;
        let last = full + 50;
        let cues = Cues::new();
        let text: String = (0..full).map(|i| line(i, "\n")).collect();
        std::fs::write(cues.file("text"), text).expect("write text");
        let terminal = cues.spawn(&format!(
            "await('attached'); open F, \"$ARGV[0]/text\"; print while <F>; \
             await('behind'); printf \"%014d\\n\", $_ for {full}..{}; exit 7",
            last - 1
        ));
        let view = terminal.attach().output;
        cues.give("attached");
        eventually("the view to fall behind", || {
            view.pending() >= HIGH_WATERMARK
        });
        cues.give("behind");
        std::thread::sleep(LATE);
        Self {
            terminal,
            view,
            expected: (0..last).map(|i| line(i, "\r\n")).collect(),
            _cues: cues,
        }
    }
}

#[test]
fn a_view_that_catches_up_late_misses_nothing() {
    let behind = Behind::new();
    assert_eq!(behind.terminal.exit_status(), None);
    assert_eq!(behind.view.pending(), HIGH_WATERMARK);

    let mut seen = Vec::new();
    loop {
        match behind.view.recv(64 * 1024, LONG) {
            Received::Data(data) => seen.extend(data),
            Received::Ended => break,
            Received::TimedOut => panic!("no end after {} bytes", seen.len()),
        }
    }
    let seen = String::from_utf8(seen).expect("text");
    assert_eq!(seen.len(), behind.expected.len());
    assert!(seen == behind.expected, "the output is out of order");
    assert_eq!(behind.terminal.wait(LONG), Some(ExitStatus::Code(7)));
}

#[test]
fn a_finished_program_behind_a_slow_view_can_be_ended() {
    let started = Instant::now();
    let behind = Behind::new();
    let waited = started.elapsed();
    // It had ended by itself, so nothing changes how.
    assert_eq!(behind.terminal.terminate(LONG * 3), ExitStatus::Code(7));
    assert!(started.elapsed() - waited < LONG, "waited for the view");
    let printed = behind.terminal.stats().output_bytes;
    assert_eq!(printed, behind.expected.len() as u64);
}

#[test]
fn dropping_a_terminal_behind_a_slow_view_ends_its_program() {
    let finished = Behind::new();
    let running = spawn(&["yes"]);
    let view = running.attach().output;
    eventually("the view to fall behind", || {
        view.pending() >= HIGH_WATERMARK
    });
    let pids = [pid_of(&finished.terminal), pid_of(&running)];
    drop((finished.terminal, running));
    eventually("the programs to go", || pids.into_iter().all(is_gone));
}

/// Ctrl-S stops output, and a program cannot leave before its output has.
#[test]
fn stopped_output_is_kept_and_does_not_prevent_ending() {
    let cues = Cues::new();
    let stopped = || {
        let terminal = cues.spawn("await('stopped'); print \"last words\\n\"; exit 7");
        terminal.write_input(b"\x13").expect("Ctrl-S");
        terminal
    };
    let [resumed, terminated, dropped] = [stopped(), stopped(), stopped()];
    cues.give("stopped");
    std::thread::sleep(LATE);

    assert_eq!(resumed.exit_status(), None);
    resumed.write_input(b"\x11").expect("Ctrl-Q");
    assert_eq!(resumed.wait(LONG), Some(ExitStatus::Code(7)));
    assert_eq!(resumed.printed(), b"last words\r\n");

    assert_eq!(terminated.terminate(LONG), ExitStatus::Code(7));
    assert_eq!(terminated.printed(), b"last words\r\n");

    let pid = pid_of(&dropped);
    drop(dropped);
    eventually("the program to go", || is_gone(pid));
}

/// The program itself is hung up by `terminate`, and what it runs in the
/// foreground when it ends.
#[test]
fn hangups_arrive() {
    let cues = Cues::new();
    let on_hangup = "$SIG{HUP} = sub { open F, \">$ARGV[0]/$name\"; close F; exit 3 };";
    let terminal = cues.spawn(&format!(
        "$name = 'program'; {on_hangup} print 'ready'; sleep 60 while 1"
    ));
    eventually("the program", || terminal.printed() == b"ready");
    assert_eq!(terminal.terminate(LONG), ExitStatus::Code(3));
    assert!(cues.file("program").exists());

    let terminal = cues.spawn(&format!(
        "$name = 'child'; if (!fork) {{ {on_hangup} open F, \">$ARGV[0]/up\"; close F; \
         sleep 60 while 1 }} await('up'); exit 0"
    ));
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(0)));
    let hung_up = cues.file("child");
    eventually("the child's hangup", || Path::exists(&hung_up));
}

/// As long as there is no exit status, `terminate` and `drop` may signal the
/// process id. It must still be the program's then, if only as a zombie.
#[test]
fn a_process_id_stays_taken_until_the_exit_status_is_known() {
    for _ in 0..30 {
        let terminal = spawn(&["echo", "hello"]);
        let pid = pid_of(&terminal);
        let ended = || {
            terminal.with_exit(|exit| {
                assert!(exit.is_some() || !is_gone(pid), "the id was given up");
                exit.is_some()
            })
        };
        let deadline = Instant::now() + LONG;
        while !ended() {
            assert!(Instant::now() < deadline, "still running");
            std::thread::yield_now();
        }
    }
}

/// A program killed before it took the terminal does not close it for anybody
/// else. This process must then not be the one that keeps it open.
#[test]
fn a_program_without_a_controlling_terminal_still_ends() {
    let mut builder = pty::builder(&command(&["sleep", "0"])).expect("builder");
    builder.set_controlling_tty(false);
    let started = pty::start(builder, SIZE).expect("start");
    let terminal = Terminal::host(started, SIZE, GridMode::ScreenOnly).expect("host");
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(0)));
}

/// What happens when no thread can be started to read the output.
#[test]
fn an_abandoned_program_does_not_wait_for_its_output_to_be_read() {
    let script = "print 'x' x 500; exit 0";
    let started = pty::start(
        pty::builder(&command(&["perl", "-e", script])).expect("builder"),
        SIZE,
    )
    .expect("start");
    std::thread::sleep(Duration::from_millis(500));
    // Not joined, so that a failure ends the test instead of blocking it.
    let abandoning = std::thread::spawn(move || {
        pty::abandon(started.master, started.slave, started.child);
    });
    eventually("the program to go", || abandoning.is_finished());
}
