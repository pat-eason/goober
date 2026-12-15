//! Who can open what the engine makes, and what its children make. The first is
//! for the user alone, whatever file mode mask the engine was started with. The
//! second is the user's own business.

mod common;
mod delivery;
#[path = "../../goober-store/tests/common/watch.rs"]
mod watch;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Instant;

use common::{Engine, PATIENCE, data_dir, temp_dir};
use delivery::{Follower, start_under};
use nix::sys::signal::Signal;
use serde_json::json;
use watch::{Seen, Watch};

/// One thread each. The first is for the socket, whose mode is settled in two
/// steps with nothing but a few system calls between them.
const CLOSELY: [&[&str]; 2] = [
    &["run/engine.new"],
    &[
        "",
        "run",
        "run/token.new",
        "run/token",
        "run/engine.sock",
        "goober.db",
        "goober.db-wal",
        "goober.db-shm",
        "goober.db-journal",
    ],
];

/// Everything the engine does with files: a first start, writing, a purge, a
/// stop, a start on what is there, a crash, and a start after that.
fn whole_life(mask: &str) -> Seen {
    let dir = temp_dir();
    let watch = Watch::start(&data_dir(&dir), &CLOSELY);

    let engine = start_under(mask, dir);
    let mut client = Follower::enter(&engine);
    client.append(200);
    let text = client.call("test.write_text", json!({"text": "to be purged"}));
    assert_eq!(client.call("test.purge_text", json!({"text": text})), true);
    let dir = end(engine, Signal::SIGTERM);

    let engine = start_under(mask, dir);
    Follower::enter(&engine).append(50);
    let dir = end(engine, Signal::SIGKILL);

    let engine = start_under(mask, dir);
    Follower::enter(&engine).append(50);
    let _dir = end(engine, Signal::SIGTERM);
    watch.assert_private()
}

fn end(engine: Engine, signal: Signal) -> tempfile::TempDir {
    engine.signal(signal);
    engine.wait().1
}

#[test]
fn modes_of_the_engines_files() {
    for mask in ["000", "022"] {
        // A check that is too slow to see the socket between its two steps
        // would prove nothing about that moment. So it goes on until it has
        // seen it a few times.
        let started = Instant::now();
        let (mut lives, mut caught) = (0, 0);
        while caught < 3 {
            let seen = whole_life(mask);
            lives += 1;
            for name in [
                "",
                "run",
                "run/lock",
                "run/token",
                "run/engine.new",
                "run/engine.sock",
                "goober.db",
                "goober.db-wal",
                "goober.db-shm",
            ] {
                assert!(seen.contains_key(name), "{name:?} is not in {seen:?}");
            }
            assert_eq!(seen["run/engine.sock"].iter().max(), Some(&0o600));
            caught += usize::from(seen["run/engine.new"].contains(&0o700));
            assert!(
                started.elapsed() < PATIENCE * 4,
                "the new socket was seen {caught} times in {lives} rounds"
            );
        }
        println!("modes_of_the_engines_files: mask {mask}, {lives} rounds");
    }
}

/// `--daemonize` also makes a directory and a file for the log.
#[test]
fn modes_of_a_detached_engines_files() {
    for mask in ["000", "022"] {
        let dir = temp_dir();
        let data = data_dir(&dir);
        let watch = Watch::start(&data, &[&["logs", "logs/engine.log"]]);
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", "umask \"$0\"; exec \"$@\"", mask])
            .args([common::ENGINE, "--daemonize"])
            .env("GOOBER_DATA_DIR", &data)
            .output()
            .expect("runs");
        let ready: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
        let pid = nix::unistd::Pid::from_raw(ready["pid"].as_i64().expect("a pid") as i32);
        nix::sys::signal::kill(pid, Signal::SIGTERM).expect("stops");
        common::wait_for("the engine to end", || {
            nix::sys::signal::kill(pid, None).is_err().then_some(())
        });
        let seen = watch.assert_private();
        assert!(seen.contains_key("logs/engine.log"), "{seen:?}");
    }
}

fn mode(path: &Path) -> u32 {
    let found = fs::metadata(path).expect("exists");
    found.permissions().mode() & 0o777
}

#[test]
fn modes_of_what_a_child_makes() {
    for (mask, file, directory) in [("022", 0o644, 0o755), ("002", 0o664, 0o775)] {
        let engine = start_under(mask, temp_dir());
        let mut client = Follower::enter(&engine);
        for terminal in [false, true] {
            let place = temp_dir();
            let params = json!({"dir": place.path(), "terminal": terminal});
            assert_eq!(client.call("test.make_files", params), true);
            let made = |name: &str| mode(&place.path().join(name));
            let what = format!("mask {mask}, terminal {terminal}");
            assert_eq!(made("file"), file, "{what}");
            assert_eq!(made("directory"), directory, "{what}");
        }
    }
}
