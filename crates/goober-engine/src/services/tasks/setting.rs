//! Whether the agents of a project are asked to suggest tasks.
//!
//! It is one more part of what each agent is told before the conversation. A
//! provider caches a prompt by its beginning, so a change makes every agent read
//! its open conversations from the start once, at its next reply there. The user
//! is told about how much that is before.

use goober_chat::money::MicroUsd;
use goober_chat::provider::ProviderId;
use goober_chat::spend::Pays;
use goober_protocol::tasks::{SetTasksSuggest, TasksSuggestPrice};
use goober_protocol::workspace::{Project, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, Value};

use super::rows::{check_project_open, project_is_open};
use super::{TaskError, Tasks};
use crate::connection::AppOrigin;
use crate::services::chat::model_prices;
use crate::services::workspace::{Rows, find_project, versioned};

impl Tasks {
    /// Turned off, it stops the collecting at once, also for a reply that is
    /// being written.
    pub async fn set_suggest(
        &self,
        _origin: &AppOrigin,
        params: SetTasksSuggest,
    ) -> Result<Versioned<Project>, TaskError> {
        self.write(move |tx| {
            check_project_open(tx, &params.id)?;
            let (id, now) = find_project(tx, &params.id)?;
            if now.tasks_suggest != params.tasks_suggest {
                let set = [
                    ("tasks_suggest", params.tasks_suggest.into()),
                    ("updated_seq", Value::SEQ),
                ];
                let row = RowChange::update("project", [("id", (&id).into())], set);
                let event = NewEvent::new(Actor::User, "project.tasks_suggest_set", "project", &id);
                let event = event.data("tasks_suggest", params.tasks_suggest);
                tx.append(event.row(row))?;
            }
            versioned(tx, find_project(tx, &params.id)?.1)
        })
        .await
    }

    /// About what a change costs. Goes by how long each conversation was at the
    /// last reply of each agent.
    pub async fn suggest_price(
        &self,
        project: String,
    ) -> Result<Versioned<TasksSuggestPrice>, TaskError> {
        self.read(move |r| versioned(r, reading_anew(r, &project)?))
            .await
    }
}

/// About what it costs when every agent of a project reads each of its open
/// conversations from the start once.
pub(in crate::services) fn reading_anew(
    db: &impl Rows,
    project: &str,
) -> Result<TasksSuggestPrice, TaskError> {
    project_is_open(db, project)?;
    let lines = db.rows(
        "SELECT m.session_id, a.provider, a.model, m.context_tokens
         FROM session AS s
           JOIN session_agent AS here ON here.session_id = s.id
           JOIN agent AS a ON a.id = here.agent_id AND a.archived = 0
           JOIN message AS m ON m.session_id = s.id AND m.agent_id = a.id
             AND m.context_tokens IS NOT NULL
           LEFT JOIN thread AS t ON t.id = m.thread_id
         WHERE s.project_id = ?1 AND s.state = 'open'
           AND coalesce(t.status, 'open') IN ('open', 'parked')
           AND NOT EXISTS (SELECT 1 FROM message AS later
             WHERE later.session_id = m.session_id AND later.thread_id IS m.thread_id
               AND later.agent_id = m.agent_id AND later.context_tokens IS NOT NULL
               AND later.placed_seq > m.placed_seq)
         ORDER BY m.session_id",
        [project],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        },
    )?;
    let mut all = Some(0u64);
    let mut on_plan = false;
    let mut sessions: Vec<&str> = Vec::new();
    for (session, provider, model, tokens) in &lines {
        if sessions.last() != Some(&session.as_str()) {
            sessions.push(session);
        }
        let price = match ProviderId::from_name(provider) {
            Some(provider) if provider.pays() == Pays::Plan => {
                on_plan = true;
                continue;
            }
            Some(provider) => {
                let model = model_prices(db, provider, model)?.model(provider, model);
                let tokens = tokens.unsigned_abs();
                model.price.map(|it| it.reading(provider, tokens))
            }
            None => None,
        };
        all = all.zip(price.map(MicroUsd::get)).map(|(all, it)| all + it);
    }
    Ok(TasksSuggestPrice {
        sessions: u32::try_from(sessions.len()).unwrap_or(u32::MAX),
        micro_usd: all,
        on_plan,
    })
}

/// Whether the agents in this project are asked for suggestions.
pub(in crate::services) fn is_on(
    db: &impl Rows,
    project: &Id,
) -> Result<bool, goober_store::StoreError> {
    let on = db.one(
        "SELECT tasks_suggest FROM project WHERE id = ?1",
        [project.as_str()],
        |row| row.get(0),
    )?;
    Ok(on.unwrap_or(false))
}
