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
use goober_files::looks_like_key;
use goober_protocol::agents::{
    CodingQuestion, CodingQuestionChanged, CodingRunLive, CodingStep, CodingStepDone,
};
use goober_store::{Actor, Id};
use serde_json::json;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::time::{MissedTickBehavior, interval};

use crate::process::Kernel;
use crate::services::workspace::folders::FileId;

use super::rows::{self, Change};
use super::tool::Adapter;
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

/// What a run says about itself, for whoever asks.
#[derive(Default)]
struct Shown {
    live: CodingRunLive,
    /// The number of the question in it. It changes together with that.
    asked: u64,
}

/// A run whose program runs, or is just starting.
pub(super) struct Live {
    pub(super) run: Id,
    pub(super) terminal: Id,
    /// The folder it works in.
    folder: String,
    /// The same, whatever is at that path later.
    pub(super) folder_id: FileId,
    /// The conversation that it was started with. None for a new one of a tool
    /// that does not let Goober name it.
    session: Option<String>,
    /// What its tool is.
    adapter: Adapter,
    inbox: mpsc::Sender<Message>,
    shown: Mutex<Shown>,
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
        (folder, folder_id): (String, FileId),
        session: Option<String>,
        adapter: Adapter,
    ) -> (Arc<Self>, mpsc::Receiver<Message>) {
        let (inbox, messages) = mpsc::channel(WAITING);
        let live = Self {
            run,
            terminal,
            folder,
            folder_id,
            session,
            adapter,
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
        lock(&self.shown).live.clone()
    }

    /// The same, with the number of the question that it asks. It grows with
    /// each question of this program.
    pub(super) fn asks(&self) -> Option<(u64, CodingRunLive)> {
        let shown = lock(&self.shown);
        let asks = shown.live.question.is_some();
        asks.then(|| (shown.asked, shown.live.clone()))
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
    /// Another conversation was reported after the one it is bound to.
    changed: bool,
}

/// Which conversation a run is in, as far as it is known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Bound {
    session: Option<String>,
    changed: bool,
    /// Nothing was in it when the run came to it.
    empty: bool,
}

/// What a tool says that it works on, on its way to the database.
///
/// It can say something else many times in a second, and each time what was there
/// before is purged, which is work for the whole database. So that is done once in
/// a while, and at the end.
#[derive(Debug)]
struct Said {
    /// The last one that says anything, until it is on its way.
    new: Option<String>,
    /// The last event before the tool said that.
    heard: i64,
    /// The last one that was on its way. It does not go there again, also when it
    /// was not stored: then the user has deleted what was said until then.
    last: Option<String>,
    /// When that was.
    at: Option<Instant>,
    /// The last event when this was looked at last.
    looked: i64,
}

impl Said {
    fn since(looked: i64) -> Self {
        Self {
            new: None,
            heard: looked,
            last: None,
            at: None,
            looked,
        }
    }

    /// Look at what it says now, with the last event that there is.
    fn hear(&mut self, title: Option<String>, adapter: Adapter, event: i64) {
        let looked = std::mem::replace(&mut self.looked, event);
        // Many say nothing at the end. What they said before is what tells them apart.
        let Some(title) = title.filter(|it| it != adapter.title()) else {
            return;
        };
        if self.new.as_ref().or(self.last.as_ref()) == Some(&title) || looks_like_key(&title) {
            return;
        }
        self.heard = looked;
        // It says the same again as before this one.
        self.new = Some(title).filter(|it| self.last.as_ref() != Some(it));
    }

    /// Whether there is something new, and the last time is this long ago.
    fn is_due(&self, pause: Duration) -> bool {
        self.new.is_some() && self.at.is_none_or(|at| at.elapsed() >= pause)
    }

    fn take(&mut self) -> Option<(String, i64)> {
        let title = self.new.take()?;
        self.last = Some(title.clone());
        self.at = Some(Instant::now());
        Some((title, self.heard))
    }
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
        if !live.adapter.reports_start() {
            status = status.quiet_start();
        }
        let mut session = Bound {
            session: known,
            ..Bound::default()
        };
        let mut stored = stored(&status, &session);
        let mut parking = false;
        let mut told_step = None;
        let events = self.inner.database.watch();
        let mut said = Said::since(*events.borrow());

        let terminals = &self.inner.terminals;
        let terminal = live.terminal.as_str();
        let mut keys = terminals.answers(terminal);
        // The terminal can be gone when its program is.
        let let_go = terminals.let_go(terminal);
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
                            let adapter = live.adapter;
                            if adapter.begins_session(&report) {
                                live.bind(&mut session, &report, by_the_tool);
                            }
                            if let Some(event) = adapter.event(&report) {
                                status.report(event, report.at, begun.elapsed());
                            }
                            lock(&live.shown).live.reported_at = Some(now());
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
                    said.hear(terminals.title(terminal), live.adapter, *events.borrow());
                    if said.is_due(limits.title) {
                        self.keep_title(&live, &mut said).await;
                    }
                }
            }
            self.show(&live, &status.details());
            drop(taken);
            self.store(&live, &status, &session, &mut stored).await;
        }

        // Before its end is told, so that whoever hears of that finds it.
        said.hear(terminals.title(terminal), live.adapter, *events.borrow());
        self.keep_title(&live, &mut said).await;
        // Nobody can reach it any more, and what it asked is gone.
        self.show(&live, &Details::default());
        let end = if parking { "parked" } else { "ended" };
        let change = Change {
            state: Some(end),
            by_user: let_go.is_some_and(|it| *it.borrow()),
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
            // The same words can be another question.
            let again = question.is_some() && shown.asked != details.asked;
            shown.asked = details.asked;
            let shown = &mut shown.live;
            shown.reason = details.reason.map(|it| it.as_str().to_owned());
            shown.running = count(details.running);
            shown.wakeups = count(details.wakeups);
            shown.last_step = details.last_step.map(step);
            let changed = again || shown.question != question;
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

    async fn store(&self, live: &Live, status: &Status, session: &Bound, stored_now: &mut Stored) {
        let next = stored(status, session);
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
            empty: session.empty,
            session_changed: next.changed && !stored_now.changed,
            reason: next.reason.map(Reason::as_str),
            running: next.running,
            wakeups: next.wakeups,
            by_user: false,
        };
        self.write_change(live, change).await;
        *stored_now = next;
    }

    /// Store what the tool said last, if that is something new.
    async fn keep_title(&self, live: &Live, said: &mut Said) {
        let Some((title, heard)) = said.take() else {
            return;
        };
        let id = live.run.clone();
        let job = move |store: &goober_store::Store| {
            store.write(move |tx| rows::keep_title(tx, &id, &title, heard))
        };
        if let Err(err) = self.inner.database.run(job).await {
            tracing::error!(run = %live.run, %err, "could not store what a coding run is about");
        }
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
    /// A session began, as a report says: which conversation is the run in now?
    fn bind(&self, bound: &mut Bound, report: &Report, by_the_tool: bool) {
        if self.adapter.names_sessions() {
            bound.session = self.session_of(report, by_the_tool);
            bound.empty = self.adapter.begins_empty(report);
            return;
        }
        // The first that is reported with this terminal's token, from its folder,
        // is the run's; it cannot be told apart from one that another program in
        // the terminal reports first. Another one later says that one of them is
        // not, and nobody can say which. A conversation that was made shorter
        // keeps its id.
        let id = report.session.as_deref().filter(|id| is_session_id(id));
        let here = report.folder.as_deref() == Some(self.folder.as_str());
        match (&bound.session, id) {
            (None, Some(id)) if here => bound.session = Some(id.to_owned()),
            (Some(known), Some(id)) if known != id => bound.changed = true,
            _ => {}
        }
    }

    /// The conversation that a run is in from now on, for a tool whose new
    /// session Goober names. None when that is not certain, and then it cannot
    /// be resumed.
    ///
    /// It has to be one of this folder. And it is the one that Goober has asked
    /// for, or the tool itself says that it has begun another one. Something
    /// that runs in the tool, such as a second one, cannot say that.
    fn session_of(&self, report: &Report, by_the_tool: bool) -> Option<String> {
        let id = report.session.as_deref().filter(|id| is_session_id(id))?;
        let here = report.folder.as_deref() == Some(self.folder.as_str());
        let asked = self.session.as_deref() == Some(id);
        (here && (asked || by_the_tool)).then(|| id.to_owned())
    }
}

fn step((step, at): (Step, u64)) -> CodingStep {
    CodingStep {
        kind: step.as_str().to_owned(),
        // From microseconds.
        at: i64::try_from(at / 1000).unwrap_or(i64::MAX),
    }
}

fn stored(status: &Status, bound: &Bound) -> Stored {
    let details = status.details();
    Stored {
        state: status.state(),
        reason: details.reason,
        running: details.running,
        wakeups: details.wakeups,
        session: bound.session.clone(),
        changed: bound.changed,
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
        let claude = goober_agents::registry::named("claude").expect("there");
        let live = || Live::new(Id::new(), Id::new(), <_>::default(), None, claude).0;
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
