//! Looking after one coding run while its program runs.
//!
//! One task for each run hears everything that says something about it, in turn:
//! the reports of hooks, the keys that the user presses, what the terminal
//! shows, and the end of the program. It keeps the table of
//! [`goober_agents::status`] and writes down what changes. Nothing else changes
//! the state of a run whose program runs.

use std::future::pending;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use goober_agents::status::{Busy, Details, Reason, Signs, State, Status};
use goober_agents::{Report, Step, is_session_id};
use goober_protocol::agents::{
    CodingQuestion, CodingQuestionChanged, CodingRunLive, CodingStep, CodingStepDone,
};
use goober_store::{Actor, Id};
use serde_json::json;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::time::{MissedTickBehavior, interval};

use crate::process::Kernel;

use super::rows::{self, Change};
use super::{Agents, files};

/// Reports that wait for the run to look at them. The hooks wait with them.
const WAITING: usize = 64;

/// How many hooks of one run can be connected at once. Far more than a tool uses
/// tools side by side, with a hook for each: the one that says that the turn is
/// over can be behind them all, and must not be turned away. And few enough that
/// a run cannot use up what the engine may have open.
const CONNECTIONS: usize = 256;

/// How many connections of one run are taken in a second. A tool that does its
/// work makes a few, one for each report.
const PER_SECOND: u32 = 200;

/// The live message about what a run asks.
const QUESTION: &str = "coding_run.question";

/// The one about what a run did last.
const STEP: &str = "coding_run.step";

pub(super) enum Message {
    Report {
        report: Box<Report>,
        /// The tool itself started the hook, and not something that runs in it.
        by_the_tool: bool,
        /// Dropped once the report counts.
        taken: oneshot::Sender<()>,
    },
    /// The program is about to be ended, to be resumed later. If it may be.
    Park(oneshot::Sender<Result<(), Busy>>),
    /// It was not ended after all.
    NotParked,
    /// The user has looked at it.
    Seen,
}

/// A run whose program runs, or is just starting.
pub(super) struct Live {
    pub(super) run: Id,
    pub(super) terminal: Id,
    /// The folder it works in.
    folder: String,
    /// The conversation that it was started with.
    session: String,
    inbox: mpsc::Sender<Message>,
    shown: Mutex<CodingRunLive>,
    /// When a second began, and the connections since.
    recent: Mutex<(Instant, u32)>,
    connections: Arc<Semaphore>,
    /// How many reports have counted.
    taken: AtomicU64,
    /// Its end is in the database.
    over: watch::Sender<bool>,
}

impl Live {
    pub(super) fn new(
        run: Id,
        terminal: Id,
        folder: String,
        session: String,
    ) -> (Arc<Self>, mpsc::Receiver<Message>) {
        let (inbox, messages) = mpsc::channel(WAITING);
        let live = Self {
            run,
            terminal,
            folder,
            session,
            inbox,
            shown: Mutex::default(),
            recent: Mutex::new((Instant::now(), 0)),
            taken: AtomicU64::new(0),
            connections: Arc::new(Semaphore::new(CONNECTIONS)),
            over: watch::Sender::new(false),
        };
        (Arc::new(live), messages)
    }

    pub(super) fn shown(&self) -> CodingRunLive {
        lock(&self.shown).clone()
    }

    /// How many reports have counted, and how many connections are still being
    /// looked at.
    pub(super) fn reports(&self) -> (u64, usize) {
        // In this order: a report counts before its connection is let go. So when
        // none is open, all that were open have counted by now.
        let open = CONNECTIONS - self.connections.available_permits();
        (self.taken.load(Ordering::SeqCst), open)
    }

    /// A place for one more connection. None when this run has too many, at the
    /// same time or in this second.
    pub(super) fn place(&self) -> Option<OwnedSemaphorePermit> {
        {
            let mut recent = lock(&self.recent);
            if recent.0.elapsed() >= Duration::from_secs(1) {
                *recent = (Instant::now(), 0);
            }
            if recent.1 == PER_SECOND {
                return None;
            }
            recent.1 += 1;
        }
        Arc::clone(&self.connections).try_acquire_owned().ok()
    }

    /// Fails when its program has ended.
    pub(super) async fn say(&self, message: Message) -> Result<(), ()> {
        self.inbox.send(message).await.map_err(drop)
    }

    /// Until the end of the program is in the database.
    pub(super) async fn is_over(&self) {
        // Fails only without a sender, which is in this very value.
        let _ = self.over.subscribe().wait_for(|over| *over).await;
    }
}

/// What of a run is in the database.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    state: State,
    reason: Option<Reason>,
    running: usize,
    wakeups: usize,
    session: Option<String>,
}

impl Agents {
    /// Look after a run until its program has ended. `known` is the conversation
    /// that is in the database.
    pub(super) async fn look_after(
        self,
        live: Arc<Live>,
        mut messages: mpsc::Receiver<Message>,
        known: Option<String>,
    ) {
        let limits = self.limits();
        let begun = Instant::now();
        let mut status = Status::new(limits.waits, Duration::ZERO);
        let mut session = known;
        let mut stored = stored(&status, session.clone());
        let mut parking = false;
        let mut told_step = None;

        let terminals = &self.inner.terminals;
        let terminal = live.terminal.as_str();
        let mut keys = terminals.answers(terminal);
        let ended = terminals.ended(terminal);
        tokio::pin!(ended);
        let mut ticks = interval(limits.tick);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            // Dropped at the end of the turn, when what it said counts.
            let mut taken = None;
            tokio::select! {
                biased;
                _ = &mut ended => break,
                message = messages.recv() => match message {
                    // Its sender is in `live`.
                    None => break,
                    Some(Message::Report { report, by_the_tool, taken: told }) => {
                        taken = Some(told);
                        if !parking {
                            let adapter = self.inner.adapter.as_ref();
                            if adapter.begins_session(&report) {
                                session = live.session_of(&report, by_the_tool);
                            }
                            if let Some(event) = adapter.event(&report) {
                                status.report(event, report.at, begun.elapsed());
                            }
                            lock(&live.shown).reported_at = Some(now());
                            live.taken.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    Some(Message::Park(answer)) => {
                        let may = status.may_park();
                        parking = may.is_ok();
                        let _ = answer.send(may);
                    }
                    Some(Message::NotParked) => parking = false,
                    Some(Message::Seen) => status.seen(begun.elapsed()),
                },
                () = pressed(&mut keys) => status.answered(begun.elapsed()),
                _ = ticks.tick() => {
                    if let Some(look) = terminals.look(terminal) {
                        let signs = Signs {
                            output: look.output_bytes,
                            stopped: Kernel.is_stopped(look.pid as i32),
                        };
                        status.look(signs, begun.elapsed());
                    }
                    let last = status.details().last_step;
                    if let Some(step) = last.filter(|_| last != told_step) {
                        self.tell_step(&live, step);
                    }
                    told_step = last;
                }
            }
            self.show(&live, &status.details());
            drop(taken);
            self.store(&live, &status, &session, &mut stored).await;
        }

        // Nobody can reach it any more, and what it asked is gone.
        self.show(&live, &Details::default());
        let end = if parking { "parked" } else { "ended" };
        let change = Change {
            state: Some(end),
            ..Change::default()
        };
        self.write_change(&live, change).await;
        files::remove(&self.inner.files, &live.terminal).await;
        self.forget(&live);
    }

    /// The program of a run does not run any more, and that is in the database.
    pub(super) fn forget(&self, live: &Arc<Live>) {
        {
            let mut runs = super::lock(&self.inner.runs);
            let is_it = |it: &Arc<Live>| Arc::ptr_eq(it, live);
            if runs.live.get(live.run.as_str()).is_some_and(is_it) {
                runs.live.remove(live.run.as_str());
            }
        }
        live.over.send_replace(true);
    }

    /// Keep what a run says for whoever asks, and tell the app about a question.
    fn show(&self, live: &Live, details: &Details) {
        let count = |it: usize| u32::try_from(it).unwrap_or(u32::MAX);
        let asks = details.reason == Some(Reason::Question);
        let question = asks.then(|| CodingQuestion {
            tool: details.tool.clone(),
            about: details
                .question
                .as_ref()
                .map(|it| it.about.as_str().to_owned()),
            text: details.question.as_ref().map(|it| it.text.clone()),
        });
        let changed = {
            let mut shown = lock(&live.shown);
            shown.reason = details.reason.map(|it| it.as_str().to_owned());
            shown.running = count(details.running);
            shown.wakeups = count(details.wakeups);
            shown.last_step = details.last_step.map(step);
            let changed = shown.question != question;
            shown.question.clone_from(&question);
            changed
        };
        if changed {
            let told = CodingQuestionChanged {
                id: live.run.to_string(),
                question,
            };
            // It is far smaller than a frame may be.
            let _ = self.inner.subscriptions.live(QUESTION, json!(told));
        }
    }

    /// Tell the app what a run did. Not for each step: there can be many in a
    /// second, and nobody reads that fast.
    fn tell_step(&self, live: &Live, done: (Step, u64)) {
        let told = CodingStepDone {
            id: live.run.to_string(),
            step: step(done),
        };
        let _ = self.inner.subscriptions.live(STEP, json!(told));
    }

    async fn store(
        &self,
        live: &Live,
        status: &Status,
        session: &Option<String>,
        stored_now: &mut Stored,
    ) {
        let next = stored(status, session.clone());
        if next == *stored_now {
            return;
        }
        let same = next.state == stored_now.state
            && next.reason == stored_now.reason
            && next.running == stored_now.running
            && next.wakeups == stored_now.wakeups;
        let change = Change {
            state: (!same).then(|| next.state.as_str()),
            session: (next.session != stored_now.session).then(|| next.session.clone()),
            reason: next.reason.map(Reason::as_str),
            running: next.running,
            wakeups: next.wakeups,
        };
        self.write_change(live, change).await;
        *stored_now = next;
    }

    async fn write_change(&self, live: &Live, change: Change) {
        let id = live.run.clone();
        let actor = match change.state {
            Some("parked") => Actor::User,
            _ => Actor::Hook,
        };
        let job = move |store: &goober_store::Store| {
            store.write(move |tx| rows::change(tx, &id, actor, change))
        };
        if let Err(err) = self.inner.database.run(job).await {
            tracing::error!(run = %live.run, %err, "could not store the state of a coding run");
        }
    }
}

impl Live {
    /// The conversation that a run is in from now on. None when that is not
    /// certain, and then it cannot be resumed.
    ///
    /// It has to be one of this folder. And it is the one that Goober has asked
    /// for, or the tool itself says that it has begun another one. Something
    /// that runs in the tool, such as a second one, cannot say that.
    fn session_of(&self, report: &Report, by_the_tool: bool) -> Option<String> {
        let id = report.session.as_deref().filter(|id| is_session_id(id))?;
        let here = report.folder.as_deref() == Some(self.folder.as_str());
        (here && (id == self.session || by_the_tool)).then(|| id.to_owned())
    }
}

fn step((step, at): (Step, u64)) -> CodingStep {
    CodingStep {
        kind: step.as_str().to_owned(),
        // From microseconds.
        at: i64::try_from(at / 1000).unwrap_or(i64::MAX),
    }
}

fn stored(status: &Status, session: Option<String>) -> Stored {
    let details = status.details();
    Stored {
        state: status.state(),
        reason: details.reason,
        running: details.running,
        wakeups: details.wakeups,
        session,
    }
}

/// Until the user presses a key that can be an answer.
async fn pressed(keys: &mut Option<watch::Receiver<u64>>) {
    if let Some(keys) = keys
        && keys.changed().await.is_ok()
    {
        return;
    }
    // The terminal was closed, which is told in another way.
    pending().await
}

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |it| i64::try_from(it.as_millis()).unwrap_or(i64::MAX))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_run_has_its_own_connections() {
        let live = || Live::new(Id::new(), Id::new(), String::new(), String::new()).0;
        let (one, other) = (live(), live());
        let next_second = || *lock(&one.recent) = (Instant::now(), 0);
        let place = || {
            next_second();
            one.place()
        };
        let mut held: Vec<_> = (0..1000).filter_map(|_| place()).collect();
        assert_eq!(held.len(), CONNECTIONS);
        assert!(other.place().is_some());
        held.pop();
        assert!(place().is_some(), "one was closed");
        held.clear();

        // As long as this second lasts, however slow the machine is.
        let hour = Duration::from_secs(3600);
        *lock(&one.recent) = (Instant::now() + hour, 0);
        let taken = (0..1000).filter(|_| one.place().is_some()).count();
        assert_eq!(taken, PER_SECOND as usize);
        assert!(other.place().is_some());
        let before = Instant::now().checked_sub(Duration::from_secs(2));
        lock(&one.recent).0 = before.expect("the machine has run for longer");
        assert!(one.place().is_some(), "the next second");
    }
}
