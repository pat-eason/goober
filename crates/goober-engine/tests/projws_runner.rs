//! The engine's way of running git and setup commands, on its own.

mod common;

use std::fs::{self, File};
use std::io::Write;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use common::{PATIENCE, temp_dir};
use goober_engine::project_workspace_runner::{ChildRunner, Output, Run, StopWith};
use goober_engine::spawn::{Environment, Program};
use goober_worktree::{End, Finished, Job, NotStarted, Runner};
use nix::fcntl::{FcntlArg, FdFlag, fcntl};
use nix::sys::stat::fstat;
use tokio::net::UnixListener;
use tokio::sync::watch;

/// Run it as git is run, in an engine that is not ending.
async fn run(job: Job) -> Result<Finished, NotStarted> {
    let (_engine, stopping) = watch::channel(false);
    ChildRunner::new(stopping).run(job).await
}

/// How a setup command is run.
fn logged(program: Program, log: File) -> Run {
    Run {
        label: "test",
        program,
        input: Vec::new(),
        output: Output::Log {
            file: log,
            most: 1_000_000,
        },
        time: PATIENCE,
        stop_with: StopWith::HangUp,
        stop: Box::pin(std::future::pending()),
    }
}

fn shell(script: &str) -> Job {
    Job {
        label: "test",
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        inherit: &["PATH"],
        set: Vec::new(),
        dir: "/".into(),
        input: Vec::new(),
        most: 1_000_000,
        time: PATIENCE,
        long: false,
    }
}

/// Descriptors that a child asks about. More than this test opens.
const DESCRIPTORS: i32 = 400;

const LISTING: &str = "descriptors:";

/// Not a test. A child that lists what it has been given.
#[test]
#[ignore = "started by another test"]
#[allow(unsafe_code)]
fn list_descriptors() {
    let mut found = String::from(LISTING);
    for number in 0..DESCRIPTORS {
        // SAFETY: only asked about. It is an error if it is not open.
        let fd = unsafe { BorrowedFd::borrow_raw(number) };
        if fstat(fd).is_ok() {
            found.push_str(&format!(" {number}"));
        }
    }
    writeln!(std::io::stdout(), "\n{found}").expect("writes");
}

fn listed(text: &str) -> &str {
    let line = text.lines().find_map(|line| line.strip_prefix(LISTING));
    line.unwrap_or_else(|| panic!("no listing: {text}"))
}

fn unmark(file: &impl AsFd) {
    // Clears the only flag there is, FD_CLOEXEC.
    fcntl(file, FcntlArg::F_SETFD(FdFlag::empty())).expect("unmarks");
}

/// Connections are accepted while git and setup commands start. None of the
/// children has the listener, a connection or a file of the engine's, though
/// half of them are open the way that a child usually inherits them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accept_spawn_no_leak_workspace() {
    const CHILDREN: usize = 200;
    let dir = temp_dir();
    let path = dir.path().join("s");
    let listener = UnixListener::bind(&path).expect("binds");
    unmark(&listener);
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(AtomicUsize::new(0));
    let (stopping, count) = (Arc::clone(&stop), Arc::clone(&accepted));
    let accepting = tokio::spawn(async move {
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

    let lister = std::env::current_exe().expect("this binary");
    let arguments = ["--exact", "list_descriptors", "--ignored", "-q"];
    // A process started in the usual way does get them. If it did not, the
    // rest of this test would prove nothing.
    let usual = std::process::Command::new(&lister).args(arguments).output();
    let usual = String::from_utf8(usual.expect("runs").stdout).expect("text");
    assert_ne!(listed(&usual), " 0 1 2");

    let before = accepted.load(Ordering::Relaxed);
    let started = Arc::new(AtomicUsize::new(0));
    let mut children = tokio::task::JoinSet::new();
    for task in 0..8 {
        let (lister, started) = (lister.clone(), Arc::clone(&started));
        let (accepted, log) = (
            Arc::clone(&accepted),
            dir.path().join(format!("log-{task}")),
        );
        children.spawn(async move {
            while started.fetch_add(1, Ordering::Relaxed) < CHILDREN
                || accepted.load(Ordering::Relaxed) - before < CHILDREN
            {
                // As git, with something to read, and as a setup command.
                let mut job = shell("");
                job.program.clone_from(&lister);
                job.args = arguments.map(Into::into).to_vec();
                job.input = b"something".to_vec();
                let done = run(job).await.expect("starts");
                let output = String::from_utf8(done.output).expect("text");
                assert_eq!(listed(&output), " 0 1 2");

                // In a folder that is open, as a setup is.
                let folder = File::open("/").expect("opens");
                let program = Program::new(&lister, Environment::new());
                let program = program.args(arguments).open_dir(folder.into());
                let log_file = File::create(&log).expect("creates");
                let done = logged(program, log_file).to_its_end().await;
                assert_eq!(done.expect("starts").end, End::Exited(Some(0)));
                let output = fs::read_to_string(&log).expect("reads");
                assert_eq!(listed(&output), " 0 1 2");
            }
        });
    }
    while let Some(done) = children.join_next().await {
        done.expect("no child has more than its own");
    }
    stop.store(true, Ordering::Relaxed);
    connecting.join().expect("connects");
    accepting.abort();
}

#[tokio::test]
async fn output_and_end() {
    let mut job = shell("cat; echo error >&2; exit 3");
    // More than a pipe holds, both ways.
    job.input = b"0123456789".repeat(50_000);
    let done = run(job).await.expect("starts");
    assert_eq!(done.end, End::Exited(Some(3)));
    assert_eq!(done.output.len(), 500_000);
    assert_eq!(done.errors, b"error\n");
    // One that does not read what it is given.
    let mut job = shell("exit 0");
    job.input = vec![b'x'; 5_000_000];
    let done = run(job).await.expect("starts");
    assert_eq!(done.end, End::Exited(Some(0)));
    let done = run(shell("kill -KILL $$")).await;
    assert_eq!(done.expect("starts").end, End::Exited(None));

    for change in [
        |job: &mut Job| job.program = "/nonexistent".into(),
        |job: &mut Job| job.program = "sh".into(),
        |job: &mut Job| job.dir = "/nonexistent".into(),
        |job: &mut Job| job.args = vec!["a\0b".into()],
        |job: &mut Job| job.set = vec![("API_TOKEN".into(), "x".into())],
    ] {
        let mut job = shell("true");
        change(&mut job);
        assert_eq!(run(job).await.expect_err("fails"), NotStarted);
    }
}

#[tokio::test]
async fn limits() {
    let endless = "while :; do echo 0123456789; done";
    let mut job = shell(endless);
    job.most = 10_000;
    let done = run(job).await.expect("starts");
    assert_eq!(done.end, End::TooMuchOutput);
    // What fits is kept, for whoever only needs the beginning.
    assert_eq!(done.output.len(), 10_000);
    // Just as much as it may, and one more.
    for (most, end) in [(11, End::Exited(Some(0))), (10, End::TooMuchOutput)] {
        let mut job = shell("echo 0123456789");
        job.most = most;
        assert_eq!(run(job).await.expect("starts").end, end);
    }
    // Errors are cut, and nothing is stopped because of them.
    let done = run(shell("yes | head -c 1000000 >&2")).await;
    let done = done.expect("starts");
    assert_eq!(
        (done.end, done.errors.len()),
        (End::Exited(Some(0)), 64 * 1024)
    );

    let mut job = shell(endless);
    job.most = usize::MAX;
    job.time = Duration::from_millis(300);
    assert_eq!(run(job).await.expect("starts").end, End::TimedOut);
}

/// Starting counts as well. A drive or a machine that is too slow for it is not
/// a folder that is gone.
#[test]
fn a_start_that_takes_too_long() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        // The one thread that starts programs has something else to do.
        let (release, released) = std::sync::mpsc::channel::<()>();
        let busy = tokio::task::spawn_blocking(move || released.recv());
        let mut job = shell("true");
        job.time = Duration::from_millis(50);
        let done = run(job).await.expect("no mistake of the caller");
        assert_eq!(done.end, End::TimedOut);
        drop(release);
        let _ = busy.await;
    });
}

/// When the engine ends, a job that can take minutes is stopped, and after that
/// none is started. A short one gets done: it is what cleaning up needs.
#[tokio::test]
async fn the_engine_is_ending() {
    let dir = temp_dir();
    let long = |script: &str| {
        let mut job = shell(script);
        job.long = true;
        job
    };
    let (engine, stopping) = watch::channel(false);
    let runner = ChildRunner::new(stopping);
    let started = dir.path().join("started");
    let script = format!(
        "trap 'echo cleaned; exit' TERM; echo >{}; while :; do sleep 0.05; done",
        started.display()
    );
    let running = runner.run(long(&script));
    let ending = async {
        while !started.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        engine.send_replace(true);
    };
    let (done, ()) = tokio::join!(running, ending);
    let done = done.expect("starts");
    assert_eq!(
        (done.end, done.output),
        (End::Stopped, b"cleaned\n".to_vec())
    );

    let marker = dir.path().join("marker");
    let touch = format!("echo >{}", marker.display());
    let done = runner.run(long(&touch)).await.expect("is no error");
    assert_eq!(done.end, End::Stopped);
    assert!(!marker.exists());
    let done = runner.run(shell(&touch)).await.expect("starts");
    assert_eq!(done.end, End::Exited(Some(0)));
    assert!(marker.exists());
}

/// A daemon that a program leaves behind holds the pipe, and nobody waits for
/// it.
#[tokio::test]
async fn a_daemon_keeps_nobody_waiting() {
    let dir = temp_dir();
    let pid = dir.path().join("pid");
    // `set -m` gives it a group of its own, which nobody ends but this test.
    let script = format!("set -m; sleep 600 & echo $! >{}; echo done", pid.display());
    let started = Instant::now();
    let done = run(shell(&script)).await.expect("starts");
    assert_eq!(
        (done.end, done.output),
        (End::Exited(Some(0)), b"done\n".to_vec())
    );
    let pid = fs::read_to_string(&pid).expect("reads");
    let pid = nix::unistd::Pid::from_raw(pid.trim().parse().expect("a pid"));
    nix::sys::signal::kill(pid, nix::sys::signal::Signal::SIGKILL).expect("still runs");
    assert!(started.elapsed() < Duration::from_secs(600));
}
