//! Whether anything would be lost with a terminal that ends now.
//!
//! "Idle" is a promise: the user's shell waits for a command, and it is all that
//! runs in the terminal. Only then a terminal is closed without a question.
//! Whatever is not certain is [`Unknown`](TerminalActivity::Unknown).
//!
//! It is found out when somebody asks and forgotten after that. No log, event or
//! database has it. The facts are ids of processes and groups, counts, and the
//! state of the terminal. What a process is called, what it was started with and
//! what is in its environment is read by nothing here, and neither is the screen.

use std::io;
use std::time::Duration;

use goober_protocol::terminal::TerminalActivity;
use goober_pty::{End, Line};
use tokio::time::sleep;

use super::{Live, input};
use crate::process::{Build, Kernel, Progress};

/// How long a shell has to do nothing at all before its terminal is closed
/// without a question. On its way from the Return key to the program that it
/// starts, a shell can wait for a moment as well. This is a hundred times that.
const REST: Duration = Duration::from_millis(40);

/// How often to look again at a shell that is not at rest.
const LOOKS: u32 = 5;

/// How long what was typed last gets to have an effect.
const SETTLE: Duration = Duration::from_millis(300);

/// What a terminal was started for.
pub(super) enum Runs {
    /// The user's shell, with the program that it was when it started. None when
    /// that could not be read.
    Shell(Option<Build>),
    /// One program. While it runs, there is something to lose.
    Program,
    /// A coding tool, which has its own way of saying what it does.
    CodingRun,
}

impl Runs {
    /// The user's shell, which was just started. One that only looks for another
    /// and becomes that one, as `/bin/sh` does, is never idle.
    pub(super) fn shell(pid: u32) -> Self {
        Self::Shell(Kernel.build(pid as i32).ok())
    }
}

/// Where the facts about a shell come from. Tests put made-up ones here.
trait Facts {
    fn progress(&self) -> io::Result<Progress>;
    fn line(&self) -> io::Result<Line>;
    fn children(&self) -> io::Result<Vec<i32>>;
    /// All that are on the terminal with this number.
    fn session(&self, terminal: u32) -> io::Result<Vec<i32>>;
    fn build(&self) -> io::Result<Build>;
}

impl Facts for Live {
    fn progress(&self) -> io::Result<Progress> {
        Kernel.progress(self.pid())
    }

    fn line(&self) -> io::Result<Line> {
        self.terminal.line()
    }

    fn children(&self) -> io::Result<Vec<i32>> {
        Kernel.children(self.pid())
    }

    fn session(&self, terminal: u32) -> io::Result<Vec<i32>> {
        Kernel.session(self.pid(), terminal)
    }

    fn build(&self) -> io::Result<Build> {
        Kernel.build(self.pid())
    }
}

/// What one look at a terminal has found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Idle,
    /// As idle, but the shell has just done something, such as draw its prompt
    /// again. So another look may say more.
    Stirs,
    Busy,
    Unknown,
}

impl From<Found> for TerminalActivity {
    fn from(found: Found) -> Self {
        match found {
            Found::Idle => Self::Idle,
            Found::Busy => Self::Busy,
            Found::Stirs | Found::Unknown => Self::Unknown,
        }
    }
}

/// What the shell with this pid is doing. `first` is the program that it was
/// when it started, and `before` how much it had done a while ago. When it has
/// done nothing since, all that is read in between is true at the same time.
fn judge(
    facts: &impl Facts,
    shell: i32,
    first: Option<Build>,
    before: io::Result<Progress>,
) -> Found {
    let line = facts.line();
    let children = facts.children();
    let session = match &line {
        Ok(line) => facts.session(line.device),
        Err(err) => Err(err.kind().into()),
    };
    // One sign of something else is enough, also when the rest cannot be read. A
    // job in the background is a child. One that was let go of, as with `nohup`
    // or `disown`, may not be, but it is still on the terminal.
    let is_other = |found: &io::Result<Vec<i32>>| {
        let mut found = found.iter().flatten();
        found.any(|pid| *pid != shell)
    };
    let in_front = line.as_ref().is_ok_and(|line| line.foreground != shell);
    if in_front || is_other(&children) || is_other(&session) {
        return Found::Busy;
    }
    let find = || {
        let (before, line) = (before?, line?);
        children?;
        let waits_for_a_key = !line.by_line && line.unread == 0 && !line.untaken;
        let is_alone = session? == [shell];
        // After `exec` it can be an editor, and there is no shell any more.
        let is_the_shell = first == Some(facts.build()?);
        let rests = before.running == 0 && facts.progress()? == before;
        Ok::<_, io::Error>(match waits_for_a_key && is_alone && is_the_shell {
            true if rests => Found::Idle,
            true => Found::Stirs,
            false => Found::Unknown,
        })
    };
    find().unwrap_or(Found::Unknown)
}

impl Live {
    fn pid(&self) -> i32 {
        self.terminal.pid() as i32
    }

    /// Whether what is typed now is for the command line of the shell, or is
    /// kept for it until the program in front of it has ended.
    pub(super) fn is_for_the_prompt(&self) -> bool {
        // Nobody can tell, so it counts.
        let line = self.terminal.line();
        line.map_or(true, |line| line.by_line || line.foreground == self.pid())
    }

    /// `before` is how much the shell had done a while ago.
    fn weigh(&self, before: io::Result<Progress>, input: &input::State) -> Found {
        let found = match self.runs {
            Runs::Shell(first) => judge(self, self.pid(), first, before),
            // It has finished, and some of its output is still to be shown.
            Runs::Program if Kernel.is_exiting(self.pid()) => Found::Unknown,
            Runs::Program => Found::Busy,
            Runs::CodingRun => Found::Unknown,
        };
        let is_quiet = input.is_quiet() && input.since_last() >= SETTLE;
        if found != Found::Busy && !is_quiet {
            return Found::Unknown;
        }
        found
    }

    /// What goes on in it. `None` once its program has ended, and for a coding
    /// run.
    pub(super) fn activity(&self) -> Option<TerminalActivity> {
        let is_over = self.terminal.exit_status().is_some();
        if is_over || matches!(self.runs, Runs::CodingRun) {
            return None;
        }
        Some(self.weigh(self.progress(), &self.input.lock()).into())
    }

    /// Hang it up if it is idle, and do nothing otherwise.
    ///
    /// Nothing can be typed between the last look and the end, so nothing that
    /// the user begins gets lost there.
    pub(super) async fn hang_up_if_idle(&self) -> Result<(), TerminalActivity> {
        let (typed, wait) = {
            let input = self.input.lock();
            // Who has something running need not wait to hear of it.
            if self.weigh(self.progress(), &input) == Found::Busy {
                return Err(TerminalActivity::Busy);
            }
            (input.typed(), SETTLE.saturating_sub(input.since_last()))
        };
        sleep(wait).await;
        let mut looks = 1..=LOOKS;
        loop {
            let before = self.progress();
            sleep(REST).await;
            let mut input = self.input.lock();
            if input.typed() != typed {
                return Err(TerminalActivity::Unknown);
            }
            match self.weigh(before, &input) {
                Found::Idle => {
                    input.shut();
                    self.let_go.send_replace(true);
                    self.terminal.end(End::HangUp);
                    return Ok(());
                }
                Found::Stirs if looks.next().is_some() => {}
                found => return Err(found.into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL: i32 = 400;
    const OTHER: i32 = 401;
    const ZSH: Build = Build([1; 16]);
    const VIM: Build = Build([2; 16]);
    const AT_REST: Progress = Progress {
        running: 0,
        calls: [100, 10],
        switches: 7,
    };

    /// A shell at its prompt, unless something is changed. `None` is a read that
    /// fails.
    #[derive(Clone)]
    struct MadeUp {
        line: Option<Line>,
        children: Option<Vec<i32>>,
        session: Option<Vec<i32>>,
        build: Option<Build>,
        progress: Option<Progress>,
    }

    fn at_the_prompt() -> MadeUp {
        MadeUp {
            line: Some(Line {
                unread: 0,
                untaken: false,
                by_line: false,
                foreground: SHELL,
                device: 9,
            }),
            children: Some(Vec::new()),
            session: Some(vec![SHELL]),
            build: Some(ZSH),
            progress: Some(AT_REST),
        }
    }

    fn found<T: Clone>(fact: &Option<T>) -> io::Result<T> {
        fact.clone().ok_or(io::ErrorKind::PermissionDenied.into())
    }

    impl Facts for MadeUp {
        fn progress(&self) -> io::Result<Progress> {
            found(&self.progress)
        }
        fn line(&self) -> io::Result<Line> {
            found(&self.line)
        }
        fn children(&self) -> io::Result<Vec<i32>> {
            found(&self.children)
        }
        fn session(&self, terminal: u32) -> io::Result<Vec<i32>> {
            assert_eq!(Some(terminal), self.line.map(|line| line.device));
            found(&self.session)
        }
        fn build(&self) -> io::Result<Build> {
            found(&self.build)
        }
    }

    #[track_caller]
    fn is(expected: Found, change: impl FnOnce(&mut MadeUp)) {
        let mut facts = at_the_prompt();
        change(&mut facts);
        let found = judge(&facts, SHELL, Some(ZSH), Ok(AT_REST));
        assert_eq!(found, expected);
    }

    fn line(facts: &mut MadeUp) -> &mut Line {
        facts.line.as_mut().expect("there is one")
    }

    #[test]
    fn a_shell_that_waits_alone_is_idle() {
        is(Found::Idle, |_| {});
    }

    #[test]
    fn any_other_program_makes_it_busy() {
        use Found::Busy;
        is(Busy, |it| line(it).foreground = OTHER);
        is(Busy, |it| it.children = Some(vec![OTHER]));
        is(Busy, |it| it.session = Some(vec![SHELL, OTHER]));
        // One sign is enough when nothing else can be read.
        is(Busy, |it| {
            it.children = Some(vec![OTHER]);
            (it.line, it.build, it.progress) = (None, None, None);
        });
        is(Busy, |it| {
            it.session = Some(vec![OTHER]);
            it.children = None;
        });
        is(Busy, |it| {
            line(it).foreground = OTHER;
            (it.children, it.session) = (None, None);
        });
    }

    /// The process is gone, or the system refuses to tell.
    #[test]
    fn quiet_unknown_when_a_read_fails() {
        use Found::Unknown;
        is(Unknown, |it| it.line = None);
        is(Unknown, |it| it.children = None);
        is(Unknown, |it| it.session = None);
        is(Unknown, |it| it.build = None);
        is(Unknown, |it| it.progress = None);
        // The list has to be the right one: the shell itself is in it.
        is(Unknown, |it| it.session = Some(vec![]));
        let facts = at_the_prompt();
        let refused = Err(io::ErrorKind::PermissionDenied.into());
        assert_eq!(judge(&facts, SHELL, Some(ZSH), refused), Unknown);
        assert_eq!(judge(&facts, SHELL, None, Ok(AT_REST)), Unknown);
    }

    #[test]
    fn a_shell_that_does_not_wait_for_a_command_is_unknown() {
        use Found::{Stirs, Unknown};
        // It reads its startup files, runs a loop, or has no editor.
        is(Unknown, |it| line(it).by_line = true);
        is(Unknown, |it| line(it).unread = 1);
        is(Unknown, |it| line(it).untaken = true);
        is(Unknown, |it| it.build = Some(VIM));
        // It has just done something, and nobody is told that it is idle.
        assert_eq!(TerminalActivity::from(Stirs), TerminalActivity::Unknown);
        for moved in [
            Progress {
                running: 1,
                ..AT_REST
            },
            Progress {
                calls: [101, 10],
                ..AT_REST
            },
            Progress {
                calls: [100, 11],
                ..AT_REST
            },
            Progress {
                switches: 8,
                ..AT_REST
            },
        ] {
            is(Stirs, |it| it.progress = Some(moved));
        }
        // It ran the whole time.
        let runs = Progress {
            running: 1,
            ..AT_REST
        };
        let facts = MadeUp {
            progress: Some(runs),
            ..at_the_prompt()
        };
        assert_eq!(judge(&facts, SHELL, Some(ZSH), Ok(runs)), Stirs);
    }
}
