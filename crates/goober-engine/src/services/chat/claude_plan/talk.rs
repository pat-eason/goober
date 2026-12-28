//! One reply of the program, from its start to its end.
//!
//! The program has a task of its own that reads what it prints, gives it what it
//! is told, and ends it. The two sides only pass lines to each other. So whoever
//! waits for a reply can go away at any moment: the task notices that nobody
//! listens any more, asks the program to end and kills it when it does not. Until
//! then it keeps its seat, and another reply has to wait.
//!
//! Its input stays open until the reply is there. A program whose input is closed
//! knows that nobody is left who waits for it, so it also ends when the engine
//! goes away without a word.

use std::io::{self, PipeReader, Read};
use std::path::Path;
use std::pin::pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use goober_chat::provider::{
    BoxFuture, Ending, Heard, Launcher, News, Order, PlanFault, ProviderError, Talk,
};
use goober_protocol::claude_plan::{PlanSignIn, PlanTool};
use goober_store::Id;
use nix::fcntl::{FcntlArg, OFlag, fcntl};
use nix::sys::signal::Signal;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::unix::pipe::Sender;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout_at};

use super::start::{NotStarted, Started};
use super::tool::Tool;
use super::usage::Began;
use super::{Limits, PlanProgram, Setup};
use crate::services::chat::till::Seat;
use crate::services::chat::turn::believable;
use crate::services::chat::{lock, now_ms};

/// The longest line that is read. A whole reply comes in one, beside its pieces.
const LINE: usize = 1024 * 1024;
/// The most that is read for one reply.
const ALL: usize = 16 * 1024 * 1024;

/// Everything for one reply. The program is known and signed in with a plan.
pub(in crate::services::chat) struct Launch {
    pub(super) program: PlanProgram,
    pub(super) tool: Tool,
    pub(super) setup: Setup,
    /// Where the reply is for.
    pub(super) session: Option<Id>,
    /// None once it was used.
    pub(super) seat: Mutex<Option<Seat>>,
}

impl Launcher for Launch {
    fn start(&self, order: Order) -> BoxFuture<'_, Result<Box<dyn Talk>, ProviderError>> {
        Box::pin(async move {
            let fault = |it| Err(ProviderError::Plan(it));
            let Some(seat) = lock(&self.seat).take() else {
                return fault(PlanFault::NotStarted);
            };
            let inner = &self.program.inner;
            let begin = || begin(&self.program, self.session.as_ref());
            let mut began = begin()?;
            let mut started = inner.starter.reply(&self.tool.program, &order).await;
            if let Err(NotStarted::Changed) = started {
                // It can have been updated just now. Then it is another program, and
                // everything is asked once more. Twice in a row it is something else.
                let tool = match self.program.signed_in(&self.setup).await {
                    Ok((tool, PlanSignIn::Plan, _)) => tool,
                    Ok((_, PlanSignIn::Key, _)) => return fault(PlanFault::PaysByKey),
                    Ok(_) => return fault(PlanFault::SignedOut),
                    Err(it) if matches!(it.why, PlanTool::NotOriginal | PlanTool::NotSafe) => {
                        return fault(PlanFault::KeepsChanging);
                    }
                    Err(_) => return fault(PlanFault::NotStarted),
                };
                began = begin()?;
                started = inner.starter.reply(&tool.program, &order).await;
            }
            match started {
                Ok(started) => {
                    let talk = Conversation::begin(self, started, seat, began);
                    Ok(Box::new(talk) as Box<dyn Talk>)
                }
                Err(NotStarted::Changed) => fault(PlanFault::KeepsChanging),
                Err(NotStarted::Failed) => fault(PlanFault::NotStarted),
            }
        })
    }
}

/// Right before each request: another reply can have shown since this one was let in
/// that credits pay.
fn begin(program: &PlanProgram, session: Option<&Id>) -> Result<Began, ProviderError> {
    let (mut usage, now) = (lock(&program.inner.usage), now_ms());
    let Some(ask) = usage.asks(now, session) else {
        return Ok(usage.began(now));
    };
    let after = |at: i64| Duration::from_millis(at.unsigned_abs());
    let resets_at = ask.resets_at.map(|at| std::time::UNIX_EPOCH + after(at));
    Err(ProviderError::PlanUsedUp { resets_at })
}

/// The side of whoever waits for the reply.
struct Conversation {
    heard: UnboundedReceiver<Heard>,
    /// None once the program gets no more.
    say: Option<UnboundedSender<String>>,
    /// Whether the program waits for somebody, and not somebody for it.
    waits: watch::Sender<bool>,
    /// How long it is worth waiting for something that it says by itself.
    head_start: Instant,
    program: PlanProgram,
    session: Option<Id>,
    /// When it was given what it answers now.
    began: Began,
}

impl Conversation {
    fn begin(launch: &Launch, started: Started, seat: Seat, began: Began) -> Self {
        let (tell, heard) = unbounded_channel();
        let (say, told) = unbounded_channel();
        let (waits, its_turn) = watch::channel(false);
        let limits = launch.setup.limits;
        let organization = launch.setup.organization.clone();
        let turns = Turns {
            waits: its_turn,
            turned_off: launch.program.inner.turned_off.subscribe(),
        };
        tokio::spawn(async move {
            attend(started, told, turns, tell, limits, &organization).await;
            // The program and everything that it has started is gone.
            drop(seat);
        });
        Self {
            heard,
            say: Some(say),
            waits,
            head_start: Instant::now() + limits.head_start,
            program: launch.program.clone(),
            session: launch.session.clone(),
            began,
        }
    }
}

impl Talk for Conversation {
    fn first(&mut self) -> BoxFuture<'_, Option<Heard>> {
        Box::pin(async move {
            let heard = timeout_at(self.head_start, self.heard.recv()).await.ok()?;
            Some(heard.unwrap_or(Heard::TooSlow))
        })
    }

    fn next(&mut self) -> BoxFuture<'_, Heard> {
        // It has always said how it ended, unless its task was dropped with all of
        // the engine.
        Box::pin(async move { self.heard.recv().await.unwrap_or(Heard::TooSlow) })
    }

    fn left(&mut self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }

    fn say(&mut self, line: String) {
        if let Some(say) = &self.say {
            // Fails when the program has ended, which it says itself.
            let _ = say.send(line);
        }
    }

    fn waits(&mut self) {
        self.waits.send_replace(true);
    }

    fn goes_on(&mut self) -> Result<(), ProviderError> {
        self.began = begin(&self.program, self.session.as_ref())?;
        self.waits.send_replace(false);
        Ok(())
    }

    fn close(&mut self) {
        self.say = None;
    }

    fn learned(&mut self, news: News) {
        let mut usage = lock(&self.program.inner.usage);
        let now = now_ms();
        match news {
            News::Fine => usage.is_fine(self.began),
            News::Answered => usage.has_answered(self.began),
            News::UsedUp { resets_at } => {
                usage.is_used_up(now, resets_at.and_then(believable), false);
            }
            News::Credits { resets_at } => {
                tracing::info!("a plan is used up and goes on with usage credits");
                usage.is_used_up(now, resets_at.and_then(believable), true);
            }
        }
    }

    fn no_credits(&self) -> bool {
        lock(&self.program.inner.usage).no_credits(self.began)
    }
}

/// Whose turn it is, and whether there can be another one.
struct Turns {
    /// The program waits for somebody, and not somebody for it.
    waits: watch::Receiver<bool>,
    /// The user has turned the plan off since the program began.
    turned_off: watch::Receiver<()>,
}

/// Stay with the program until it is gone.
async fn attend(
    started: Started,
    told: UnboundedReceiver<String>,
    turns: Turns,
    tell: UnboundedSender<Heard>,
    limits: Limits,
    organization: &Path,
) {
    let Turns {
        mut waits,
        mut turned_off,
    } = turns;
    let Started {
        mut running,
        text,
        stdin,
        unread,
    } = started;
    // It has read this once it says anything. It goes in any case at the end.
    let mut text = Some(text);
    let written = AtomicUsize::new(0);
    let mut lines = Lines::default();
    let last = {
        let output = running.child.stdout.take();
        let mut writing = pin!(write(stdin, told, &written));
        let mut is_told = false;
        let mut status = None;
        let end = Instant::now() + limits.whole;
        // It has nothing to say while somebody else has to, and that can take longer.
        let silence = |it_waits: bool| {
            let most = match it_waits {
                true => limits.waits,
                false => limits.silence,
            };
            end.min(Instant::now() + most)
        };
        let mut deadline = silence(false);
        let mut output = output;
        let mut piece = vec![0; 64 * 1024];
        loop {
            // What it has printed is all there, or nobody waits for more.
            if output.is_none() && status.is_some() {
                break Last::Ended(status.flatten());
            }
            // Close to its end other limits count.
            let goes_on = !is_told && status.is_none() && output.is_some();
            let it_waits = goes_on && *waits.borrow();
            let reading = async {
                match &mut output {
                    Some(output) => output.read(&mut piece).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                () = tell.closed() => break Last::Left,
                Ok(()) = waits.changed(), if goes_on => {
                    deadline = silence(*waits.borrow_and_update());
                }
                Ok(()) = turned_off.changed(), if it_waits => break Last::Waited,
                () = &mut writing, if !is_told => {
                    is_told = true;
                    // It has all that there is, so it can end now.
                    deadline = end.min(Instant::now() + limits.ending);
                }
                read = reading => match read {
                    Ok(0) | Err(_) => {
                        output = None;
                        deadline = end.min(Instant::now() + limits.ending);
                    }
                    Ok(length) => {
                        let is_fine = lines.take(&piece[..length], |line| {
                            text = None;
                            let _ = tell.send(Heard::Line(line));
                        });
                        if !is_fine {
                            break Last::Cut(Heard::TooMuch);
                        }
                        // One that waits says so again and again, and that takes it no
                        // longer.
                        if !is_told && !*waits.borrow() {
                            deadline = silence(false);
                        }
                    }
                },
                ended = running.child.wait(), if status.is_none() => {
                    status = Some(ended.ok());
                    // Something that it has started can keep the output open.
                    deadline = Instant::now() + limits.linger;
                }
                () = sleep_until(deadline) => match status {
                    None if it_waits => break Last::Waited,
                    None => break Last::Cut(Heard::TooSlow),
                    Some(status) => break Last::Ended(status),
                },
            }
        }
    };
    drop(text);
    match last {
        Last::Ended(status) => {
            if let Some(line) = lines.rest() {
                let _ = tell.send(Heard::Line(line));
            }
            let ending = if !has_read(unread, written.into_inner()) {
                let organization = organization.to_owned();
                let looking = tokio::task::spawn_blocking(move || organization.exists());
                Ending::Unread {
                    organization: looking.await.unwrap_or(false),
                }
            } else if status.is_some_and(|it| it.success()) {
                Ending::Good
            } else {
                Ending::Bad
            };
            tracing::debug!(?ending, "the program of a plan has ended");
            let _ = tell.send(Heard::Ended(ending));
        }
        Last::Left => tracing::debug!("nobody waits for the program of a plan any more"),
        Last::Waited => {
            tracing::debug!("the program of a plan does not wait any longer");
            let _ = tell.send(Heard::TooSlow);
        }
        Last::Cut(why) => {
            tracing::warn!(?why, "the program of a plan is ended");
            let _ = tell.send(why);
        }
    }
    // Does nothing when it has ended.
    if let Err(err) = running.child.stop(Signal::SIGTERM, limits.grace).await {
        tracing::warn!(%err, "could not wait for a program that was stopped");
    }
}

/// Why nobody has to stay with it any longer.
enum Last {
    /// By itself. None when the system did not say how.
    Ended(Option<std::process::ExitStatus>),
    /// Nobody listens.
    Left,
    /// For too long, or for something that does not come any more. That is no fault of
    /// its own.
    Waited,
    Cut(Heard),
}

/// Give it what there is, and close its input when no more comes.
async fn write(mut stdin: Sender, mut told: UnboundedReceiver<String>, written: &AtomicUsize) {
    while let Some(mut line) = told.recv().await {
        line.push('\n');
        let mut left = line.as_bytes();
        while !left.is_empty() {
            match stdin.write(left).await {
                Ok(length) if length > 0 => {
                    written.fetch_add(length, Ordering::Relaxed);
                    left = &left[length..];
                }
                // It reads no more. How it goes on is in what it prints.
                _ => {
                    drop(stdin);
                    while told.recv().await.is_some() {}
                    return;
                }
            }
        }
    }
}

/// Whether it has taken anything of what was written. Only for when it is gone:
/// this changes how the other end of the pipe behaves.
fn has_read(mut unread: PipeReader, written: usize) -> bool {
    if fcntl(&unread, FcntlArg::F_SETFL(OFlag::O_NONBLOCK)).is_err() {
        // Nobody can tell. Then it counts.
        return true;
    }
    let mut left = 0;
    let mut piece = vec![0; 64 * 1024];
    loop {
        match unread.read(&mut piece) {
            Ok(0) => break,
            Ok(length) => left += length,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            // Nothing is left in it, though something still could write.
            Err(_) => break,
        }
    }
    left < written
}

/// Takes what a program prints apart.
#[derive(Default)]
struct Lines {
    /// Without an end so far.
    rest: Vec<u8>,
    all: usize,
}

impl Lines {
    /// Hand on each line that is whole. False when it is more than any reply has.
    fn take(&mut self, piece: &[u8], mut line: impl FnMut(Vec<u8>)) -> bool {
        self.all += piece.len();
        for part in piece.split_inclusive(|it| *it == b'\n') {
            let (part, is_whole) = match part.strip_suffix(b"\n") {
                Some(part) => (part, true),
                None => (part, false),
            };
            if self.rest.len() + part.len() > LINE {
                return false;
            }
            self.rest.extend_from_slice(part);
            if is_whole {
                line(std::mem::take(&mut self.rest));
            }
        }
        self.all <= ALL
    }

    /// The last line, when it ended without an end.
    fn rest(&mut self) -> Option<Vec<u8>> {
        let rest = std::mem::take(&mut self.rest);
        (!rest.is_empty()).then_some(rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(pieces: &[&[u8]]) -> (Vec<Vec<u8>>, bool) {
        let (mut lines, mut all) = (Lines::default(), Vec::new());
        let is_fine = pieces
            .iter()
            .all(|it| lines.take(it, |line| all.push(line)));
        all.extend(lines.rest());
        (all, is_fine)
    }

    #[test]
    fn one_line_after_the_other() {
        let (all, is_fine) = lines(&[b"on", b"e\ntwo\n\nth", b"r", b"ee"]);
        assert!(is_fine);
        assert_eq!(
            all,
            [b"one".to_vec(), b"two".to_vec(), vec![], b"three".to_vec()]
        );
        assert_eq!(lines(&[b""]), (vec![], true));
        assert_eq!(lines(&[b"\n"]), (vec![vec![]], true));
    }

    #[test]
    fn more_than_any_reply() {
        let full = vec![b'x'; LINE];
        assert!(lines(&[&full, b"\n", &full]).1);
        assert!(!lines(&[&full, b"x"]).1);
        assert!(!lines(&[&[&full[..], b"xy\n"].concat()]).1);
        let mut many = Lines::default();
        let line = [&full[1..], b"\n"].concat();
        for _ in 0..ALL / LINE {
            assert!(many.take(&line, drop));
        }
        assert!(!many.take(b"\n", drop));
    }

    #[test]
    fn what_was_read_of_a_pipe() {
        use std::io::Write;
        for (taken, expected) in [(0, false), (1, true), (5, true)] {
            let (mut reader, mut writer) = io::pipe().expect("a pipe");
            writer.write_all(b"hello").expect("writes");
            let other = reader.try_clone().expect("copies");
            reader.read_exact(&mut vec![0; taken]).expect("reads");
            // The writer is still there, which changes nothing.
            assert_eq!(has_read(other, 5), expected, "{taken}");
        }
        let (reader, writer) = io::pipe().expect("a pipe");
        drop(writer);
        assert!(!has_read(reader, 0));
    }
}
