//! Letting an agent compare the list with a conversation, when the user asks for
//! it and has seen what it can cost.
//!
//! The request is the conversation as the agent has it in its provider's cache,
//! and the list after it. It counts like every draft. What comes back are
//! suggestions, and no task changes.

use std::collections::HashMap;

use goober_protocol::tasks::{
    CheckTasks, PreviewTaskCheck, SuggestionCounts, TaskCheck, TaskCheckPreview,
};
use goober_protocol::workspace::Versioned;
use goober_store::Id;
use goober_tasks::Text;
use goober_tasks::check::{Answer, Listed, instruction, read};

use super::rows::check_project_open;
use super::suggest::{Suggests, count, store};
use super::{TaskError, Tasks};
use crate::connection::AppOrigin;
use crate::services::chat::{Draft, DraftPurpose, Place, Shown};
use crate::services::threads;
use crate::services::workspace::{Rows, versioned};

/// What an agent is to compare with a conversation.
struct Question {
    project: String,
    instruction: String,
    /// The version of each task in it, by its number.
    shown: HashMap<u32, u32>,
}

impl Tasks {
    /// Who would do it and what it can cost. Sends nothing.
    pub async fn check_preview(
        &self,
        params: PreviewTaskCheck,
    ) -> Result<Versioned<TaskCheckPreview>, TaskError> {
        let place = place(&params.session_id, params.thread_id.as_deref())?;
        let here = place.clone();
        let asked = self.read(move |r| versioned(r, question(r, &here)?));
        let Versioned { seq, value: asked } = asked.await?;
        let price = self.chat.draft_prices(place, [asked.instruction]).await?;
        Ok(Versioned {
            seq,
            value: TaskCheckPreview {
                agent_id: price.as_ref().map(|it| it.agent.to_string()),
                micro_usd: price.as_ref().and_then(|it| it.micro_usd[0]),
                on_plan: price.is_some_and(|it| it.on_plan),
            },
        })
    }

    pub async fn check(
        &self,
        _origin: &AppOrigin,
        params: CheckTasks,
    ) -> Result<Versioned<TaskCheck>, TaskError> {
        let place = place(&params.session_id, params.thread_id.as_deref())?;
        let here = place.clone();
        let asked = self.read(move |r| question(r, &here)).await?;
        let done = self
            .chat
            .draft(Draft {
                place: place.clone(),
                purpose: DraftPurpose::Tasks,
                agent: None,
                instruction: asked.instruction,
                shown: Shown::of(params.shown_micro_usd, params.shown_on_plan),
                model: None,
            })
            .await?;
        // Half an answer can say the opposite of the whole.
        let answer = done.complete.then(|| read(&done.text)).flatten();
        let complete = answer.is_some();
        let Answer {
            changes,
            skipped,
            over,
        } = answer.unwrap_or_default();
        let (agent, seq) = (done.agent.clone(), done.seq);
        let counts = self.write(move |tx| {
            check_project_open(tx, &asked.project)?;
            check_nothing_purged(tx, seq)?;
            let from = Suggests {
                project: asked.project,
                session: place.session,
                thread: place.thread,
                agent,
                message: None,
            };
            let counts = store(tx, &from, changes, &asked.shown)?;
            let counts = SuggestionCounts {
                skipped: counts.skipped + count(skipped),
                over: counts.over + count(over),
                ..counts
            };
            versioned(tx, counts)
        });
        let Versioned { seq, value: counts } = counts.await?;
        Ok(Versioned {
            seq,
            value: TaskCheck {
                agent_id: done.agent.to_string(),
                complete,
                counts,
                problem: done.problem,
            },
        })
    }
}

fn place(session: &str, thread: Option<&str>) -> Result<Place, TaskError> {
    let session = Id::parse(session)
        .map_err(|_| TaskError::refused("session_not_found", "there is no such session"))?;
    Ok(Place {
        session,
        thread: thread.map(threads::parse).transpose()?,
    })
}

/// The plan of the session as it is now, also when it is asked in a thread. Without
/// tasks that nobody can read any more. What other sessions plan is not shown to
/// the agent, so it cannot suggest a change of it.
fn question(db: &impl Rows, place: &Place) -> Result<Question, TaskError> {
    threads::session_state(db, &place.session)?;
    threads::check_exists(db, place)?;
    let project = db.one(
        "SELECT project_id FROM session WHERE id = ?1",
        [place.session.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let project = project.unwrap_or_default();
    check_project_open(db, &project)?;
    let list = db.rows(
        "SELECT t.number, t.current_revision, title.body, details.body, acceptance.body
         FROM task AS t
           JOIN task_version AS v ON v.task_id = t.id AND v.revision = t.current_revision
           JOIN content AS title ON title.id = v.title_content_id
           LEFT JOIN content AS details ON details.id = v.details_content_id
           LEFT JOIN content AS acceptance ON acceptance.id = v.acceptance_content_id
         WHERE t.plan_session_id = ?1 AND t.state IN ('open', 'asked') ORDER BY t.position",
        [place.session.as_str()],
        |row| {
            let task = Listed {
                number: row.get(0)?,
                text: Text {
                    title: row.get(2)?,
                    details: row.get(3)?,
                    done_when: row.get(4)?,
                },
            };
            Ok((row.get::<_, u32>(1)?, task))
        },
    )?;
    let shown = list.iter().map(|(revision, it)| (it.number, *revision));
    let shown = shown.collect();
    let list: Vec<_> = list.into_iter().map(|(_, task)| task).collect();
    Ok(Question {
        project,
        instruction: instruction(&list),
        shown,
    })
}

/// The agent may have been shown what somebody has deleted since, and its answer
/// could bring that back.
fn check_nothing_purged(db: &impl Rows, since: u64) -> Result<(), TaskError> {
    let since = i64::try_from(since).unwrap_or(i64::MAX);
    let purged = db.one(
        "SELECT 1 FROM events WHERE seq > ?1 AND kind = 'content.purged' LIMIT 1",
        [since],
        |_| Ok(()),
    )?;
    match purged {
        None => Ok(()),
        Some(()) => Err(TaskError::refused(
            "check_stale",
            "something was deleted meanwhile, so the answer was not taken; ask again",
        )),
    }
}
