//! Every line typed into `idle-fill --then-stream` starts or stops the stream.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

#[test]
fn lines_start_and_stop_the_stream() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_loadgen"))
        .args(["idle-fill", "--lines=1", "--then-stream=1000000"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("loadgen");
    let mut input = child.stdin.take().expect("stdin");
    let mut output = child.stdout.take().expect("stdout");
    let printed = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&printed);
    let reader = thread::spawn(move || {
        let mut buf = [0; 65_536];
        while let Ok(n @ 1..) = output.read(&mut buf) {
            counter.fetch_add(n, Ordering::Relaxed);
        }
    });
    let now = || printed.load(Ordering::Relaxed);
    // True as soon as anything comes, however little a slow machine manages.
    // False when nothing came for a while.
    let streams = || {
        let before = now();
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if now() > before {
                return true;
            }
            sleep(Duration::from_millis(5));
        }
        false
    };

    // Each change may take its time. What counts is that it comes.
    let becomes = |running: bool| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while streams() != running {
            assert!(Instant::now() < deadline, "still not running: {running}");
        }
    };

    // First its one line, which may be here already, and then nothing until it
    // is told to.
    let deadline = Instant::now() + Duration::from_secs(60);
    while now() == 0 {
        assert!(Instant::now() < deadline, "it printed nothing");
        sleep(Duration::from_millis(5));
    }
    becomes(false);
    for running in [true, false, true, false] {
        input.write_all(b"\n").expect("a line");
        becomes(running);
    }
    drop(input);
    assert!(child.wait().expect("exit").success());
    reader.join().expect("reader");
}
