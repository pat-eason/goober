//! What a child of the engine gets, and how it ends.

mod common;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::{PATIENCE, temp_dir};
use goober_engine::spawn::{Child, Environment, Program, SpawnError, Stream};
use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use nix::sys::signal::{Signal, kill};
use nix::sys::stat::fstat;
use nix::unistd::Pid;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;
use tokio::time::timeout;

const SHELL: &str = "/bin/sh";

fn script(text: &str) -> Program {
    Program::new(SHELL, Environment::new())
        .args(["-c", text])
        .stdout(Stream::Pipe)
}

/// Everything the child writes to its standard output.
async fn output(child: &mut Child) -> String {
    let mut text = String::new();
    let mut stdout = child.stdout.take().expect("a pipe");
    let read = timeout(PATIENCE, stdout.read_to_string(&mut text)).await;
    read.expect("the child ends").expect("reads");
    text
}

async fn run(program: Program) -> String {
    let mut child = program.spawn().expect("starts");
    let text = output(&mut child).await;
    child.wait().await.expect("waits");
    text
}

/// Whether the process is there, running or not yet reaped.
fn exists(pid: i32) -> bool {
    kill(Pid::from_raw(pid), None).is_ok()
}

async fn wait_until_gone(pid: i32) {
    let gone = async {
        while exists(pid) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(PATIENCE, gone).await.expect("the process is gone");
}

// Descriptors

/// Descriptors that a child asks about. More than this test opens.
const DESCRIPTORS: i32 = 400;

const LISTING: &str = "descriptors:";

/// Not a test. A child that lists what it has been given.
///
/// It asks the kernel about each number. The names in `/dev/fd` would be
/// simpler, but when several processes look at them at once macOS sometimes
/// says that an open one is not there.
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
    writeln!(std::io::stdout(), "\n{found}").expect("writes");
}

const LISTER: [&str; 4] = ["--exact", "list_descriptors", "--ignored", "-q"];

/// What a child found beside its standard descriptors.
fn beyond_standard(output: &str) -> Vec<String> {
    let listing = output.lines().find_map(|line| line.strip_prefix(LISTING));
    let found = listing.unwrap_or_else(|| panic!("no listing: {output}"));
    let mut found: Vec<_> = found.split_whitespace().map(str::to_owned).collect();
    let other = found.split_off(3);
    let standard = found.iter().zip(["0=", "1=", "2="]);
    assert!(
        standard
            .into_iter()
            .all(|(it, number)| it.starts_with(number)),
        "{output}"
    );
    other
}

fn unmark(file: &impl AsFd) {
    // Clears the only flag there is, FD_CLOEXEC.
    fcntl(file, FcntlArg::F_SETFD(FdFlag::empty())).expect("unmarks");
}

/// Connections are accepted as fast as they come while children start. Half of
/// those accepted stay the way the kernel hands them out: not marked to be
/// closed on exec. That is the moment between `accept` and the mark, made as
/// long as the test. So is the listener, and so are files the engine may open.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accept_spawn_no_leak() {
    const CHILDREN: usize = 1_000;
    const AT_ONCE: usize = 8;
    let dir = temp_dir();
    let path = dir.path().join("s");
    let listener = UnixListener::bind(&path).expect("binds");
    unmark(&listener);
    let log = File::create(dir.path().join("log")).expect("creates");
    unmark(&log);

    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(AtomicUsize::new(0));
    let (stopping, count) = (Arc::clone(&stop), Arc::clone(&accepted));
    let accepting = tokio::spawn(async move {
        // The last few stay open, so that there is always something to leak.
        let mut open = std::collections::VecDeque::new();
        while !stopping.load(Ordering::Relaxed) {
            let (socket, _) = listener.accept().await.expect("accepts");
            if count.fetch_add(1, Ordering::Relaxed).is_multiple_of(2) {
                unmark(&socket);
            }
            open.push_back(socket);
            if open.len() > 32 {
                open.pop_front();
            }
        }
    });
    let stopping = Arc::clone(&stop);
    let connecting = thread::spawn(move || {
        while !stopping.load(Ordering::Relaxed) {
            // Refused while too many are waiting to be accepted.
            let _ = UnixStream::connect(&path);
        }
    });
    while accepted.load(Ordering::Relaxed) < 100 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }

    // A process started in the usual way does get them. If it did not, the
    // rest of this test would prove nothing.
    let lister = std::env::current_exe().expect("this binary");
    let mut usual = std::process::Command::new(&lister);
    let listing = usual.args(LISTER).output().expect("runs").stdout;
    let leaked = beyond_standard(&String::from_utf8_lossy(&listing));
    let sockets = leaked.iter().filter(|it| it.ends_with("socket")).count();
    assert!(sockets > 1, "the listener and a connection: {leaked:?}");
    assert!(leaked.len() > sockets, "and the log: {leaked:?}");

    // At least so many children, and more on a machine that is slow to accept,
    // until there was a connection for each.
    let before = accepted.load(Ordering::Relaxed);
    let started = Arc::new(AtomicUsize::new(0));
    let mut children = tokio::task::JoinSet::new();
    for _ in 0..AT_ONCE {
        let (lister, started) = (lister.clone(), Arc::clone(&started));
        let accepted = Arc::clone(&accepted);
        children.spawn(async move {
            while started.fetch_add(1, Ordering::Relaxed) < CHILDREN
                || accepted.load(Ordering::Relaxed) - before < CHILDREN
            {
                let program = Program::new(&lister, Environment::new());
                let listing = run(program.args(LISTER).stdout(Stream::Pipe)).await;
                assert_eq!(beyond_standard(&listing), Vec::<String>::new());
            }
        });
    }
    while let Some(done) = children.join_next().await {
        done.expect("no child has more than its own");
    }
    let during = accepted.load(Ordering::Relaxed) - before;
    // Each of those that stopped had counted one it did not start.
    let started = started.load(Ordering::Relaxed) - AT_ONCE;
    println!("accept_spawn_no_leak: {started} children, {during} connections accepted meanwhile");
    assert!(started >= CHILDREN && during >= CHILDREN);

    stop.store(true, Ordering::Relaxed);
    connecting.join().expect("connects");
    accepting.abort();
}

// What a child is given

#[tokio::test]
async fn a_child_gets_the_environment_it_is_given() {
    let env = Environment::new()
        .set("GREETING", "hello = world")
        .expect("a plain variable");
    let program = Program::new("/usr/bin/env", env).stdout(Stream::Pipe);
    assert_eq!(run(program).await, "GREETING=hello = world\n");

    assert!(std::env::var_os("PATH").is_some());
    let env = Environment::new()
        .inherit(["PATH", "GOOBER_TEST_NOT_SET"])
        .expect("plain variables");
    let program = Program::new("/usr/bin/env", env).stdout(Stream::Pipe);
    let given = run(program).await;
    assert!(given.starts_with("PATH=") && given.lines().count() == 1);
}

#[test]
fn secrets_are_kept_out_of_the_environment() {
    for name in [
        "ANTHROPIC_API_KEY",
        "GITHUB_TOKEN",
        "db_password",
        "AWS_SECRET_ACCESS_KEY",
        "GOOBER_HOOK_TOKEN_2",
    ] {
        let refused = Environment::new().set(name, "canary").expect_err(name);
        assert_eq!(refused.code(), "secret_in_environment");
        assert!(!refused.to_string().contains("canary"));
    }
    for name in ["", "A=B"] {
        assert!(Environment::new().set(name, "x").is_err(), "{name:?}");
    }
    // The one exception. It is not shown either.
    let env = Environment::new()
        .set("GOOBER_HOOK_TOKEN", "canary")
        .expect("allowed");
    let program = Program::new(SHELL, env).args(["canary"]).dir("/canary");
    let printed = format!("{program:?}");
    assert!(printed.contains("GOOBER_HOOK_TOKEN"), "{printed}");
    assert!(!printed.contains("canary"), "{printed}");
}

#[tokio::test]
async fn arguments_are_passed_as_they_are() {
    let dir = temp_dir();
    let trap = dir.path().join("trap");
    let odd = format!("; touch {} $(id) `id` \"'\n*", trap.display());
    let program = Program::new("/bin/echo", Environment::new())
        .args([&odd])
        .stdout(Stream::Pipe);
    assert_eq!(run(program).await, format!("{odd}\n"));
    assert!(!trap.exists());
}

#[tokio::test]
async fn a_child_has_its_streams_and_directory() {
    let dir = temp_dir();
    let place = dir.path().canonicalize().expect("exists");
    assert_eq!(run(script("pwd")).await, "/\n");
    let there = run(script("pwd").dir(&place)).await;
    assert_eq!(there, format!("{}\n", place.display()));

    let mut cat = Program::new("/bin/cat", Environment::new())
        .stdin(Stream::Pipe)
        .stdout(Stream::Pipe)
        .spawn()
        .expect("starts");
    let mut stdin = cat.stdin.take().expect("a pipe");
    stdin.write_all(b"through").await.expect("writes");
    drop(stdin);
    assert_eq!(output(&mut cat).await, "through");
    assert!(cat.wait().await.expect("waits").success());

    // To a file, and reading nothing at all.
    let log = File::create(place.join("log")).expect("creates");
    let mut child = script("cat; echo out; echo err >&2")
        .stdout(Stream::File(log.try_clone().expect("copies").into()))
        .stderr(Stream::File(log.into()))
        .spawn()
        .expect("starts");
    assert!(child.wait().await.expect("waits").success());
    assert_eq!(
        fs::read_to_string(place.join("log")).expect("reads"),
        "out\nerr\n"
    );
}

#[tokio::test]
async fn what_cannot_start_is_an_error() {
    let code = |program: Program| program.spawn().expect_err("must fail").code();
    let plain = |path: &str| Program::new(path, Environment::new());
    assert_eq!(code(plain("sh")), "program_not_absolute");
    assert_eq!(code(plain("./sh")), "program_not_absolute");
    assert_eq!(code(plain("/nonexistent")), "spawn_failed");
    assert_eq!(code(plain("/etc/hosts")), "spawn_failed");
    let nowhere = plain(SHELL).dir("/nonexistent");
    assert_eq!(code(nowhere), "working_directory_missing");
    assert_eq!(code(plain(SHELL).args(["a\0b"])), "malformed_argument");
    let err = plain("/nonexistent").spawn().expect_err("must fail");
    assert!(matches!(err, SpawnError::System(..)), "{err}");
}

/// This process ignores SIGPIPE, as every Rust program does.
#[tokio::test]
async fn signals_are_back_to_normal() {
    let mut child = script("kill -PIPE $$; echo alive").spawn().expect("starts");
    assert_eq!(output(&mut child).await, "");
    let status = child.wait().await.expect("waits");
    assert_eq!(status.signal(), Some(Signal::SIGPIPE as i32));
}

/// A pseudo-terminal, as `goober-pty` will hand over.
#[tokio::test]
async fn a_child_can_run_in_a_terminal() {
    let pair = nix::pty::openpty(None, None).expect("a terminal");
    let device = nix::unistd::ttyname(&pair.slave).expect("its path");
    let mut child = script("echo to the terminal >/dev/tty; tty; ps -o tpgid=,pgid= -p $$")
        .terminal(&device)
        .spawn()
        .expect("starts");
    drop(pair.slave);
    let reading = tokio::task::spawn_blocking(move || {
        let mut text = Vec::new();
        // Ends with an error or with nothing once the child has gone.
        let _ = File::from(pair.master).read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let pid = child.id().to_string();
    assert!(child.wait().await.expect("waits").success());
    let text = timeout(PATIENCE, reading).await.expect("ends");
    let text = text.expect("reads");
    let lines: Vec<_> = text.lines().map(str::trim).collect();
    let device = device.display().to_string();
    assert_eq!(lines[..2], ["to the terminal", &device], "{text}");
    // It controls the terminal: its group is the one in the foreground.
    let groups: Vec<_> = lines[2].split_whitespace().collect();
    assert_eq!(groups, [&pid, &pid], "{text}");
}

// How it ends

/// A shell with a child that ignores what can be ignored, and says who it is
/// once it does.
const STUBBORN: &str = "sh -c 'trap \"\" TERM HUP INT; echo $$; while :; do sleep 0.05; done' &
    wait";

/// Start [`STUBBORN`] and return the pids of both once they run.
async fn stubborn() -> (Child, [i32; 2]) {
    let mut child = script(STUBBORN).spawn().expect("starts");
    let mut stdout = child.stdout.take().expect("a pipe");
    let mut line = Vec::new();
    while !line.ends_with(b"\n") {
        let byte = timeout(PATIENCE, stdout.read_u8()).await;
        line.push(byte.expect("in time").expect("a byte"));
    }
    let line = String::from_utf8(line).expect("digits");
    let pids = [child.id(), line.trim().parse().expect("a pid")];
    (child, pids)
}

#[tokio::test]
async fn stopping_a_child_stops_its_group() {
    let grace = Duration::from_millis(300);
    let (mut child, pids) = stubborn().await;
    let started = Instant::now();
    let status = child.stop(Signal::SIGTERM, grace).await.expect("stops");
    // The leader went at once; the other one got its time and then no more.
    assert_eq!(status.signal(), Some(Signal::SIGTERM as i32));
    assert!(started.elapsed() >= grace);
    assert!(!exists(pids[0]), "reaped");
    wait_until_gone(pids[1]).await;
    // It is over, and saying so again reaches nobody.
    child.signal(Signal::SIGKILL);
    assert_eq!(child.wait().await.expect("known"), status);

    // A group that does as it is told is not waited for any longer.
    let mut child = script("sleep 300 & sleep 300").spawn().expect("starts");
    let started = Instant::now();
    let stopped = child.stop(Signal::SIGTERM, PATIENCE).await;
    assert_eq!(
        stopped.expect("stops").signal(),
        Some(Signal::SIGTERM as i32)
    );
    assert!(started.elapsed() < PATIENCE / 2, "{:?}", started.elapsed());
}

#[tokio::test]
async fn a_group_ends_with_its_leader() {
    let mut child = script("sleep 300 & echo $!; exit 7")
        .spawn()
        .expect("starts");
    // `sleep` holds the pipe open. Waiting first is what ends it.
    let status = timeout(PATIENCE, child.wait()).await.expect("in time");
    assert_eq!(status.expect("waits").code(), Some(7));
    let left = output(&mut child).await;
    wait_until_gone(left.trim().parse().expect("a pid")).await;
}

#[tokio::test]
async fn dropping_a_child_ends_and_reaps_it() {
    let (child, pids) = stubborn().await;
    drop(child);
    for pid in pids {
        wait_until_gone(pid).await;
    }
}

/// Giving up on `wait`, as `select!` does, loses nothing.
#[tokio::test]
async fn waiting_can_be_given_up() {
    let held = script("read line; exit 3").stdin(Stream::Pipe);
    let mut child = held.spawn().expect("starts");
    for _ in 0..3 {
        let early = timeout(Duration::from_millis(10), child.wait()).await;
        assert!(early.is_err());
    }
    drop(child.stdin.take());
    let status = timeout(PATIENCE, child.wait()).await.expect("in time");
    assert_eq!(status.expect("waits").code(), Some(3));
}

/// Each one hears of its own end, however many end at the same time.
#[tokio::test(flavor = "multi_thread")]
async fn many_children_are_all_reaped() {
    let mut waiting = tokio::task::JoinSet::new();
    for number in 0..100 {
        waiting.spawn(async move {
            let program = script(&format!("exit {number}"));
            let mut child = program.spawn().expect("starts");
            let status = timeout(PATIENCE, child.wait()).await.expect("in time");
            assert_eq!(status.expect("waits").code(), Some(number));
            assert!(!exists(child.id()));
        });
    }
    while let Some(done) = waiting.join_next().await {
        done.expect("reaped");
    }
}
