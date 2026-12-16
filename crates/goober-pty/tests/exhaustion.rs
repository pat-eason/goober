//! Descriptor exhaustion. Alone in its file because the limit applies to the
//! whole process.

use std::fs::File;
use std::time::Duration;

use goober_pty::{CommandSpec, GridMode, PtyError, TermSize, Terminal, raise_nofile};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// Room for more than 20 terminals with two descriptors each.
const LIMIT: u64 = 64;

fn spawn() -> Result<Terminal, PtyError> {
    let command = CommandSpec {
        argv: vec!["/bin/cat".into()],
        env: vec![],
        cwd: "/".into(),
    };
    Terminal::spawn(&command, TermSize::new(80, 24), GridMode::ScreenOnly)
}

#[test]
fn pty_exhaustion() {
    let limit = |current| Rlimit {
        current: Some(current),
        maximum: getrlimit(Resource::Nofile).maximum,
    };
    setrlimit(Resource::Nofile, limit(LIMIT)).expect("lower the limit");

    let mut terminals = Vec::new();
    let err = loop {
        match spawn() {
            Ok(terminal) => terminals.push(terminal),
            Err(err) => break err,
        }
        assert!(terminals.len() < LIMIT as usize, "the limit had no effect");
    };
    assert_eq!(err.code(), "pty_unavailable", "{err}");
    assert!(matches!(err, PtyError::Unavailable(_)));
    assert!(terminals.len() > 20, "only {} terminals", terminals.len());

    // A spawn can run out at any step. Take the last descriptors one by one so
    // that each step gets its turn to fail.
    let mut taken = Vec::new();
    while let Ok(file) = File::open("/dev/null") {
        taken.push(file);
        assert_eq!(spawn().err().map(|err| err.code()), Some("pty_unavailable"));
    }
    assert!(taken.len() >= 2, "the first failure left no descriptors");
    drop(taken);

    // The terminals that exist are unharmed, and closing one makes room.
    terminals[0].write_input(b"still here\r").expect("input");
    let closed = terminals.pop().expect("a terminal");
    closed.terminate(Duration::from_secs(5));
    drop(closed);
    std::thread::sleep(Duration::from_millis(200));
    terminals.push(spawn().expect("room after closing one"));
    let screen = terminals[0].screen().expect("live grid");
    assert_eq!(screen.text()[0], "still here");

    // Raising the limit is what prevents all this.
    setrlimit(Resource::Nofile, limit(LIMIT)).expect("lower the limit");
    let raised = raise_nofile().expect("raise");
    assert_eq!(raised.before, Some(LIMIT));
    assert_eq!(raised.after, Some(10_240));
    for _ in 0..30 {
        terminals.push(spawn().expect("room after raising"));
    }

    // It never lowers a limit that is already higher.
    setrlimit(Resource::Nofile, limit(20_000)).expect("raise by hand");
    let kept = raise_nofile().expect("raise");
    assert_eq!((kept.before, kept.after), (Some(20_000), Some(20_000)));
}
