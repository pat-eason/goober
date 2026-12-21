//! Who takes part in a session after it has begun.
//!
//! An agent that joins reads everything that was said in the session so far,
//! the next time it is asked. When its provider has not been sent any of the
//! session before, the answer says so, and the app says it to the user before
//! the agent answers. Nothing asks the agent anything here, and no burst may be
//! going on, so it can only answer after the user has been told.

use goober_protocol::chat::{AddSessionAgent, ProviderChanged, SessionAgentAdded};
use goober_protocol::workspace::{Limits, SessionState, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, Value, WriteTx};

use super::error::not_found;
use super::rows::id;
use super::sessions::{self, FirstWords};
use super::{Rows, Workspace, WorkspaceError};
use crate::connection::AppOrigin;

impl Workspace {
    /// Takes an [`AppOrigin`]: it decides who gets to read a conversation,
    /// which no text of an agent's, a tool's or a page's may decide alone.
    pub async fn add_session_agent(
        &self,
        _origin: &AppOrigin,
        actor: Actor,
        params: AddSessionAgent,
    ) -> Result<Versioned<SessionAgentAdded>, WorkspaceError> {
        let told = self.first_words;
        let done = self.write(move |tx| add(tx, actor, &params, told)).await?;
        Ok(done.value)
    }
}

fn add(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: &AddSessionAgent,
    told: FirstWords,
) -> Result<Versioned<SessionAgentAdded>, WorkspaceError> {
    // The assistant's own conversation is no session of these, and it has no
    // agents to add to.
    let (session, now) = sessions::find(tx, &params.session_id)?;
    if now.state != SessionState::Open.as_str() {
        return Err(WorkspaceError::refused(
            "session_closed",
            "the session is closed",
        ));
    }
    let agent = id(&params.agent_id).ok_or_else(|| not_found("agent"))?;
    let found = tx.one(
        "SELECT provider, archived FROM agent WHERE id = ?1",
        [agent.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
    )?;
    let (provider, archived) = found.ok_or_else(|| not_found("agent"))?;
    if archived {
        return Err(WorkspaceError::refused(
            "agent_archived",
            "agent_id: the agent is archived",
        ));
    }
    if now.agents.iter().any(|it| it.as_str() == agent.as_str()) {
        return Err(WorkspaceError::refused(
            "agent_in_session",
            "agent_id: the agent takes part already",
        ));
    }
    if now.agents.len() >= Limits::AGENTS {
        return Err(WorkspaceError::refused(
            "too_many_agents",
            format!("a session has at most {} agents", Limits::AGENTS),
        ));
    }
    check_quiet(tx, &session)?;

    let before = providers_so_far(tx, &session)?;
    let provider_changed = (!before.is_empty() && !before.contains(&provider))
        .then_some(ProviderChanged { provider, before });

    let position = tx.one(
        "SELECT coalesce(max(position) + 1, 0) FROM session_agent WHERE session_id = ?1",
        [session.as_str()],
        |row| row.get::<_, i64>(0),
    )?;
    let member = RowChange::insert(
        "session_agent",
        [
            ("session_id", (&session).into()),
            ("agent_id", (&agent).into()),
        ],
        [("position", position.unwrap_or(0).into())],
    );
    let touched = RowChange::update(
        "session",
        [("id", (&session).into())],
        [("updated_seq", Value::SEQ)],
    );
    tx.append(
        NewEvent::new(actor, "session.agent_added", "session", &session)
            .data("project_id", &Id::parse(&now.project_id)?)
            .data("agent_id", &agent)
            .data("provider_changed", provider_changed.is_some())
            .row(member)
            .row(touched),
    )?;
    let Versioned { seq, value } = sessions::answer(tx, &session, told)?;
    Ok(Versioned {
        seq,
        value: SessionAgentAdded {
            session: value,
            provider_changed,
        },
    })
}

/// While a burst goes on, any of its agents can mention the new one, which
/// would then answer before the user was told who reads along. Also in a
/// thread, which shows the main line up to where it began.
fn check_quiet(db: &impl Rows, session: &Id) -> Result<(), WorkspaceError> {
    let busy = db.one(
        "SELECT 1 FROM burst WHERE session_id = ?1 AND state IN ('running', 'waiting') LIMIT 1",
        [session.as_str()],
        |_| Ok(()),
    )?;
    match busy {
        Some(()) => Err(WorkspaceError::refused(
            "session_busy",
            "agents are answering in this session; add the agent when they are done",
        )),
        None => Ok(()),
    }
}

/// The providers that were sent some of this session, by name: for replies in
/// any of its lines, recaps and drafts. The books know each request, also those
/// of agents that have another provider now or have left.
fn providers_so_far(db: &impl Rows, session: &Id) -> Result<Vec<String>, WorkspaceError> {
    Ok(db.rows(
        "SELECT DISTINCT provider FROM usage_event
         WHERE session_id = ?1 AND source = 'chat' AND provider IS NOT NULL
         ORDER BY provider",
        [session.as_str()],
        |row| row.get::<_, String>(0),
    )?)
}
