//! Tests that run real programs on real pseudo-terminals.

use std::ffi::OsString;
use std::time::{Duration, Instant};

use rustix::process::{Pid, test_kill_process};

use crate::screen::{Grid, Screen, TermSize};
use crate::stream::{HIGH_WATERMARK, OutputStream, Received};
use crate::terminal::{ATTACH_HISTORY, ExitStatus, GridMode, Terminal};
use crate::{CommandSpec, PtyError};

pub(crate) const SIZE: TermSize = TermSize {
    cols: 120,
    rows: 40,
};
pub(crate) const LONG: Duration = Duration::from_secs(20);

pub(crate) fn command(argv: &[&str]) -> CommandSpec {
    CommandSpec {
        argv: argv.iter().map(OsString::from).collect(),
        env: [
            ("PATH", "/usr/bin:/bin"),
            ("TERM", "xterm-256color"),
            ("PS1", "$ "),
        ]
        .map(|(name, value)| (name.into(), value.into()))
        .to_vec(),
        cwd: "/".into(),
    }
}

pub(crate) fn spawn(argv: &[&str]) -> Terminal {
    Terminal::spawn(&command(argv), SIZE, GridMode::ScreenOnly).expect("spawn")
}

#[track_caller]
pub(crate) fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + LONG;
    while !check() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn shows(terminal: &Terminal, text: &str) -> bool {
    let screen = terminal.screen().expect("live grid");
    screen.text().iter().any(|line| line == text)
}

fn fixture(name: &str, content: &[u8]) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(name);
    std::fs::write(&path, content).expect("write fixture");
    (dir, path.to_str().expect("UTF-8 path").to_owned())
}

#[test]
fn spawn_echo_exit() {
    let terminal = spawn(&["echo", "hello; $(id) 'quoted'"]);
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(0)));
    // Arguments arrive as given: no shell saw them.
    assert!(shows(&terminal, "hello; $(id) 'quoted'"));
}

#[test]
fn resize_reaches_the_program() {
    let terminal = spawn(&["sh"]);
    terminal.write_input(b"stty size\r").expect("input");
    eventually("the first size", || shows(&terminal, "40 120"));

    terminal.resize(TermSize::new(100, 30)).expect("resize");
    terminal.write_input(b"stty size\r").expect("input");
    eventually("the new size", || shows(&terminal, "30 100"));
    let screen = terminal.screen().expect("live grid");
    assert_eq!(screen.size, TermSize::new(100, 30));
}

#[test]
fn nonzero_exit_status() {
    let terminal = spawn(&["false"]);
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(1)));
    assert_eq!(terminal.exit_status(), Some(ExitStatus::Code(1)));

    let terminal = spawn(&["sh"]);
    terminal.write_input(b"exit 7\r").expect("input");
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(7)));
}

#[test]
fn bad_requests_are_typed_errors() {
    let code = |command: &CommandSpec, size| {
        Terminal::spawn(command, size, GridMode::ScreenOnly)
            .err()
            .map(|err| err.code())
    };
    assert_eq!(code(&command(&[]), SIZE), Some("empty_argv"));
    assert_eq!(
        code(&command(&["no-such-program"]), SIZE),
        Some("spawn_failed")
    );
    assert_eq!(
        code(&command(&["true"]), TermSize::new(0, 40)),
        Some("invalid_size")
    );
    // Starting in some other directory instead would be worse than failing.
    let mut elsewhere = command(&["true"]);
    elsewhere.cwd = "/no/such/directory".into();
    assert_eq!(code(&elsewhere, SIZE), Some("working_directory"));
}

#[test]
fn the_environment_is_exactly_what_was_given() {
    let terminal = spawn(&["env"]);
    terminal.wait(LONG);
    let screen = terminal.screen().expect("live grid").text();
    // Names only, so that a failure cannot print anyone's values.
    let mut names: Vec<&str> = screen
        .iter()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["PATH", "PS1", "SHELL", "TERM"]);
    let debug = format!("{:?}", command(&["env"]));
    assert!(
        debug.contains("TERM") && !debug.contains("xterm"),
        "{debug}"
    );
}

#[test]
fn terminal_replay_no_input_on_a_real_pty() {
    let (_dir, path) = fixture("queries", &b"\x1b[c\x1b[6n\x1b]11;?\x07\r\n".repeat(20));
    let terminal = spawn(&["cat", &path, "-"]);
    let sent = || terminal.stats().input_bytes;
    let mut last = 0;
    eventually("the live answers", || {
        std::thread::sleep(Duration::from_millis(200));
        std::mem::replace(&mut last, sent()) == sent() && last > 0
    });

    let answered = sent();
    for _ in 0..20 {
        drop(terminal.attach());
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(sent(), answered, "attaching typed into the program");
}

/// Read up to 20 KB into each view and return how many have seen the end.
fn read_some(views: &mut [(u64, Grid, OutputStream)]) -> usize {
    let mut ended = 0;
    for (offset, grid, output) in views {
        match output.recv(20_000, Duration::from_millis(1)) {
            Received::Data(data) => {
                *offset += data.len() as u64;
                grid.advance(&data);
            }
            Received::Ended => ended += 1,
            Received::TimedOut => {}
        }
    }
    ended
}

#[test]
fn a_view_attached_mid_stream_ends_up_identical() {
    let mut lines = String::new();
    for i in 0..60_000 {
        lines += &format!("\x1b[3{}mline {i} \u{4f60}\u{e9}a\u{e9}\x1b[0m\r\n", i % 8);
    }
    let (_dir, path) = fixture("lines", lines.as_bytes());
    let terminal = spawn(&["cat", &path]);

    // Each view reads a little at a time. The output is larger than a view may
    // leave unread, so the program is still printing when the last attaches.
    let mut views = Vec::new();
    for _ in 0..8 {
        let attached = terminal.attach();
        let mut grid = Grid::new(attached.snapshot.size, ATTACH_HISTORY);
        grid.advance(&attached.snapshot.vt);
        views.push((attached.snapshot.offset, grid, attached.output));
        let printed = terminal.stats().output_bytes;
        eventually("more output", || {
            read_some(&mut views);
            terminal.stats().output_bytes > printed + 1_000
        });
    }
    assert_eq!(terminal.exit_status(), None);
    assert!(views[1].0 > 0, "no view attached mid-stream");

    while read_some(&mut views) < views.len() {}
    for (offset, grid, _) in &views {
        assert_eq!(*offset, terminal.stats().output_bytes);
        assert_eq!(Some(Screen::of(&grid.emulator)), terminal.screen());
    }
}

#[test]
fn a_slow_view_makes_the_program_wait() {
    let terminal = spawn(&["yes"]);
    let view = terminal.attach();
    let printed = || terminal.stats().output_bytes;
    eventually("the view to fall behind", || {
        view.output.pending() >= HIGH_WATERMARK
    });
    std::thread::sleep(Duration::from_millis(100));
    let held = printed();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(printed(), held, "output kept flowing");
    assert!(view.output.pending() < HIGH_WATERMARK + 64 * 1024);

    view.output.recv(HIGH_WATERMARK / 2, LONG);
    eventually("output to resume", || printed() > held);

    eventually("the view to fall behind again", || {
        view.output.pending() >= HIGH_WATERMARK
    });
    let held = printed();
    drop(view);
    eventually("output to run free", || {
        printed() > held + 4 * HIGH_WATERMARK as u64
    });
}

#[test]
fn a_held_back_program_can_still_be_ended() {
    let terminal = spawn(&["yes"]);
    let view = terminal.attach();
    eventually("the view to fall behind", || {
        view.output.pending() >= HIGH_WATERMARK
    });
    let status = terminal.terminate(LONG);
    assert!(matches!(status, ExitStatus::Signal(_)), "{status:?}");
}

/// A program that prints queries and never reads its input must not freeze
/// its terminal.
#[test]
fn unread_answers_do_not_block_output() {
    let queries = [&b"\x1b[6n".repeat(5_000)[..], b"\r\nall printed"].concat();
    let (_dir, path) = fixture("queries", &queries);
    let terminal = spawn(&["sh"]);
    let line = format!("stty raw -echo; cat {path}; sleep 60\r");
    terminal.write_input(line.as_bytes()).expect("input");
    eventually("all output", || shows(&terminal, "all printed"));

    let full = terminal.write_input(&[b'x'; 10_000]);
    assert!(matches!(full, Err(PtyError::InputStalled)), "{full:?}");
}

#[test]
fn terminate_kills_a_program_that_ignores_the_hangup() {
    let terminal = spawn(&["sh"]);
    terminal
        .write_input(b"trap '' HUP; echo tr''apped\r")
        .expect("input");
    eventually("the trap", || shows(&terminal, "trapped"));
    let status = terminal.terminate(Duration::from_millis(200));
    assert!(matches!(status, ExitStatus::Signal(_)), "{status:?}");
}

#[test]
fn dropping_a_terminal_ends_its_program() {
    let terminal = spawn(&["sleep", "600"]);
    let pid = Pid::from_raw(terminal.pid() as i32).expect("pid");
    assert!(test_kill_process(pid).is_ok());
    drop(terminal);
    eventually("the program to go", || test_kill_process(pid).is_err());
}

#[test]
fn a_background_child_does_not_keep_the_terminal_open() {
    let terminal = spawn(&["sh"]);
    terminal.write_input(b"sleep 3 &\rexit\r").expect("input");
    assert_eq!(
        terminal.wait(Duration::from_secs(2)),
        Some(ExitStatus::Code(0))
    );
}

/// Closing must not type anything: a newline can accept a prompt.
#[test]
fn closing_a_terminal_types_nothing() {
    let (_dir, path) = fixture("typed", b"");
    let terminal = spawn(&["sh"]);
    let line = format!("trap '' HUP; read answer; echo typed >> {path}; exit\r");
    terminal.write_input(line.as_bytes()).expect("input");
    eventually("the prompt", || terminal.stats().output_bytes > 0);
    std::thread::sleep(Duration::from_millis(300));
    terminal.terminate(Duration::from_millis(300));
    drop(terminal);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(std::fs::read(&path).expect("fixture"), b"");
}
