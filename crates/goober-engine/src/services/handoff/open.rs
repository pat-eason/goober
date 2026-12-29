//! A plan for a coding tool that is open already.
//!
//! Without this, a second one would be started in the same folder beside the first,
//! and the user would have two that write over each other.
//!
//! **What the user has seen.** A preview names one run, and `handoff.confirm` takes the
//! id of that run and of no other. When it has ended since, asks the user something or
//! is in another conversation, nothing is sent and the answer says so. That it has
//! begun something, or finished it, only decides when the text goes: the user has
//! seen all of the text and to whom it goes.
//!
//! **How it gets there** is up to [`Reviews`]: the program of the run is ended, and its
//! conversation goes on with the text as an argument. Nothing is typed into a terminal.
//! While the run is at work the text waits, and can be taken back.
//!
//! **When the plan changes while it waits,** what the user has seen goes all the same.
//! They have agreed to that text, and any other would be one that nobody has read.
//! [`Handoffs::sends`] says that the plan is not the same any more, so they can take it
//! back. What was deleted for good does not go: then the send comes back by itself.

use std::sync::{Arc, Mutex};

use goober_protocol::handoff::{
    HandoffConfirmed, HandoffPart, HandoffSend, HandoffSends, OpenTool, SentHandoff,
};
use goober_protocol::review::{ReviewSend, ReviewSendState};
use goober_protocol::workspace::Versioned;
use goober_store::Id;

use crate::bound::{Shown, is_changed};
use crate::connection::AppOrigin;
use crate::services::review::{self, HandOver};
use crate::services::tasks::Kickoffs;
use crate::services::workspace::{Rows, WorkspaceError, versioned};

use super::build::{Found, Held, Sending, lock};
use super::facts::{Brief, ToolFact};
use super::{Handoffs, folder_is_gone, no_session};

/// The same for the user to see.
pub(super) fn shown(open: &review::Open) -> OpenTool {
    OpenTool {
        run: open.run.clone(),
        can_send: open.can_be_given(),
        how: open.how(),
        reason: open.reason(),
        by_hand: open.by_hand(),
        begins: open.is_empty(),
        is_one_of_several: open.is_one_of_several,
    }
}

impl Handoffs {
    /// Send what was shown to the run that was shown, or to nobody. The preview was
    /// used, and everything in it was looked at a moment ago. Here it is the run's turn.
    pub(super) async fn send(
        &self,
        origin: AppOrigin,
        shown: Arc<Shown<Held>>,
        kickoffs: Kickoffs,
        to: &str,
        path: String,
        size: (u16, u16),
    ) -> Result<Versioned<HandoffConfirmed>, WorkspaceError> {
        let not_there = || self.nothing(vec![HandoffPart::Open]);
        let Held {
            wanted,
            facts,
            open,
        } = &*shown.from;
        let Some(open) = open.as_ref().filter(|it| it.run.id == to) else {
            return not_there().await;
        };
        let Some(folder) = facts.folder.as_ref().map(|it| it.id.clone()) else {
            return self.nothing(vec![HandoffPart::Folder]).await;
        };
        let (agents, project) = (&self.inner.agents, wanted.project.to_string());
        let asked = wanted.tool.clone();
        let looked = async {
            let before = agents.before(project.clone(), asked, path.clone());
            Ok::<_, WorkspaceError>((before.await?, self.branch(&folder).await?))
        };
        let (before, branch) = match looked.await {
            Err(err) if folder_is_gone(&err) => {
                return self.nothing(vec![HandoffPart::Folder]).await;
            }
            looked => looked?,
        };
        // Whatever the shown one does, nothing goes while another one writes here.
        if let Some(other) = agents.at_work(project, path).await?
            && other.id != to
        {
            return self.in_the_way(other).await;
        }
        let now = match self.inner.reviews.look_again(open).await? {
            Some(now) => now,
            None => return not_there().await,
        };

        let found = Arc::new(Mutex::new(Found::default()));
        let plan = Sending {
            kickoffs,
            run: Id::parse(to)?,
            tool: ToolFact::of(&before.tool),
            guard: before.tool.guard(),
            branch,
            shown: Arc::clone(&shown),
            found: Arc::clone(&found),
        };
        let over = HandOver {
            folder,
            session: wanted.session.clone(),
            thread: wanted.thread.clone(),
            brief: match &wanted.brief {
                Some(Brief::Text(text)) => Some(text.clone()),
                Some(Brief::Document { .. }) | None => None,
            },
            to: now,
            plan: Arc::new(plan),
            size,
        };
        match self.inner.reviews.hand_over(origin, over).await {
            Ok(send) => {
                let decisions_since = std::mem::take(&mut lock(&found).decisions_since);
                let run = agents.get(to.to_owned()).await?;
                let sent = SentHandoff {
                    send,
                    run: run.value,
                    decisions_since,
                };
                Ok(Versioned {
                    seq: run.seq,
                    value: HandoffConfirmed::Sent(Box::new(sent)),
                })
            }
            Err(err) if is_changed(&err) => {
                let what = std::mem::take(&mut lock(&found).changed);
                match what.is_empty() {
                    // All of the text is as it was, so it is the run.
                    true => not_there().await,
                    false => self.changed(&err, what).await,
                }
            }
            Err(err) => Err(err),
        }
    }

    /// The plans of a session that went to a run that was open, wait for one or came
    /// back.
    pub async fn sends(&self, session: String) -> Result<Versioned<HandoffSends>, WorkspaceError> {
        let session = Id::parse(&session).map_err(|_| no_session())?;
        let id = session.clone();
        let sends = self.read(move |r| {
            let sends = review::of_plan(r, &id)?;
            let sends = sends.into_iter().map(|(send, text)| {
                let waits = send.state == ReviewSendState::Queued;
                let plan_changed = waits && has_changed(r, &id, &send)?;
                Ok::<_, WorkspaceError>((send, text, plan_changed))
            });
            let sends: Vec<_> = sends.collect::<Result<_, _>>()?;
            versioned(r, sends)
        });
        let Versioned { seq, value } = sends.await?;
        let mut items = Vec::with_capacity(value.len());
        for (send, text, plan_changed) in value {
            let run = send.run_id.clone().unwrap_or_default();
            items.push(HandoffSend {
                run: self.inner.agents.get(run).await?.value,
                send,
                text,
                plan_changed,
            });
        }
        Ok(Versioned {
            seq,
            value: HandoffSends { items },
        })
    }
}

/// Whether something of the plan is different since this was sent: a task or a decision
/// that is in it or that was given, or the document that is the brief.
fn has_changed(db: &impl Rows, session: &Id, send: &ReviewSend) -> Result<bool, WorkspaceError> {
    let changed = db.one(
        "WITH sent AS (
           SELECT s.created_seq AS seq, k.confirmation_id, k.document_id, k.document_version
           FROM review_send AS s JOIN task_kickoff AS k ON k.send_id = s.id WHERE s.id = ?2)
         SELECT EXISTS (SELECT 1 FROM task AS t, sent WHERE t.updated_seq > sent.seq
             AND (t.plan_session_id = ?1 OR t.id IN (SELECT i.task_id
               FROM task_confirmation_item AS i WHERE i.confirmation_id = sent.confirmation_id)))
           OR EXISTS (SELECT 1 FROM decision AS d, sent WHERE d.updated_seq > sent.seq
             AND (d.plan_session_id = ?1 OR d.id IN (SELECT g.decision_id
               FROM decision_asked AS g WHERE g.send_id = ?2)))
           OR EXISTS (SELECT 1 FROM plan_document_version AS v JOIN sent
             ON v.document_id = sent.document_id AND v.version > sent.document_version)",
        [session.as_str(), send.id.as_str()],
        |row| row.get(0),
    )?;
    Ok(changed.unwrap_or(false))
}
