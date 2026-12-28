//! Tests that run real programs on real pseudo-terminals.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, test_kill_process};

use crate::PtyError;
use crate::pty::{End, Pty};
use crate::screen::{Grid, Screen, TermSize};
use crate::stream::{HIGH_WATERMARK, OutputStream, Received};
use crate::terminal::{ATTACH_HISTORY, ExitStatus, Terminal};
use crate::testing;

/// Only to notice what hangs. A busy machine can take most of a minute for a
/// megabyte of output.
pub(crate) const LONG: Duration = Duration::from_secs(180);

pub(crate) fn spawn(argv: &[&str]) -> Terminal {
    testing::spawn(argv).expect("spawn")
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
fn a_terminal_needs_a_usable_size() {
    for (cols, rows) in [(0, 40), (1, 40), (80, 0)] {
        let refused = Pty::open(TermSize::new(cols, rows)).err();
        assert_eq!(refused.map(|err| err.code()), Some("invalid_size"));
    }
}

/// Without this, Backspace at a plain prompt takes one byte of a character.
#[test]
fn the_terminal_knows_that_input_is_utf8() {
    let terminal = spawn(&["stty", "-a"]);
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(0)));
    let printed = String::from_utf8(terminal.printed()).expect("text");
    let settings: Vec<_> = printed.split_whitespace().collect();
    assert!(settings.contains(&"iutf8"), "{printed}");
}

/// Counts how often it was woken.
#[derive(Default)]
struct Alarm(AtomicUsize);

impl Alarm {
    fn rings(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Wake for Alarm {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn async_code_is_woken_for_output_and_for_the_end() {
    let (output, end) = (Arc::<Alarm>::default(), Arc::<Alarm>::default());
    let (output_waker, end_waker) = (Waker::from(output.clone()), Waker::from(end.clone()));
    let mut for_output = Context::from_waker(&output_waker);
    let mut for_end = Context::from_waker(&end_waker);

    let terminal = spawn(&["cat"]);
    let view = terminal.attach().output;
    let mut ended = pin!(terminal.ended());
    for _ in 0..3 {
        assert!(ended.as_mut().poll(&mut for_end).is_pending());
    }
    assert!(view.poll_ready(&mut for_output, 8).is_pending());

    // Typed and printed back: 7 bytes are not enough, 14 are.
    terminal.write_input(b"one\r").expect("input");
    eventually("the first line", || view.pending() >= 10);
    assert_eq!(output.rings(), 1);
    assert!(view.poll_ready(&mut for_output, 8).is_ready());
    assert_eq!(end.rings(), 0);

    // The end wakes one who waits for more than there will ever be.
    assert!(view.poll_ready(&mut for_output, 1_000).is_pending());
    terminal.write_input(b"\x04").expect("end of input");
    eventually("the end", || output.rings() == 2 && end.rings() == 1);
    assert!(view.poll_ready(&mut for_output, 1_000).is_ready());
    let status = ended.as_mut().poll(&mut for_end);
    assert_eq!(status, Poll::Ready(ExitStatus::Code(0)));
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

/// Between the hangup and the kill nothing holds a program back, so that it can
/// end. One that does not want to must not fill the memory meanwhile.
#[test]
fn a_program_that_will_not_end_is_not_kept_for_a_slow_view() {
    let terminal = spawn(&["sh", "-c", "trap '' HUP; exec yes"]);
    let view = terminal.attach().output;
    eventually("the view to fall behind", || {
        view.pending() >= HIGH_WATERMARK
    });
    let before = terminal.stats().output_bytes;
    terminal.end(End::HangUp);
    eventually("much more output", || {
        terminal.stats().output_bytes > before + 8 * HIGH_WATERMARK as u64
    });
    assert!(view.pending() <= 2 * HIGH_WATERMARK + 4 * 1024);
    terminal.end(End::Kill);
    assert!(terminal.wait(LONG).is_some());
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
    let (_dir, path) = fixture("pid", b"");
    let terminal = spawn(&["sh"]);
    let input = format!("sleep 600 & echo $! >'{path}'; exit\r");
    terminal.write_input(input.as_bytes()).expect("input");
    assert_eq!(terminal.wait(LONG), Some(ExitStatus::Code(0)));
    let child = std::fs::read_to_string(path).expect("read the pid");
    let child = Pid::from_raw(child.trim().parse().expect("a pid")).expect("a pid");
    // Which also says that it was still there all the time.
    kill_process(child, Signal::KILL).expect("still runs");
}

#[test]
fn a_terminal_says_how_it_stands_with_its_program() {
    let terminal = spawn(&["sh", "-c", "read go; stty -icanon; exec sleep 600"]);
    let now = || terminal.line().expect("it runs");
    let first = now();
    assert!(first.by_line);
    assert_eq!(first.foreground.unsigned_abs(), terminal.pid());
    terminal.write_input(b"go\r").expect("input");
    eventually("each key to count", || !now().by_line);
    // Nobody reads these.
    terminal.write_input(b"abc").expect("input");
    eventually("the keys", || now().unread == 3);
    eventually("the echo to be taken", || !now().untaken);
    assert_eq!(now().device, first.device);
    {
        // Nothing is taken for as long as this is held.
        let _held = terminal.starve_reader();
        eventually("an echo that nobody takes", || {
            // That of the first one can still be taken by a read that had begun.
            terminal.write_input(b"d").expect("input");
            now().untaken
        });
    }

    let other = spawn(&["sleep", "600"]);
    assert_ne!(other.line().expect("it runs").device, first.device);
    terminal.end(End::Kill);
    assert!(terminal.wait(LONG).is_some());
    assert!(terminal.line().is_err(), "nobody can tell any more");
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

#[test]
fn a_new_title_wakes_whoever_waits_for_one() {
    let terminal = spawn(&["sh", "-c", r"read a; printf '\033]0;one\007'; read b"]);
    let calls = Arc::<Alarm>::default();
    let waker = Waker::from(Arc::clone(&calls));
    let mut cx = Context::from_waker(&waker);
    let mut next = pin!(terminal.next_title(None));
    assert_eq!(next.as_mut().poll(&mut cx), Poll::Pending);
    assert_eq!(next.as_mut().poll(&mut cx), Poll::Pending);
    terminal.write_input(b"\r").expect("input");
    eventually("a call", || calls.0.load(Ordering::SeqCst) == 1);
    let title = Some("one".to_owned());
    assert_eq!(next.as_mut().poll(&mut cx), Poll::Ready(title));
    // It is known now.
    let mut next = pin!(terminal.next_title(Some("one")));
    assert_eq!(next.as_mut().poll(&mut cx), Poll::Pending);
}
