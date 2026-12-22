//! What a build is started for: exactly what the user has agreed to.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use goober_protocol::decisions::HandoffDecisions;
use goober_protocol::handoff::HandoffPart;
use goober_store::{Actor, Id, NewEvent, WriteTx};

use crate::bound::{Kind, Shown, same};
use crate::services::agents::{Entered, Errand, Looking};
use crate::services::decisions::{self, for_envelope};
use crate::services::tasks::{Handoff, Kickoffs};
use crate::services::workspace::WorkspaceError;

use super::facts::{self, Facts, Outside, ToolFact, Wanted};
use super::{Handoffs, folder_is_gone};

/// What a preview is made of.
pub(super) struct Held {
    pub wanted: Wanted,
    pub facts: Facts,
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

impl Build {
    /// Say what is different. Gives the error that makes nothing of it all.
    fn changed(&self, parts: Vec<HandoffPart>) -> WorkspaceError {
        let err = changed(&parts);
        lock(&self.found).changed = parts;
        err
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
                Err(err) if folder_is_gone(&err) => Err(self.changed(vec![HandoffPart::Folder])),
                Err(err) => Err(err),
            }
        })
    }

    fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError> {
        let Held { wanted, facts } = &*self.shown.from;
        let branch = lock(&self.branch).clone();
        let outside = Outside {
            tool: ToolFact {
                name: run.tool.name.to_owned(),
                version: run.tool.version.to_string(),
                program: run.tool.program().to_owned(),
            },
            guard: run.tool.guard(),
            branch: branch.as_deref(),
        };
        let now = facts::read(tx, wanted, &self.kickoffs, outside)?;
        let parts = facts.differences(&now.facts);
        if !parts.is_empty() {
            return Err(self.changed(parts));
        }
        self.shown.check(&now.facts.bytes()?)?;

        // The same again, and this time it is written down.
        let (told, _) = wanted.told();
        let handoff = Handoff {
            project: &wanted.project,
            session: &wanted.session,
            tool: run.tool.name,
            asks: &wanted.asks,
            brief: wanted.brief.as_ref().map(|it| &*it.text),
            decisions: &for_envelope(&told),
        };
        let text = self.kickoffs.enter(tx, run.run, &handoff)?;
        // What is sent, and not only what it was made of.
        let sent = facts::as_sent(&text, run.tool.guard())?;
        same(Kind::Handoff, &facts.text, &Some(sent))?;
        let rows = decisions::record(run.run, &told)?;
        if !rows.is_empty() {
            let event = NewEvent::new(Actor::User, "decisions.given", "coding_run", run.run)
                .data("project_id", &wanted.project)
                .data("session_id", &wanted.session);
            tx.append(rows.into_iter().fold(event, NewEvent::row))?;
        }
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
    decisions::not_started(tx, run)?;
    Kickoffs::not_started(tx, run)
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
