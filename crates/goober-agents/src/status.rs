//! What state a coding run is in.
//!
//! The one table that says so. It goes by what the tool reports, by whether its
//! terminal shows anything, and by keys that the user presses. It says only what
//! is known, and when it cannot be known any more it says [`State::Unknown`]:
//! no run is "working" because a report got lost.
//!
//! | State | Begins | Ends |
//! |---|---|---|
//! | Starting | The program was started | A session starts. After ten seconds without one: needs you, `not_reported` |
//! | Idle | A session started, the user interrupted a turn, or looked at one that was done | A prompt |
//! | Working | A prompt, a tool was used, or the user answered | A row below |
//! | Needs you | The tool asks for something | The user answers, the tool is used, the turn ends |
//! | Done | A turn ended. Servers may go on and wakeups be planned | A prompt, or the user looks at it |
//! | Working, in background | A turn ended, and agents of the session go on | The next turn ends |
//! | Errored | A turn ended with an error of the provider | A prompt |
//! | Unknown | Working, and for two minutes no report and nothing on the terminal. Or the program is stopped by a signal | Any report. Or the program goes on |
//!
//! Parked, ended and lost are not here: they are about the program and not about
//! what it does.
//!
//! Reports can arrive in another order than they happened, because the tool does
//! not wait for all of its hooks. So each has the time at which its hook began,
//! and one from before the last beginning or end of a turn is too late to say
//! anything. Nor does a tool that was used say that work goes on, when its hook
//! began in the first five seconds after a turn: on a busy machine the hook of
//! the last tool can begin after the one for the end.

use std::time::Duration;

use crate::{Asks, Background, Event, Question, Step, ToolUse};

/// How long the table waits. Shorter only in tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waits {
    /// For a session to start.
    pub start: Duration,
    /// For any sign of work.
    pub sign: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Self {
            start: Duration::from_secs(10),
            sign: Duration::from_secs(120),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Starting,
    Idle,
    Working,
    NeedsYou,
    Done,
    WorkingBackground,
    Errored,
    Unknown,
}

impl State {
    pub const ALL: [Self; 8] = [
        Self::Starting,
        Self::Idle,
        Self::Working,
        Self::NeedsYou,
        Self::Done,
        Self::WorkingBackground,
        Self::Errored,
        Self::Unknown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Idle => "idle",
            Self::Working => "working",
            Self::NeedsYou => "needs_you",
            Self::Done => "done",
            Self::WorkingBackground => "working_background",
            Self::Errored => "errored",
            Self::Unknown => "unknown",
        }
    }
}

/// Why a state is what it is, where the state alone does not say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Needs you: no session has started. The tool may be asking something
    /// before that, such as whether it may work in this folder.
    NotReported,
    /// Needs you: it waits for permission or an answer.
    Question,
    /// Unknown: no sign of work.
    Silent,
    /// Unknown: the program is stopped.
    Stopped,
    /// Starting: nothing has reported for a while, from a tool that says nothing
    /// before its first turn and whose hooks may not be trusted. Goober only
    /// knows that the program is running.
    Untracked,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotReported => "not_reported",
            Self::Question => "question",
            Self::Silent => "silent",
            Self::Stopped => "stopped",
            Self::Untracked => "untracked",
        }
    }
}

/// In microseconds, as the times of reports are. Far more than a hook runs.
const LATE: u64 = 5_000_000;

/// What can be seen of the program from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signs {
    /// How much it has printed since it was started.
    pub output: u64,
    /// A signal has stopped it, and it does nothing until another one.
    pub stopped: bool,
}

/// Why a run cannot be parked now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    /// Not in a state between two turns.
    State,
    /// Something would be ended with it.
    Background,
    /// The tool does not say what else runs.
    BackgroundUnknown,
}

/// What somebody who looks is told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    pub reason: Option<Reason>,
    pub question: Option<Question>,
    /// How often it has asked something. Tells two questions apart that say the
    /// same.
    pub asked: u64,
    pub tool: Option<String>,
    /// Things that run beside the session, as far as is known.
    pub running: usize,
    pub wakeups: usize,
    /// What it did last, and when the hook for that began.
    pub last_step: Option<(Step, u64)>,
}

/// One run, from the start of its program.
#[derive(Debug, Clone)]
pub struct Status {
    waits: Waits,
    state: State,
    reason: Option<Reason>,
    asks: Option<Asks>,
    asked: u64,
    /// Where to go back to once a question of a subagent was answered, or the
    /// program goes on.
    before: State,
    /// What was told at the end of the last turn.
    background: Background,
    /// How many things were sent to the background since.
    sent_off: usize,
    /// The last turn ended in a way that tells what goes on after it.
    told: bool,
    /// When the hook began that last told of a beginning or an end.
    turn_at: u64,
    last_step: Option<(Step, u64)>,
    /// When this state began, and when there was the last sign of work.
    since: Duration,
    sign: Duration,
    output: u64,
    /// Silence at the start says nothing: see [`Status::quiet_start`].
    quiet_start: bool,
}

impl Status {
    /// For a tool whose first report comes with its first turn, and whose hooks
    /// the user may not have trusted. A start without a report is then no
    /// question: the run stays starting, with [`Reason::Untracked`].
    #[must_use]
    pub fn quiet_start(mut self) -> Self {
        self.quiet_start = true;
        self
    }

    /// `now` counts from any moment that stays the same, here and below.
    pub fn new(waits: Waits, now: Duration) -> Self {
        Self {
            waits,
            state: State::Starting,
            reason: None,
            asks: None,
            asked: 0,
            before: State::Starting,
            // Nothing runs yet, so this is known.
            background: Background {
                agents: Some(0),
                ..Background::default()
            },
            sent_off: 0,
            told: false,
            turn_at: 0,
            last_step: None,
            since: now,
            sign: now,
            output: 0,
            quiet_start: false,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn details(&self) -> Details {
        let asks = self.asks.as_ref();
        let running = self.background.agents.unwrap_or(0) + self.background.others;
        Details {
            reason: self.reason,
            question: asks.and_then(|it| it.question.clone()),
            asked: self.asked,
            tool: asks.and_then(|it| it.tool.clone()),
            running: running + self.sent_off,
            wakeups: self.background.wakeups,
            last_step: self.last_step,
        }
    }

    /// Whether the program can be ended without losing anything.
    pub fn may_park(&self) -> Result<(), Busy> {
        if !matches!(self.state, State::Done | State::Idle) {
            return Err(Busy::State);
        }
        let background = &self.background;
        match background.agents {
            None => Err(Busy::BackgroundUnknown),
            Some(agents) if agents + background.others + background.wakeups + self.sent_off > 0 => {
                Err(Busy::Background)
            }
            Some(_) => Ok(()),
        }
    }

    /// The tool reported this, with a hook that began at `at`.
    pub fn report(&mut self, event: Event, at: u64, now: Duration) {
        self.sign = now;
        // No hook runs for longer than this: one that seems to have was not
        // late, but the clock of the machine was set back.
        let late = |than: u64| at < than && than - at < LATE;
        // Also when it comes after the end of its turn. It has happened.
        if let Event::ToolUsed(used) = &event
            && !self.last_step.is_some_and(|(_, last)| late(last))
        {
            self.last_step = Some((used.step, at));
        }
        // A hook that the tool does not wait for can even begin after the turn
        // is over, though it is about something in it. A turn that has really
        // begun says so first.
        let between = matches!(
            self.state,
            State::Idle | State::Done | State::WorkingBackground | State::Errored
        );
        let straggles = matches!(event, Event::ToolUsed(_))
            && between
            && at.saturating_sub(self.turn_at) < LATE;
        // Or it comes from before the turn that this is about.
        if straggles || late(self.turn_at) {
            if let Event::ToolUsed(used) = event {
                // What was said at the end of a turn has it already.
                self.sent_off += usize::from(used.goes_on && !self.told);
            }
            return;
        }
        // Whatever comes, the program is not stopped.
        if self.reason == Some(Reason::Stopped) {
            self.go(self.before, now);
        }
        match event {
            // Another conversation in the same program does not say that what
            // the last one has started is gone.
            Event::Started => {
                self.turn_at = at;
                self.go(State::Idle, now);
            }
            Event::Compacted => {
                if self.state == State::Starting || self.reason == Some(Reason::NotReported) {
                    self.go(State::Idle, now);
                }
            }
            Event::Prompted => {
                self.turn_at = at;
                self.go(State::Working, now);
            }
            Event::ToolUsed(used) => self.tool_used(&used, now),
            Event::Asks(asks) => self.asks(Some(asks), now),
            Event::StillAsks => {
                if self.state != State::NeedsYou {
                    self.asks(None, now);
                }
            }
            Event::Answered => self.answered(now),
            Event::TurnEnded(background) => {
                self.turn_at = at;
                let agents = background.agents.unwrap_or(0);
                self.background = background;
                (self.sent_off, self.told) = (0, true);
                let next = if agents > 0 {
                    State::WorkingBackground
                } else {
                    State::Done
                };
                self.go(next, now);
            }
            Event::TurnFailed => {
                (self.turn_at, self.told) = (at, false);
                self.go(State::Errored, now);
            }
            Event::Interrupted => {
                (self.turn_at, self.told) = (at, false);
                self.go(State::Idle, now);
            }
        }
    }

    fn tool_used(&mut self, used: &ToolUse, now: Duration) {
        self.sent_off += usize::from(used.goes_on);
        if self.state == State::NeedsYou {
            // Tools run side by side. One that is done says nothing about a
            // question that another one asks.
            let other = self.asks.as_ref().is_some_and(|asks| {
                let known = asks.tool.is_some() && used.tool.is_some();
                asks.in_subagent != used.in_subagent || (known && asks.tool != used.tool)
            });
            if !other {
                self.answered(now);
            }
            return;
        }
        let next = match self.state {
            // The turn is over, and an agent of it goes on.
            State::Idle | State::Done | State::WorkingBackground if used.in_subagent => {
                State::WorkingBackground
            }
            _ => State::Working,
        };
        self.go(next, now);
    }

    fn asks(&mut self, asks: Option<Asks>, now: Duration) {
        if self.state != State::NeedsYou {
            self.before = self.state;
        }
        self.go(State::NeedsYou, now);
        self.reason = Some(Reason::Question);
        self.asks = asks;
        self.asked += 1;
    }

    /// The user typed something that can be an answer, or it is known that they
    /// gave one.
    pub fn answered(&mut self, now: Duration) {
        if self.state != State::NeedsYou {
            return;
        }
        let of_subagent = self.asks.as_ref().is_some_and(|it| it.in_subagent);
        let next = match self.reason {
            Some(Reason::NotReported) => State::Starting,
            _ if of_subagent && self.before == State::WorkingBackground => self.before,
            _ => State::Working,
        };
        self.go(next, now);
    }

    /// The user has looked at it.
    pub fn seen(&mut self, now: Duration) {
        if self.state == State::Done {
            self.go(State::Idle, now);
        }
    }

    /// Look at the program. Often enough, or the waits get longer.
    pub fn look(&mut self, signs: Signs, now: Duration) {
        if signs.output != self.output {
            self.output = signs.output;
            self.sign = now;
        }
        let is_stopped = self.reason == Some(Reason::Stopped);
        if signs.stopped && !is_stopped {
            // With its question, if it has one: that is still open.
            let (before, asks) = (self.state, self.asks.take());
            self.go(State::Unknown, now);
            self.reason = Some(Reason::Stopped);
            (self.before, self.asks) = (before, asks);
        } else if is_stopped && !signs.stopped {
            let asks = self.asks.take();
            let was_asking = self.before == State::NeedsYou;
            self.go(self.before, now);
            if was_asking {
                self.reason = Some(Reason::Question);
                self.asks = asks;
            }
            self.sign = now;
        } else if self.state == State::Starting
            && now.saturating_sub(self.since) >= self.waits.start
        {
            if self.quiet_start {
                self.reason = Some(Reason::Untracked);
            } else {
                self.go(State::NeedsYou, now);
                self.reason = Some(Reason::NotReported);
            }
        } else if self.state == State::Working && now.saturating_sub(self.sign) >= self.waits.sign {
            self.go(State::Unknown, now);
            self.reason = Some(Reason::Silent);
        }
    }

    fn go(&mut self, state: State, now: Duration) {
        if self.state != state {
            self.since = now;
        }
        self.state = state;
        self.reason = None;
        self.asks = None;
        if state == State::Working {
            self.sign = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::About;

    const fn sec(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// A run, and the time that goes on by a second with each step.
    struct Run {
        status: Status,
        now: Duration,
        at: u64,
        output: u64,
    }

    impl Run {
        fn new() -> Self {
            Self {
                status: Status::new(Waits::default(), sec(0)),
                now: sec(0),
                at: 0,
                output: 0,
            }
        }

        fn after(events: &[Event]) -> Self {
            let mut run = Self::new();
            for event in events {
                run.on(event.clone());
            }
            run
        }

        fn on(&mut self, event: Event) -> State {
            self.now += sec(1);
            self.at += 1000;
            self.status.report(event, self.at, self.now);
            self.status.state()
        }

        fn types(&mut self) -> State {
            self.now += sec(1);
            self.status.answered(self.now);
            self.status.state()
        }

        /// Time goes by, with the terminal showing something each second or not.
        fn wait(&mut self, seconds: u64, prints: bool) -> State {
            for _ in 0..seconds {
                self.now += sec(1);
                self.output += u64::from(prints);
                self.look(false);
            }
            self.status.state()
        }

        fn look(&mut self, stopped: bool) -> State {
            let signs = Signs {
                output: self.output,
                stopped,
            };
            self.status.look(signs, self.now);
            self.status.state()
        }

        fn reason(&self) -> Option<Reason> {
            self.status.details().reason
        }
    }

    fn used(tool: &str) -> Event {
        Event::ToolUsed(ToolUse {
            tool: Some(tool.to_owned()),
            ..ToolUse::default()
        })
    }

    fn used_by_agent(tool: &str) -> Event {
        Event::ToolUsed(ToolUse {
            tool: Some(tool.to_owned()),
            in_subagent: true,
            ..ToolUse::default()
        })
    }

    fn asks(tool: &str, in_subagent: bool) -> Event {
        Event::Asks(Asks {
            tool: Some(tool.to_owned()),
            question: Question::new(About::CommandLine, "ls"),
            in_subagent,
        })
    }

    fn ended(agents: Option<usize>, others: usize, wakeups: usize) -> Event {
        Event::TurnEnded(Background {
            agents,
            others,
            wakeups,
        })
    }

    const WORKING: [Event; 2] = [Event::Started, Event::Prompted];

    #[test]
    fn status_machine() {
        let mut run = Run::new();
        assert_eq!(run.status.state(), State::Starting);
        assert_eq!(run.on(Event::Started), State::Idle);
        assert_eq!(run.on(Event::Prompted), State::Working);
        assert_eq!(run.on(used("Read")), State::Working);

        // Approve, and the tool takes a long time.
        assert_eq!(run.on(asks("Bash", false)), State::NeedsYou);
        assert_eq!(run.reason(), Some(Reason::Question));
        assert_eq!(run.status.details().question.expect("there").text, "ls");
        assert_eq!(run.types(), State::Working);
        assert_eq!(run.status.details().question, None, "it is gone");
        assert_eq!(run.wait(600, true), State::Working);
        assert_eq!(run.on(used("Bash")), State::Working);

        // Deny, after which it goes on with something else and ends.
        run.on(asks("Bash", false));
        assert_eq!(run.status.details().asked, 2, "the same again is another");
        assert_eq!(run.types(), State::Working);
        assert_eq!(run.on(ended(Some(0), 0, 0)), State::Done);
        assert_eq!(run.on(Event::Prompted), State::Working);

        // Escape while it works, and at a question.
        assert_eq!(run.on(Event::Interrupted), State::Idle);
        run.on(Event::Prompted);
        run.on(asks("Bash", false));
        run.types();
        assert_eq!(run.on(Event::Interrupted), State::Idle);

        run.on(Event::Prompted);
        assert_eq!(run.on(Event::TurnFailed), State::Errored);
        assert_eq!(run.wait(600, false), State::Errored);
        assert_eq!(run.on(Event::Prompted), State::Working);

        // The user looks at it.
        run.on(ended(Some(0), 0, 0));
        run.status.seen(run.now);
        assert_eq!(run.status.state(), State::Idle);
        run.status.seen(run.now);
        run.at += LATE;
        assert_eq!(run.on(used("Bash")), State::Working, "from idle");
        run.on(ended(Some(0), 0, 0));
        run.at += LATE;
        assert_eq!(run.on(used("Bash")), State::Working, "from done");
    }

    /// Its hook began after that for the end of the turn.
    #[test]
    fn the_last_tool_does_not_begin_another_turn() {
        for end in [
            ended(Some(0), 0, 0),
            ended(Some(1), 0, 0),
            Event::Interrupted,
            Event::TurnFailed,
        ] {
            let mut run = Run::after(&WORKING);
            let state = run.on(end);
            assert_eq!(run.on(used("Read")), state);
            assert_eq!(run.on(used_by_agent("Read")), state);
            assert_eq!(run.on(Event::Prompted), State::Working);
            assert_eq!(run.on(used("Read")), State::Working);
        }
    }

    #[test]
    fn what_goes_on_in_the_background() {
        for (event, state, running, wakeups) in [
            (ended(Some(1), 0, 0), State::WorkingBackground, 1, 0),
            (ended(Some(1), 2, 1), State::WorkingBackground, 3, 1),
            (ended(Some(0), 2, 0), State::Done, 2, 0),
            (ended(Some(0), 0, 1), State::Done, 0, 1),
            (ended(None, 0, 0), State::Done, 0, 0),
        ] {
            let mut run = Run::after(&WORKING);
            assert_eq!(run.on(event.clone()), state, "{event:?}");
            let details = run.status.details();
            assert_eq!((details.running, details.wakeups), (running, wakeups));
            // It goes on for as long as the program does.
            assert_eq!(run.wait(10_000, false), state, "{event:?}");
            assert_eq!(run.on(Event::Prompted), State::Working);
            assert_eq!(run.on(ended(Some(0), 0, 0)), State::Done);
        }
        // An agent that goes on after the turn says so itself.
        for before in [
            ended(Some(0), 0, 0),
            Event::Interrupted,
            ended(Some(1), 0, 0),
        ] {
            let mut run = Run::after(&WORKING);
            run.on(before);
            run.at += LATE;
            assert_eq!(run.on(used_by_agent("Read")), State::WorkingBackground);
            assert_eq!(run.on(asks("Bash", true)), State::NeedsYou);
            assert_eq!(run.types(), State::WorkingBackground, "back to what it was");
        }
        let mut run = Run::after(&WORKING);
        assert_eq!(
            run.on(used_by_agent("Read")),
            State::Working,
            "within a turn"
        );
    }

    /// The question whether it may work in this folder comes before any hook.
    #[test]
    fn nothing_is_reported_at_first() {
        let mut run = Run::new();
        assert_eq!(run.wait(9, true), State::Starting);
        assert_eq!(run.wait(1, true), State::NeedsYou);
        assert_eq!(run.reason(), Some(Reason::NotReported));
        assert_eq!(run.wait(600, true), State::NeedsYou);
        // The user answers it, and then it starts. Or it does not.
        let mut other = Run {
            status: run.status.clone(),
            ..run
        };
        assert_eq!(run.types(), State::Starting);
        assert_eq!(run.on(Event::Started), State::Idle);
        other.types();
        assert_eq!(other.wait(10, false), State::NeedsYou);
        assert_eq!(other.on(Event::Started), State::Idle, "it clears this too");
    }

    /// A tool that reports nothing before its first turn, maybe never: only that
    /// its program runs is known, and that is no question.
    #[test]
    fn a_quiet_start_is_only_running() {
        let mut run = Run::new();
        run.status = run.status.quiet_start();
        assert_eq!(run.wait(9, true), State::Starting);
        assert_eq!(run.reason(), None);
        assert_eq!(run.wait(1, true), State::Starting);
        assert_eq!(run.reason(), Some(Reason::Untracked));
        // Whatever the user types, and however long.
        assert_eq!(run.types(), State::Starting);
        assert_eq!(run.wait(3600, true), State::Starting);
        assert_eq!(run.wait(3600, false), State::Starting);
        assert_eq!(run.reason(), Some(Reason::Untracked));
        assert_eq!(run.look(true), State::Unknown, "a stopped program");
        assert_eq!(run.look(false), State::Starting);
        assert!(run.status.may_park().is_err());
        // Once its hooks report, it is like any other.
        assert_eq!(run.on(Event::Started), State::Idle);
        assert_eq!(run.reason(), None);
        assert_eq!(run.on(Event::Prompted), State::Working);
    }

    #[test]
    fn work_without_a_sign_is_unknown() {
        let mut run = Run::after(&WORKING);
        assert_eq!(run.wait(119, false), State::Working);
        assert_eq!(run.wait(1, true), State::Working, "it printed something");
        assert_eq!(run.wait(119, false), State::Working);
        assert_eq!(run.on(used("Read")), State::Working, "or reported");
        assert_eq!(run.wait(120, false), State::Unknown);
        assert_eq!(run.reason(), Some(Reason::Silent));
        assert_eq!(run.wait(10, true), State::Unknown, "printing is no report");
        for event in [used("Read"), Event::Prompted] {
            let mut run = Run {
                status: run.status.clone(),
                ..run
            };
            assert_eq!(run.on(event), State::Working);
        }
        let mut again = Run {
            status: run.status.clone(),
            ..run
        };
        assert_eq!(again.on(asks("Bash", false)), State::NeedsYou);
        assert_eq!(run.on(ended(Some(0), 0, 0)), State::Done);
        // The other states say nothing about work.
        for event in [Event::Started, ended(Some(0), 0, 0), Event::TurnFailed] {
            let mut run = Run::after(&[Event::Started, event]);
            let state = run.status.state();
            assert_eq!(run.wait(1000, false), state);
        }
    }

    #[test]
    fn a_stopped_program_does_nothing() {
        let question = [Event::Started, Event::Prompted, asks("Bash", false)];
        let background = [Event::Started, Event::Prompted, ended(Some(1), 0, 0)];
        for events in [&WORKING[..], &WORKING[..1], &question, &background] {
            let mut run = Run::after(events);
            let (state, details) = (run.status.state(), run.status.details());
            assert_eq!(run.look(true), State::Unknown);
            assert_eq!(run.reason(), Some(Reason::Stopped));
            assert_eq!(run.look(true), State::Unknown);
            // It goes on where it was.
            assert_eq!(run.look(false), state);
            assert_eq!(run.status.details(), details);
            // Or a report says that it does.
            run.look(true);
            assert_eq!(run.on(Event::Prompted), State::Working);
            assert_eq!(run.reason(), None);
        }
    }

    /// Hooks that the tool does not wait for arrive when they like.
    #[test]
    fn late_reports_change_nothing() {
        let mut run = Run::after(&WORKING);
        let late = run.at + 500;
        run.on(ended(Some(0), 0, 0));
        for event in [
            used("Bash"),
            asks("Bash", false),
            Event::Interrupted,
            Event::StillAsks,
        ] {
            run.status.report(event, late, run.now);
            assert_eq!(run.status.state(), State::Done);
        }
        // The next prompt is faster than the end of the hook for Escape.
        let mut run = Run::after(&WORKING);
        let interrupted = run.at + 500;
        run.on(Event::Prompted);
        run.status.report(Event::Interrupted, interrupted, run.now);
        assert_eq!(run.status.state(), State::Working);
        // Within a turn a question counts even if it was overtaken.
        let mut run = Run::after(&WORKING);
        let asked = run.at + 500;
        run.on(used("Read"));
        run.status.report(asks("Bash", false), asked, run.now);
        assert_eq!(run.status.state(), State::NeedsYou);

        // What goes on in the background counts all the same, once.
        let server = Event::ToolUsed(ToolUse {
            goes_on: true,
            ..ToolUse::default()
        });
        for (end, may) in [
            (Event::Interrupted, Err(Busy::Background)),
            (ended(Some(0), 0, 0), Ok(())),
        ] {
            let mut run = Run::after(&WORKING);
            let late = run.at + 500;
            run.on(end);
            run.status.report(server.clone(), late, run.now);
            assert_eq!(run.status.may_park(), may);
        }
    }

    #[test]
    fn the_last_step() {
        let step = |step| {
            Event::ToolUsed(ToolUse {
                step,
                ..ToolUse::default()
            })
        };
        let last = |run: &Run| run.status.details().last_step.map(|(step, _)| step);
        let mut run = Run::after(&WORKING);
        assert_eq!(last(&run), None);
        run.on(step(Step::Edited));
        let edited = run.at;
        run.on(step(Step::Ran));
        assert_eq!(run.status.details().last_step, Some((Step::Ran, run.at)));
        // One that was overtaken is not the last.
        run.status.report(step(Step::Read), edited + 500, run.now);
        assert_eq!(last(&run), Some(Step::Ran));
        // One that comes after its turn is, and changes no state.
        let late = run.at + 500;
        run.on(ended(Some(0), 0, 0));
        run.status.report(step(Step::Web), late, run.now);
        assert_eq!(last(&run), Some(Step::Web));
        assert_eq!(run.status.state(), State::Done);
        // Nothing but another step takes its place.
        for event in [Event::Prompted, Event::TurnFailed, Event::Started] {
            run.on(event);
            assert_eq!(last(&run), Some(Step::Web));
        }
        run.at = 0;
        run.on(step(Step::Searched));
        assert_eq!(last(&run), Some(Step::Web), "by a few seconds");
        run.at = 3_600_000_000;
        run.on(step(Step::Read));
        run.at = 0;
        run.on(step(Step::Searched));
        assert_eq!(last(&run), Some(Step::Searched), "the clock was set back");
    }

    /// Otherwise nothing would count until it is as late again as it was.
    #[test]
    fn the_clock_is_set_back() {
        let mut run = Run::new();
        run.at = 3_600_000_000;
        run.on(Event::Prompted);
        run.at = 10_000_000;
        assert_eq!(run.on(ended(Some(0), 0, 0)), State::Done);
        assert_eq!(run.on(Event::Prompted), State::Working);
    }

    /// `/clear` ends no server.
    #[test]
    fn another_conversation_in_the_same_program() {
        let mut run = Run::after(&WORKING);
        run.on(ended(Some(0), 1, 0));
        assert_eq!(run.on(Event::Started), State::Idle);
        assert_eq!(run.status.may_park(), Err(Busy::Background));
    }

    /// Several tools at once, of which one has to ask.
    #[test]
    fn another_tool_does_not_answer_a_question() {
        let mut run = Run::after(&WORKING);
        run.on(asks("Bash", false));
        assert_eq!(run.on(used("Read")), State::NeedsYou);
        assert_eq!(run.on(used_by_agent("Bash")), State::NeedsYou);
        assert!(run.status.details().question.is_some());
        assert_eq!(run.on(used("Bash")), State::Working);
        // The tool says that it still waits, after a key that was no answer.
        run.on(asks("Bash", false));
        run.types();
        assert_eq!(run.on(Event::StillAsks), State::NeedsYou);
        assert_eq!(
            run.status.details().question,
            None,
            "nobody knows it any more"
        );
        assert_eq!(run.on(used("Read")), State::Working);
        // While it is known, it stays.
        run.on(asks("Bash", false));
        run.on(Event::StillAsks);
        assert!(run.status.details().question.is_some());
        assert_eq!(run.on(Event::Answered), State::Working);
        assert_eq!(run.types(), State::Working, "keys mean nothing then");
    }

    #[test]
    fn a_shorter_conversation_is_no_new_one() {
        let mut run = Run::after(&WORKING);
        assert_eq!(run.on(Event::Compacted), State::Working);
        run.on(ended(Some(1), 0, 0));
        assert_eq!(run.on(Event::Compacted), State::WorkingBackground);
        let mut run = Run::new();
        assert_eq!(run.on(Event::Compacted), State::Idle);
    }

    #[test]
    fn when_a_run_may_be_parked() {
        let after = |events: &[Event]| Run::after(events).status.may_park();
        let done = |event: Event| after(&[Event::Started, Event::Prompted, event]);
        assert_eq!(after(&[Event::Started]), Ok(()));
        assert_eq!(done(ended(Some(0), 0, 0)), Ok(()));
        assert_eq!(done(Event::Interrupted), Ok(()));
        for event in [ended(Some(0), 1, 0), ended(Some(0), 0, 1)] {
            assert_eq!(done(event), Err(Busy::Background));
        }
        assert_eq!(done(ended(None, 0, 0)), Err(Busy::BackgroundUnknown));
        for event in [
            used("Read"),
            asks("Bash", false),
            Event::TurnFailed,
            ended(Some(1), 0, 0),
        ] {
            assert_eq!(done(event), Err(Busy::State));
        }
        assert_eq!(after(&[]), Err(Busy::State));
        // Looking at it, or stopping it, does not end what runs beside it.
        let mut run = Run::after(&[Event::Started, ended(Some(0), 1, 0)]);
        run.status.seen(run.now);
        assert_eq!(run.status.may_park(), Err(Busy::Background));
        let server = Event::ToolUsed(ToolUse {
            goes_on: true,
            ..ToolUse::default()
        });
        assert_eq!(
            after(&[Event::Started, Event::Prompted, server, Event::Interrupted]),
            Err(Busy::Background)
        );
    }
}
