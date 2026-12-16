//! What a program on a terminal inherits from the engine, and who may signal
//! it.

mod common;
mod terminal;

use std::collections::VecDeque;
use std::io::Write;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use common::{PATIENCE, play_the_engine, temp_dir, wait_for};
use goober_engine::spawn::{Environment, Program};
use goober_engine::{AppOrigin, Registry};
use goober_protocol::message::{Empty, ErrorBody};
use goober_pty::{End, ExitStatus, GridMode, Pty, TermSize, Terminal};
use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use nix::sys::stat::fstat;
use serde_json::json;
use terminal::{App, MUCH, start_as};

/// Descriptors that a program asks about. More than the engine here has open.
const DESCRIPTORS: i32 = 400;

const LISTING: &str = "descriptors:";

/// Not a test. A program that lists what it has been given.
#[test]
#[ignore = "started by another test"]
#[allow(unsafe_code)]
fn list_descriptors() {
    let mut found = String::from(LISTING);
    for number in 0..DESCRIPTORS {
        // SAFETY: only asked about. It is an error if it is not open.
        let fd = unsafe { BorrowedFd::borrow_raw(number) };
        if let Ok(stat) = fstat(fd) {
            let socket = stat.st_mode & libc::S_IFMT == libc::S_IFSOCK;
            let kind = if socket { "socket" } else { "other" };
            found.push_str(&format!(" {number}={kind}"));
        }
    }
    writeln!(std::io::stdout(), "\n{found} .").expect("writes");
}

const LISTER: [&str; 4] = ["--exact", "list_descriptors", "--ignored", "-q"];

fn listing(output: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(output);
    let line = text.lines().find_map(|line| line.strip_prefix(LISTING))?;
    Some(line.strip_suffix(" .")?.trim().to_owned())
}

fn unmark(file: &impl AsFd) {
    // Clears the only flag there is, FD_CLOEXEC.
    fcntl(file, FcntlArg::F_SETFD(FdFlag::empty())).expect("unmarks");
}

/// Not a test. The engine, with a second listener that accepts connections as
/// fast as they come. Neither the listener nor half of the connections are
/// marked to be closed on exec: the moment between `accept` and the mark, made
/// as long as the test.
#[test]
#[ignore = "started by another test"]
fn busy_engine_process() {
    play_the_engine(|context, registry| {
        terminal::add_methods(context, registry);
        accept_all_the_time(registry);
    });
}

fn accept_all_the_time(registry: &mut Registry) {
    // Goes with the test's own directory.
    let dir = std::env::var_os("GOOBER_DATA_DIR").expect("a directory");
    let path = PathBuf::from(dir).join("s");
    let listener = UnixListener::bind(&path).expect("binds");
    unmark(&listener);
    let accepted = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&accepted);
    thread::spawn(move || {
        // The last few stay open, so that there is always something to leak.
        let mut open = VecDeque::new();
        loop {
            let (socket, _) = listener.accept().expect("accepts");
            if count.fetch_add(1, Ordering::Relaxed).is_multiple_of(2) {
                unmark(&socket);
            }
            open.push_back(socket);
            if open.len() > 32 {
                open.pop_front();
            }
        }
    });
    thread::spawn(move || {
        loop {
            // Refused while too many are waiting to be accepted.
            let _ = UnixStream::connect(&path);
        }
    });
    registry.method("test.accepted", move |_: AppOrigin, _: Empty| {
        let accepted = accepted.load(Ordering::Relaxed);
        async move { Ok::<_, ErrorBody>(accepted) }
    });
    registry.method("test.usual_child", |_: AppOrigin, _: Empty| async {
        let lister = std::env::current_exe().expect("this binary");
        let mut usual = std::process::Command::new(lister);
        let output = usual.args(LISTER).output().expect("runs").stdout;
        Ok::<_, ErrorBody>(listing(&output))
    });
}

#[test]
fn terminal_spawn_through_helper() {
    const SPAWNS: usize = 300;
    const AT_ONCE: usize = 10;
    let engine = start_as("busy_engine_process", temp_dir(), |_| {});
    let mut app = App::enter(&engine);
    let accepted = |app: &mut App| {
        let count = app.call("test.accepted", json!({}));
        count.as_u64().expect("a number") as usize
    };
    wait_for("connections", || (accepted(&mut app) > 100).then_some(()));

    // A process started in the usual way does get them. If it did not, the
    // rest of this test would prove nothing.
    let usual = app.call("test.usual_child", json!({}));
    let sockets = usual.as_str().expect("a listing").matches("socket").count();
    assert!(sockets > 1, "the listener and a connection: {usual}");

    // The engine's own socket is busy as well.
    let stop = Arc::new(AtomicBool::new(false));
    let knocking = {
        let (stop, socket) = (Arc::clone(&stop), engine.run_dir().join("engine.sock"));
        thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let _ = UnixStream::connect(&socket);
                thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let lister = std::env::current_exe().expect("this binary");
    let mut argv = vec![lister.to_str().expect("text")];
    argv.extend(LISTER);
    let before = accepted(&mut app);
    let mut started = 0;
    while started < SPAWNS || accepted(&mut app) - before < SPAWNS {
        let running: Vec<_> = (0..AT_ONCE).map(|_| app.spawn(&argv)).collect();
        started += running.len();
        for id in running {
            let view = app.attach(&id, MUCH);
            app.read_until(view, |seen| seen.ended);
            let seen = app.views.remove(&view).expect("a view");
            // What it printed before this attached is in the snapshot.
            let found = String::from_utf8_lossy(&seen.bytes).into_owned();
            let found = found.split_once(LISTING).expect("a listing").1;
            let found = found.split_once(" .").expect("all of it").0.trim();
            assert_eq!(found, "0=other 1=other 2=other");
            app.call("terminal.close", json!({ "id": id }));
        }
    }
    let during = accepted(&mut app) - before;
    println!("terminal_spawn_through_helper: {started} programs, {during} connections meanwhile");
    stop.store(true, Ordering::Relaxed);
    knocking.join().expect("knocks");
}

fn host(program: &str, args: &[&str]) -> Terminal {
    let env = Environment::new()
        .set("PATH", "/usr/bin:/bin")
        .expect("plain");
    let pty = Pty::open(TermSize::new(80, 24)).expect("a terminal");
    Program::new(program, env)
        .args(args)
        .host(pty, GridMode::ScreenOnly)
        .expect("starts")
}

/// The terminal's thread collects a program while others signal it. Before each
/// signal the engine's code checks that the number still belongs to its child,
/// in builds like this one, and panics if not.
#[test]
fn no_program_is_signalled_after_it_was_collected() {
    for round in 0..60 {
        let terminal = host("/bin/sh", &["-c", "exit 3"]);
        thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    while terminal.exit_status().is_none() {
                        terminal.end(if round % 2 == 0 {
                            End::HangUp
                        } else {
                            End::Kill
                        });
                    }
                    // And once more when it is known to be over.
                    terminal.end(End::Kill);
                });
            }
        });
        let status = terminal.wait(PATIENCE).expect("an end");
        let signal = if round % 2 == 0 { "SIGHUP" } else { "SIGKILL" };
        let expected = [ExitStatus::Code(3), ExitStatus::Signal(signal.to_owned())];
        assert!(expected.contains(&status), "{status:?}");
    }
}

#[test]
fn a_terminal_controls_the_program_on_it() {
    // Without a shell before it: many take the terminal by themselves.
    let script = "open T, '>', '/dev/tty' or die; print T \"through tty\\n\"; close T; \
                  exec '/bin/ps', '-o', 'pid=,pgid=,tpgid=', '-p', $$";
    let terminal = host("/usr/bin/perl", &["-e", script]);
    assert_eq!(terminal.wait(PATIENCE), Some(ExitStatus::Code(0)));
    let text = terminal.screen().expect("a screen").text();
    assert_eq!(text[0], "through tty");
    let pid = terminal.pid().to_string();
    let groups: Vec<_> = text[1].split_whitespace().collect();
    assert_eq!(groups, [&pid, &pid, &pid], "{text:?}");
}

#[test]
fn what_cannot_start_on_a_terminal_is_an_error() {
    let open = || fs_descriptors();
    let before = open();
    for path in ["/nonexistent", "/etc/hosts"] {
        let pty = Pty::open(TermSize::new(80, 24)).expect("a terminal");
        let failed = Program::new(path, Environment::new()).host(pty, GridMode::ScreenOnly);
        let code = failed.err().map(|err| err.code());
        assert_eq!(code, Some("spawn_failed"), "{path}");
    }
    wait_for("the descriptors to be closed", || {
        (open() <= before).then_some(())
    });
}

fn fs_descriptors() -> usize {
    std::fs::read_dir("/dev/fd").expect("lists").count()
}
