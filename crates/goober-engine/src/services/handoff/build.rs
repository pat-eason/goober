//! What a build is started for: exactly what the user has agreed to.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_agents::prompt::Guard;
use goober_protocol::decisions::HandoffDecisions;
use goober_protocol::handoff::HandoffPart;
use goober_store::{Actor, Id, NewEvent, WriteTx};
use goober_tasks::envelope::Decision;

use crate::bound::{Kind, Shown, same};
use crate::services::agents::{Entered, Errand, Looking};
use crate::services::decisions::{self, for_envelope};
use crate::services::review::{self, Letter, Plan};
use crate::services::tasks::{Handoff, Kickoffs};
use crate::services::workspace::{Rows, WorkspaceError};

use super::facts::{self, Facts, Outside, Read, ToolFact, Wanted};
use super::{Handoffs, folder_is_gone};

/// What a preview is made of.
pub(super) struct Held {
    pub wanted: Wanted,
    pub facts: Facts,
    /// The run that the user was shown beside it, and that they can send it to.
    pub open: Option<review::Open>,
}

/// Whoever starts the build learns this beside the answer.
#[derive(Default)]
pub(super) struct Found {
    /// What was different, when nothing was started for that reason.
    pub changed: Vec<HandoffPart>,
    /// What came into the plan after the preview, when it was started.
    pub decisions_since: HandoffDecisions,
}

pub(super) struct Build {
    pub shown: Arc<Shown<Held>>,
    pub kickoffs: Kickoffs,
    pub service: Handoffs,
    /// The branch, as it was right before the start.
    pub branch: Mutex<Option<String>>,
    pub found: Arc<Mutex<Found>>,
}

/// Say what is different. Gives the error that makes nothing of it all.
fn tell(found: &Mutex<Found>, parts: Vec<HandoffPart>) -> WorkspaceError {
    let err = changed(&parts);
    lock(found).changed = parts;
    err
}

/// Read everything again. An error when anything is not as the user was shown it.
fn check(
    shown: &Shown<Held>,
    found: &Mutex<Found>,
    db: &impl Rows,
    kickoffs: &Kickoffs,
    outside: Outside<'_>,
) -> Result<Read, WorkspaceError> {
    let Held { wanted, facts, .. } = &*shown.from;
    let now = facts::read(db, wanted, kickoffs, outside)?;
    let parts = facts.differences(&now.facts);
    if !parts.is_empty() {
        return Err(tell(found, parts));
    }
    shown.check(&now.facts.bytes()?)?;
    Ok(now)
}

/// Write down what this run is given, at its start or with this send. The text comes
/// back as the tool is to get it, before anything is written out for it.
fn write_down(
    tx: &mut WriteTx<'_>,
    shown: &Shown<Held>,
    kickoffs: &Kickoffs,
    (run, send): (&Id, Option<&Id>),
    guard: Guard,
    now: &Read,
) -> Result<String, WorkspaceError> {
    let Held { wanted, facts, .. } = &*shown.from;
    let (told, _) = wanted.told();
    let decisions = for_envelope(&told);
    let handoff = handoff(wanted, &now.facts.tool.name, &decisions, now);
    let text = kickoffs.enter(tx, run, send, &handoff)?;
    // What is sent, and not only what it was made of.
    let sent = facts::as_sent(&text, guard)?;
    same(Kind::Handoff, &facts.text, &Some(sent))?;
    let rows = decisions::record(run, send, &told)?;
    if !rows.is_empty() {
        let event = NewEvent::new(Actor::User, "decisions.given", "coding_run", run)
            .data("project_id", &wanted.project)
            .data("session_id", &wanted.session)
            .data("send_id", send);
        tx.append(rows.into_iter().fold(event, NewEvent::row))?;
    }
    Ok(text)
}

fn handoff<'a>(
    wanted: &'a Wanted,
    tool: &'a str,
    decisions: &'a [Decision<'a>],
    now: &'a Read,
) -> Handoff<'a> {
    Handoff {
        project: &wanted.project,
        session: &wanted.session,
        tool,
        asks: &wanted.asks,
        brief: wanted.brief(now.document.as_ref()),
        decisions,
    }
}

/// The error for something that is not what was shown. The tasks have their own.
pub(super) fn changed(parts: &[HandoffPart]) -> WorkspaceError {
    let kind = match parts {
        [HandoffPart::Tasks] => Kind::TaskConfirmation,
        _ => Kind::Handoff,
    };
    // These two are never the same.
    let changed = same(kind, &true, &false);
    changed.expect_err("true is not false")
}

impl Errand for Build {
    fn look(&self) -> Looking<'_> {
        Box::pin(async {
            let folder = self.shown.from.facts.folder.as_ref();
            let folder = folder.map_or("", |it| it.id.as_str());
            match self.service.branch(folder).await {
                Ok(branch) => {
                    *lock(&self.branch) = branch;
                    Ok(())
                }
                Err(err) if folder_is_gone(&err) => {
                    Err(tell(&self.found, vec![HandoffPart::Folder]))
                }
                Err(err) => Err(err),
            }
        })
    }

    fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError> {
        let branch = lock(&self.branch).clone();
        let (shown, guard) = (&self.shown, run.tool.guard());
        review::none_waits(tx, &shown.from.wanted.session)?;
        let outside = Outside {
            tool: ToolFact::of(run.tool),
            guard,
            branch: branch.as_deref(),
        };
        let now = check(shown, &self.found, tx, &self.kickoffs, outside)?;
        // The same again, and this time it is written down.
        let text = write_down(tx, shown, &self.kickoffs, (run.run, None), guard, &now)?;
        lock(&self.found).decisions_since = now.decisions_since;
        Ok(Some(text))
    }

    fn started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
        self.kickoffs.started(tx, run)
    }

    fn not_started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
        not_started(tx, run)
    }
}

fn not_started(tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
    decisions::not_started(tx, run, None)?;
    Kickoffs::not_started(tx, run, None)
}

/// The same for a run that is open already. What was agreed to is written down when
/// the send is stored, so while it waits nobody can agree to it again.
pub(super) struct Sending {
    pub shown: Arc<Shown<Held>>,
    pub kickoffs: Kickoffs,
    pub run: Id,
    /// The tool and the branch, as they were right before.
    pub tool: ToolFact,
    pub guard: Guard,
    pub branch: Option<String>,
    pub found: Arc<Mutex<Found>>,
}

impl Sending {
    fn outside(&self) -> Outside<'_> {
        Outside {
            tool: self.tool.clone(),
            guard: self.guard,
            branch: self.branch.as_deref(),
        }
    }
}

impl Plan for Sending {
    fn check(&self, tx: &mut WriteTx<'_>) -> Result<Letter, WorkspaceError> {
        let now = check(&self.shown, &self.found, tx, &self.kickoffs, self.outside())?;
        let (told, _) = self.shown.from.wanted.told();
        let decisions = for_envelope(&told);
        let handoff = handoff(&self.shown.from.wanted, &self.tool.name, &decisions, &now);
        let raw = self.kickoffs.text(tx, &handoff)?;
        let text = facts::as_sent(&raw, self.guard)?;
        same(
            Kind::Handoff,
            &self.shown.from.facts.text,
            &Some(text.clone()),
        )?;
        Ok(Letter { raw, text })
    }

    fn enter(&self, tx: &mut WriteTx<'_>, send: &Id) -> Result<(), WorkspaceError> {
        let now = check(&self.shown, &self.found, tx, &self.kickoffs, self.outside())?;
        let to = (&self.run, Some(send));
        write_down(tx, &self.shown, &self.kickoffs, to, self.guard, &now)?;
        lock(&self.found).decisions_since = now.decisions_since;
        Ok(())
    }
}

/// Tells of runs that the last engine has entered and not started any more. The
/// preview is gone with that engine, and what it has written down is not.
pub(super) struct LastEngine;

impl Errand for LastEngine {
    fn enter(
        &self,
        _tx: &mut WriteTx<'_>,
        _run: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError> {
        Ok(None)
    }

    fn started(&self, _tx: &mut WriteTx<'_>, _run: &Id) -> Result<(), WorkspaceError> {
        Ok(())
    }

    fn not_started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError> {
        not_started(tx, run)
    }
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
