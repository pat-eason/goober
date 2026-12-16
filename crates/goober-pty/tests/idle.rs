//! Idle terminals cost no CPU. Alone in its file because the system counts for
//! the whole process.

use std::time::Duration;

use goober_pty::{CommandSpec, GridMode, TermSize, Terminal, raise_nofile};
use nix::sys::resource::{UsageWho, getrusage};

/// Few enough to leave pseudo-terminals for others: macOS has 511 for everyone.
const TERMINALS: usize = 40;

/// How often a thread of this process has stopped running, which is at least
/// how often one was woken. Unlike CPU time this does not depend on the
/// machine. macOS counts a thread that goes to sleep as involuntary.
fn switches() -> i64 {
    let usage = getrusage(UsageWho::RUSAGE_SELF).expect("usage");
    usage.voluntary_context_switches() + usage.involuntary_context_switches()
}

#[test]
fn no_thread_of_an_idle_terminal_wakes_up() {
    raise_nofile().expect("raise the limit");
    let command = CommandSpec {
        argv: vec!["/bin/cat".into()],
        env: vec![],
        cwd: "/".into(),
    };
    let terminals: Vec<_> = (0..TERMINALS)
        .map(|_| {
            Terminal::spawn(&command, TermSize::new(80, 24), GridMode::ScreenOnly).expect("spawn")
        })
        .collect();

    // The first rounds may still see threads start. A thread that wakes up
    // even once in two seconds is seen in every round.
    let mut woken = Vec::new();
    for _ in 0..10 {
        let before = switches();
        std::thread::sleep(Duration::from_secs(2));
        woken.push(switches() - before);
        if woken.last() < Some(&(TERMINALS as i64 / 2)) {
            assert!(terminals.iter().all(|t| t.exit_status().is_none()));
            return;
        }
    }
    panic!("threads woke up this often in two seconds: {woken:?}");
}
