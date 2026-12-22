//! Whether the agents of a project are asked to bring questions to the user in a
//! form that Goober reads.
//!
//! It is one more part of what each agent is told before the conversation, as
//! the one for tasks is, and a change costs the same.

use goober_protocol::decisions::SetDecisionsSuggest;
use goober_protocol::tasks::TasksSuggestPrice;
use goober_protocol::workspace::{Project, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value};

use super::{DecisionError, Decisions};
use crate::connection::AppOrigin;
use crate::services::tasks::{check_project_open, reading_anew};
use crate::services::workspace::{Rows, find_project, versioned};

impl Decisions {
    /// Turned off, no question is taken in any more, also not from a reply that
    /// is being written. What is open stays open.
    pub async fn set_suggest(
        &self,
        _origin: &AppOrigin,
        params: SetDecisionsSuggest,
    ) -> Result<Versioned<Project>, DecisionError> {
        self.write(move |tx| {
            check_project_open(tx, &params.id)?;
            let (id, now) = find_project(tx, &params.id)?;
            if now.decisions_suggest != params.decisions_suggest {
                let set = [
                    ("decisions_suggest", params.decisions_suggest.into()),
                    ("updated_seq", Value::SEQ),
                ];
                let row = RowChange::update("project", [("id", (&id).into())], set);
                let kind = "project.decisions_suggest_set";
                let event = NewEvent::new(Actor::User, kind, "project", &id);
                let event = event.data("decisions_suggest", params.decisions_suggest);
                tx.append(event.row(row))?;
            }
            versioned(tx, find_project(tx, &params.id)?.1)
        })
        .await
    }

    /// About what a change costs.
    pub async fn suggest_price(
        &self,
        project: String,
    ) -> Result<Versioned<TasksSuggestPrice>, DecisionError> {
        self.read(move |r| versioned(r, reading_anew(r, &project)?))
            .await
    }
}

/// Whether the agents in this project are asked for questions.
pub(in crate::services) fn is_on(db: &impl Rows, project: &Id) -> Result<bool, StoreError> {
    let on = db.one(
        "SELECT decisions_suggest FROM project WHERE id = ?1",
        [project.as_str()],
        |row| row.get(0),
    )?;
    Ok(on.unwrap_or(false))
}
