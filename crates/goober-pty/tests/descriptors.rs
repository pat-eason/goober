//! Which descriptors terminals hold, and who else gets them. Alone in its file
//! because descriptors belong to the whole process.

use std::fs;
use std::os::fd::BorrowedFd;
use std::process::Command;
use std::time::{Duration, Instant};

use goober_pty::raise_nofile;
use rustix::io::FdFlags;

#[path = "../src/testing.rs"]
mod testing;

use testing::spawn;

const LONG: Duration = Duration::from_secs(180);

/// The master, and the program's side that keeps unread output alive.
const PER_TERMINAL: usize = 2;

/// Prints the descriptors a program starts with.
const LIST_OPEN: &str = r#"print join(" ", grep { -e "/dev/fd/$_" } 0..255)"#;

/// Descriptors this process has open, always counting the one for the listing.
fn open() -> usize {
    fs::read_dir("/dev/fd").expect("/dev/fd").count()
}

/// Terminals let go of their descriptors on a thread of their own.
#[track_caller]
fn settles_at(expected: usize) {
    let deadline = Instant::now() + LONG;
    while open() != expected {
        assert!(Instant::now() < deadline, "{} not {expected}", open());
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Marks what this process was itself started with as not to be passed on. A
/// build runner may leave files of its own open in every program it starts, and
/// the launcher of these tests closes none of them. The engine's does:
/// `goober-engine/src/spawn.rs`.
#[allow(unsafe_code)]
fn keep_what_the_runner_left_open() {
    for entry in fs::read_dir("/dev/fd").expect("/dev/fd") {
        let name = entry.expect("an entry").file_name();
        let fd: i32 = name.to_str().expect("a number").parse().expect("a number");
        if fd > 2 {
            // SAFETY: the test has not opened anything yet and closes nothing
            // here, so the number names the same file until the flag is set.
            let file = unsafe { BorrowedFd::borrow_raw(fd) };
            let _ = rustix::io::fcntl_setfd(file, FdFlags::CLOEXEC);
        }
    }
}

/// What a program started by this process, but not on a terminal, inherits.
fn inherited() -> Vec<u8> {
    let listing = Command::new("/bin/ls").arg("/dev/fd").output();
    listing.expect("ls").stdout
}

#[test]
fn every_descriptor_is_accounted_for() {
    raise_nofile().expect("raise the limit");
    keep_what_the_runner_left_open();
    let before = open();
    let inherited_before = inherited();

    for _ in 0..5 {
        let mut running: Vec<_> = (0..20).map(|_| spawn(&["cat"]).expect("spawn")).collect();
        assert_eq!(open(), before + 20 * PER_TERMINAL);

        for _ in 0..20 {
            let failed = spawn(&["no-such-program"]);
            assert_eq!(failed.err().map(|err| err.code()), Some("io"));
        }
        assert_eq!(open(), before + 20 * PER_TERMINAL, "a failed spawn leaks");

        // No program gets a descriptor of any terminal but its own.
        let listing = spawn(&["perl", "-e", LIST_OPEN]).expect("spawn");
        assert!(listing.wait(LONG).is_some());
        let screen = listing.screen().expect("live grid").text().join(" ");
        assert_eq!(screen.trim(), "0 1 2");
        assert_eq!(inherited(), inherited_before);
        drop(listing);

        for terminal in running.drain(10..) {
            terminal.terminate(LONG);
        }
        settles_at(before + 10 * PER_TERMINAL);
        drop(running);
        settles_at(before);
    }

    // Once the program has ended, only the master is left.
    let ended: Vec<_> = (0..10).map(|_| spawn(&["true"]).expect("spawn")).collect();
    assert!(ended.iter().all(|terminal| terminal.wait(LONG).is_some()));
    settles_at(before + ended.len());
    drop(ended);
    settles_at(before);
}
