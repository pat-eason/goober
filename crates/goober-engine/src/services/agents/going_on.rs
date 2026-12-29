//! Going on with a run that there is, with a text of another service.
//!
//! The text is the one argument of a program that is started anew, in the
//! conversation of the run. So the program that runs now has to end first, and
//! that is only right between two turns. [`Agents::takes`] says how it stands with
//! that, and [`Agents::go_on`] does it.

use std::sync::Arc;

use goober_protocol::agents::{CodingRun, ResumeCodingRun};
use goober_protocol::workspace::Versioned;
use goober_store::{Id, Reader, WriteTx};

use crate::connection::AppOrigin;
use crate::services::workspace::{WorkspaceError, versioned};

use super::{Agents, rows, to_its_end, tool};

/// Who has written down that a run gets a text. Its rows have to say the same as
/// the row of the run, so it writes them in the same transactions.
pub(in crate::services) trait Delivery: Send + Sync + 'static {
    /// Right before the program that runs is ended for it. With an error it runs on, and
    /// nothing is started.
    fn look(&self, db: &Reader<'_>) -> Result<(), WorkspaceError>;

    /// In the transaction that says that the run goes on, before its program is
    /// started. `argument` is what that program gets, to the letter. An error
    /// undoes it, and nothing is started.
    ///
    /// When the engine dies after this, whether the run has a terminal since then
    /// says whether there can have been a program: that is entered before one is
    /// started.
    fn enter(&self, tx: &mut WriteTx<'_>, run: &Id, argument: &str) -> Result<(), WorkspaceError>;

    /// Its program runs, with the text.
    fn started(&self, _tx: &mut WriteTx<'_>, _run: &Id) -> Result<(), WorkspaceError> {
        Ok(())
    }

    /// The program could not be started, so nobody got it. In the transaction that
    /// says so of the run.
    fn not_started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError>;
}

/// What a run goes on with.
pub(in crate::services) struct ResumeRun {
    pub(in crate::services) id: String,
    /// See [`ResumeCodingRun`].
    pub(in crate::services) prompt: Option<String>,
    /// Whoever has to know. Only for one with a text.
    pub(in crate::services) delivery: Option<Arc<dyn Delivery>>,
    /// How it stood with the run when somebody decided this. To find the tool can
    /// take a while, and in that time the user can begin a turn and break it off.
    /// Then nothing is ended.
    pub(in crate::services) stood: Option<Takes>,
    /// The conversation that this is for. If the run is in another one by then,
    /// nothing is ended and nothing is started. None when nobody has said which.
    pub(in crate::services) conversation: Option<String>,
    pub(in crate::services) cols: u16,
    pub(in crate::services) rows: u16,
}

impl From<ResumeCodingRun> for ResumeRun {
    fn from(params: ResumeCodingRun) -> Self {
        Self {
            id: params.id,
            prompt: params.prompt,
            delivery: None,
            stood: None,
            conversation: None,
            cols: params.cols,
            rows: params.rows,
        }
    }
}

/// How it stands with a run, for somebody who has a text for it.
pub(in crate::services) struct Stands {
    pub(in crate::services) run: CodingRun,
    pub(in crate::services) takes: Takes,
    /// The one that it is in, as its tool calls it. None while nobody is certain.
    pub(in crate::services) conversation: Option<String>,
    /// Nothing was said in that yet, so the run begins with the text.
    pub(in crate::services) is_empty: bool,
    /// The last event that is in this. What came after it, nobody has seen yet who
    /// has only seen this.
    pub(in crate::services) seq: u64,
}

impl Stands {
    /// Whether it is certain that the run is not in this conversation any more. One
    /// that did not know its own yet can have got one since.
    pub(in crate::services) fn is_elsewhere(&self, than: Option<&str>) -> bool {
        self.run.session_changed || (than.is_some() && self.conversation.as_deref() != than)
    }
}

/// Another conversation than the one that a text is for.
pub(in crate::services) fn elsewhere() -> WorkspaceError {
    WorkspaceError::refused(
        "conversation_changed",
        "this run is in another conversation now; look at it again",
    )
}

/// Whether a run can go on with a text now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services) enum Takes {
    /// It has nothing to do, and its program can be ended for this.
    Now,
    /// The same, but its turn was broken off. Whether it had done what it was to do
    /// is for the user to say.
    Interrupted,
    /// Its program has ended, and its conversation can go on.
    Resumes,
    Later(Until),
    /// However long somebody waits.
    Never(Why),
}

/// What has to be over first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services) enum Until {
    /// A turn of it.
    Turn,
    Question,
    /// Something that it has started, or a time at which it wakes up.
    Background,
    /// An error. The user has to look at that in its terminal.
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services) enum Why {
    /// The tool never says what goes on beside it. Once the user has ended the
    /// program, the conversation can go on.
    CannotPark,
    /// Nobody is certain which conversation it is.
    Conversation,
}

/// What the events say about the program that runs now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Turns {
    /// The state from before the one that it is in.
    pub(super) was: Option<String>,
    /// It was started with a text.
    pub(super) has_text: bool,
    /// It has begun a turn since it was started.
    pub(super) has_worked: bool,
}

impl Agents {
    /// A run, and whether it can go on with a text now. Changes nothing. By the
    /// time that somebody acts on it, it can be another answer.
    pub(in crate::services) async fn stands(&self, id: &str) -> Result<Stands, WorkspaceError> {
        let id = id.to_owned();
        let read = self.read(move |r| {
            let turns = rows::turns(r, &id)?;
            versioned(r, (rows::find(r, &id)?, turns, rows::is_empty(r, &id)?))
        });
        let Versioned { seq, value } = read.await?;
        let (rows::Found { mut run, session }, turns, is_empty) = value;
        self.add_live(&mut run);
        let tells = tool::adapter(&run.tool)?.tells_background();
        Ok(Stands {
            takes: takes(&run, &turns, tells),
            run,
            conversation: session,
            is_empty,
            seq,
        })
    }

    /// Like [`Agents::resume`]. When nothing was started, the origin comes back:
    /// the user has not got what they asked for.
    pub(in crate::services) async fn go_on(
        &self,
        origin: AppOrigin,
        run: ResumeRun,
    ) -> Result<Versioned<CodingRun>, (Option<AppOrigin>, WorkspaceError)> {
        let service = self.clone();
        let done = to_its_end(async move {
            Ok(match service.resume_now(&origin, run).await {
                Ok(run) => Ok(run),
                Err(err) => Err((Some(origin), err)),
            })
        });
        done.await.unwrap_or_else(|err| Err((None, err)))
    }
}

fn takes(run: &CodingRun, turns: &Turns, tells_background: bool) -> Takes {
    let is_known = run.can_resume && !run.session_changed;
    if rows::OVER.contains(&run.state.as_str()) {
        return match is_known {
            true => Takes::Resumes,
            false => Takes::Never(Why::Conversation),
        };
    }
    if !tells_background {
        return Takes::Never(Why::CannotPark);
    }
    // A tool says which conversation it is in before its first turn. So one that has
    // worked and isn't in a certain one has lost it, and could be given another one
    // while a text waits, which nobody has seen.
    if run.session_changed || (turns.has_worked && !is_known) {
        return Takes::Never(Why::Conversation);
    }
    let live = run.live.as_ref();
    let goes_on = live.is_some_and(|it| it.running > 0 || it.wakeups > 0);
    match run.state.as_str() {
        // It has not begun with what it was started with.
        "idle" if turns.has_text && !turns.has_worked => Takes::Later(Until::Turn),
        "idle" | "done" if !is_known => Takes::Never(Why::Conversation),
        "idle" | "done" if goes_on => Takes::Later(Until::Background),
        // The user has looked at one that was done, or there was no turn yet.
        "idle" if turns.has_worked && turns.was.as_deref() != Some("done") => Takes::Interrupted,
        "idle" | "done" => Takes::Now,
        "needs_you" => Takes::Later(Until::Question),
        "working_background" => Takes::Later(Until::Background),
        "errored" => Takes::Later(Until::Error),
        _ => Takes::Later(Until::Turn),
    }
}

#[cfg(test)]
mod tests {
    use goober_protocol::agents::CodingRunLive;
    use goober_protocol::workspace::StoredText;

    use super::*;

    fn run(state: &str) -> CodingRun {
        CodingRun {
            id: String::new(),
            project_id: String::new(),
            session_id: None,
            tool: String::new(),
            folder: StoredText::Purged,
            state: state.to_owned(),
            terminal_id: None,
            last_title: None,
            can_resume: true,
            session_changed: false,
            created_at: 0,
            changed_at: 0,
            live: Some(CodingRunLive::default()),
        }
    }

    fn after(was: &str) -> Turns {
        Turns {
            was: Some(was.to_owned()),
            has_text: false,
            has_worked: true,
        }
    }

    #[test]
    fn only_between_two_turns() {
        let of = |state: &str| takes(&run(state), &after("working"), true);
        assert_eq!(of("done"), Takes::Now);
        assert_eq!(of("idle"), Takes::Interrupted);
        for (state, until) in [
            ("starting", Until::Turn),
            ("working", Until::Turn),
            ("unknown", Until::Turn),
            ("needs_you", Until::Question),
            ("working_background", Until::Background),
            ("errored", Until::Error),
        ] {
            assert_eq!(of(state), Takes::Later(until), "{state}");
        }
        for state in rows::OVER {
            assert_eq!(of(state), Takes::Resumes, "{state}");
        }
        for was in ["working", "needs_you", "unknown"] {
            let of = takes(&run("idle"), &after(was), true);
            assert_eq!(of, Takes::Interrupted, "{was}");
        }
        assert_eq!(
            takes(&run("idle"), &after("done"), true),
            Takes::Now,
            "seen"
        );
    }

    #[test]
    fn at_its_prompt_unless_a_text_is_on_its_way() {
        let new = |has_text| Turns {
            was: Some("starting".to_owned()),
            has_text,
            has_worked: false,
        };
        assert_eq!(takes(&run("idle"), &new(false), true), Takes::Now);
        assert_eq!(
            takes(&run("idle"), &new(true), true),
            Takes::Later(Until::Turn)
        );
    }

    #[test]
    fn what_goes_on_beside_it_is_not_ended() {
        for (running, wakeups) in [(1, 0), (0, 1)] {
            for state in ["done", "idle"] {
                let mut run = run(state);
                run.live = Some(CodingRunLive {
                    running,
                    wakeups,
                    ..CodingRunLive::default()
                });
                let takes = takes(&run, &after("working"), true);
                assert_eq!(takes, Takes::Later(Until::Background));
            }
        }
    }

    #[test]
    fn never_when_nobody_can_know() {
        let of = |run: &CodingRun, tells| takes(run, &after("working"), tells);
        for state in ["done", "idle", "working", "starting"] {
            let never = Takes::Never(Why::CannotPark);
            assert_eq!(of(&run(state), false), never, "{state}");
        }
        assert_eq!(of(&run("ended"), false), Takes::Resumes);
        for (can_resume, session_changed) in [(false, false), (true, true), (false, true)] {
            for state in ["done", "idle", "working", "needs_you", "ended", "parked"] {
                let mut run = run(state);
                (run.can_resume, run.session_changed) = (can_resume, session_changed);
                let never = Takes::Never(Why::Conversation);
                assert_eq!(of(&run, true), never, "{state}");
            }
        }
        // A tool that has just been started has not said so yet, also when it asks
        // something first, such as whether the user trusts the folder.
        for (state, until) in [("starting", Until::Turn), ("needs_you", Until::Question)] {
            let mut new = run(state);
            new.can_resume = false;
            let takes = takes(&new, &Turns::default(), true);
            assert_eq!(takes, Takes::Later(until), "{state}");
        }
    }
}
