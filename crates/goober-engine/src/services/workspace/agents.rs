//! The agents a user can talk to.

use goober_chat::provider::ProviderId;
use goober_protocol::plan_documents::SetAgentPlanDocuments;
use goober_protocol::workspace::{
    Agent, AgentDetails, CreateAgent, Limits, ListAll, Page, TextPurge, UpdateAgent, Versioned,
};
use goober_store::{Actor, ContentKind, Id, NewEvent, Row, RowChange, Value, WriteTx};

use super::error::not_found;
use super::rows::{Window, id, same, some_text, text, versioned};
use super::{Rows, Workspace, WorkspaceError, purge, words};
use crate::connection::AppOrigin;

/// The event that made it comes last.
const AGENT: &str = "
    SELECT a.id, a.handle_content_id, h.body, a.name_content_id, n.body, a.provider, a.model,
      a.archived, a.plan_documents, a.created_seq
    FROM agent AS a
      LEFT JOIN content AS h ON h.id = a.handle_content_id
      LEFT JOIN content AS n ON n.id = a.name_content_id";

fn agent(row: &Row<'_>) -> rusqlite::Result<Agent> {
    Ok(Agent {
        id: row.get(0)?,
        handle: some_text(row, 1, 2)?,
        name: some_text(row, 3, 4)?,
        provider: row.get(5)?,
        model: row.get(6)?,
        archived: row.get(7)?,
        plan_documents: row.get(8)?,
    })
}

impl Workspace {
    pub async fn agent(&self, id: String) -> Result<Versioned<AgentDetails>, WorkspaceError> {
        self.read(move |r| versioned(r, details(r, &id)?.1)).await
    }

    /// Archived ones too, oldest first.
    pub async fn agents(&self, params: ListAll) -> Result<Page<Agent>, WorkspaceError> {
        let window = Window::new(params.after, params.limit);
        self.read(move |r| {
            let sql = format!("{AGENT} WHERE a.created_seq > ?1 ORDER BY a.created_seq LIMIT ?2");
            let found = r.rows(&sql, (window.after(), window.rows()), |row| {
                Ok((row.get(9)?, agent(row)?))
            })?;
            window.page(r, found)
        })
        .await
    }

    pub async fn create_agent(
        &self,
        actor: Actor,
        params: CreateAgent,
    ) -> Result<Versioned<AgentDetails>, WorkspaceError> {
        let done = self.write(move |tx| create(tx, actor, params)).await?;
        Ok(done.value)
    }

    /// Change what is given. An archived agent can be changed too, which is how
    /// its handle becomes free.
    pub async fn update_agent(
        &self,
        actor: Actor,
        params: UpdateAgent,
    ) -> Result<Versioned<AgentDetails>, WorkspaceError> {
        let done = self.write(move |tx| update(tx, actor, params)).await?;
        Ok(done.value)
    }

    /// The user's yes or no to an agent that reads and writes plan documents. It
    /// takes an [`AppOrigin`], because nobody says that for the user.
    pub async fn set_plan_documents(
        &self,
        _origin: &AppOrigin,
        params: SetAgentPlanDocuments,
    ) -> Result<Versioned<AgentDetails>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = details(tx, &params.id)?;
            if now.agent.plan_documents != params.on {
                let set = [
                    ("plan_documents", params.on.into()),
                    ("updated_seq", Value::SEQ),
                ];
                let row = RowChange::update("agent", [("id", (&id).into())], set);
                let kind = "agent.plan_documents_set";
                let event = NewEvent::new(Actor::User, kind, "agent", &id);
                tx.append(event.data("on", params.on).row(row))?;
            }
            answer(tx, &id)
        });
        Ok(done.await?.value)
    }

    /// Nothing is deleted. The agent stays where it already takes part, and
    /// keeps its handle.
    pub async fn archive_agent(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<AgentDetails>, WorkspaceError> {
        let done = self.write(move |tx| set_archived(tx, actor, &id, true));
        Ok(done.await?.value)
    }

    /// Bring an archived agent back. Nobody can have taken its handle.
    pub async fn restore_agent(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<AgentDetails>, WorkspaceError> {
        let done = self.write(move |tx| set_archived(tx, actor, &id, false));
        Ok(done.await?.value)
    }

    /// Delete the persona for good, with every earlier one. The agent stays
    /// and works on without one, until it gets another.
    pub async fn purge_persona(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<TextPurge>, WorkspaceError> {
        self.purge_texts(move |tx| {
            let (id, _) = details(tx, &id)?;
            let texts = purge::every_text(tx, "agent", id.as_str(), "persona_content_id")?;
            if !texts.is_empty() {
                let row = RowChange::update(
                    "agent",
                    [("id", (&id).into())],
                    [("updated_seq", Value::SEQ)],
                );
                tx.append(NewEvent::new(actor, "agent.persona_purged", "agent", &id).row(row))?;
            }
            tx.purge(actor, &texts)?;
            Ok(())
        })
        .await
    }
}

fn set_archived(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &str,
    archived: bool,
) -> Result<Versioned<AgentDetails>, WorkspaceError> {
    let (id, now) = details(tx, id)?;
    if now.agent.archived != archived {
        let kind = if archived {
            "agent.archived"
        } else {
            "agent.restored"
        };
        let row = RowChange::update(
            "agent",
            [("id", (&id).into())],
            [("archived", archived.into()), ("updated_seq", Value::SEQ)],
        );
        tx.append(NewEvent::new(actor, kind, "agent", &id).row(row))?;
    }
    answer(tx, &id)
}

fn details(db: &impl Rows, text_id: &str) -> Result<(Id, AgentDetails), WorkspaceError> {
    let id = id(text_id).ok_or_else(|| not_found("agent"))?;
    let sql = format!("{AGENT} WHERE a.id = ?1");
    let agent = db
        .one(&sql, [id.as_str()], agent)?
        .ok_or_else(|| not_found("agent"))?;
    let persona = db.one(
        "SELECT a.persona_content_id, p.body
         FROM agent AS a LEFT JOIN content AS p ON p.id = a.persona_content_id WHERE a.id = ?1",
        [id.as_str()],
        |row| text(row, 0, 1),
    )?;
    let persona = persona.flatten();
    Ok((id, AgentDetails { agent, persona }))
}

fn answer(tx: &WriteTx<'_>, id: &Id) -> Result<Versioned<AgentDetails>, WorkspaceError> {
    versioned(tx, details(tx, id.as_str())?.1)
}

fn create(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: CreateAgent,
) -> Result<Versioned<AgentDetails>, WorkspaceError> {
    let handle = words::handle(&params.handle)?;
    let name = words::name("name", &params.name)?;
    let provider = provider(&params.provider)?;
    let model = words::model(&params.model)?;
    let persona = params.persona.unwrap_or_default();
    let persona = words::long("persona", persona, Limits::PERSONA)?;
    check_free(tx, &handle, "")?;

    let id = Id::new();
    let handle = tx.text(ContentKind::HANDLE, handle);
    let name = tx.text(ContentKind::NAME, name);
    let persona = persona.map(|persona| tx.text(ContentKind::PERSONA, persona));
    tx.append(
        NewEvent::new(actor, "agent.created", "agent", &id).row(RowChange::insert(
            "agent",
            [("id", (&id).into())],
            [
                ("handle_content_id", (&handle).into()),
                ("name_content_id", (&name).into()),
                ("persona_content_id", persona.as_ref().into()),
                ("provider", provider.as_str().into()),
                ("model", model),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ],
        )),
    )?;
    answer(tx, &id)
}

fn update(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: UpdateAgent,
) -> Result<Versioned<AgentDetails>, WorkspaceError> {
    let (id, now) = details(tx, &params.id)?;
    let mut set = Vec::new();
    if let Some(new) = &params.handle {
        let new = words::handle(new)?;
        if !same(Some(&now.agent.handle), Some(&new)) {
            check_free(tx, &new, id.as_str())?;
            let new = tx.text(ContentKind::HANDLE, new);
            set.push(("handle_content_id", (&new).into()));
        }
    }
    if let Some(new) = &params.name {
        let new = words::name("name", new)?;
        if !same(Some(&now.agent.name), Some(&new)) {
            let new = tx.text(ContentKind::NAME, new);
            set.push(("name_content_id", (&new).into()));
        }
    }
    if let Some(new) = &params.provider {
        let new = provider(new)?.as_str();
        if new != now.agent.provider {
            set.push(("provider", new.into()));
        }
    }
    if let Some(new) = &params.model {
        let value = words::model(new)?;
        if *new != now.agent.model {
            set.push(("model", value));
        }
    }
    if let Some(new) = params.persona {
        let new = words::long("persona", new, Limits::PERSONA)?;
        if !same(now.persona.as_ref(), new.as_deref()) {
            let new = new.map(|new| tx.text(ContentKind::PERSONA, new));
            set.push(("persona_content_id", new.as_ref().into()));
        }
    }
    if !set.is_empty() {
        set.push(("updated_seq", Value::SEQ));
        let row = RowChange::update("agent", [("id", (&id).into())], set);
        tx.append(NewEvent::new(actor, "agent.updated", "agent", &id).row(row))?;
    }
    answer(tx, &id)
}

pub(super) fn provider(name: &str) -> Result<ProviderId, WorkspaceError> {
    ProviderId::from_name(name).ok_or_else(|| {
        let known = ProviderId::ALL.map(ProviderId::as_str).join(", ");
        WorkspaceError::refused("provider_unknown", format!("provider: one of {known}"))
    })
}

/// Case makes no difference, though a new handle cannot have capitals. An
/// archived agent counts: old conversations still name it.
fn check_free(tx: &WriteTx<'_>, handle: &str, except: &str) -> Result<(), WorkspaceError> {
    let taken = tx.one(
        "SELECT archived FROM agent WHERE handle = ?1 COLLATE NOCASE AND id <> ?2",
        (handle, except),
        |row| row.get::<_, bool>(0),
    )?;
    let message = match taken {
        None => return Ok(()),
        Some(false) => "handle: another agent has it",
        Some(true) => {
            "handle: an archived agent has it and keeps it, so that old conversations stay \
             clear. Rename that agent to free it"
        }
    };
    Err(WorkspaceError::refused("handle_taken", message))
}

/// Check a list of agents for a channel or a session. Those in `already` may
/// be archived; nobody else can be added once they are.
pub(super) fn check_list(
    tx: &WriteTx<'_>,
    agents: &[String],
    already: &[String],
) -> Result<Vec<Id>, WorkspaceError> {
    if agents.len() > Limits::AGENTS {
        return Err(WorkspaceError::refused(
            "too_many_agents",
            format!("agents: at most {}", Limits::AGENTS),
        ));
    }
    let mut ids: Vec<Id> = Vec::with_capacity(agents.len());
    for agent in agents {
        let id = id(agent).ok_or_else(|| not_found("agent"))?;
        if ids.contains(&id) {
            return Err(WorkspaceError::refused(
                "agent_twice",
                "agents: one of them is in the list twice",
            ));
        }
        let archived = tx.one(
            "SELECT archived FROM agent WHERE id = ?1",
            [id.as_str()],
            |row| row.get::<_, bool>(0),
        )?;
        match archived {
            None => return Err(not_found("agent")),
            Some(true) if !already.contains(agent) => {
                return Err(WorkspaceError::refused(
                    "agent_archived",
                    "agents: one of them is archived",
                ));
            }
            Some(_) => ids.push(id),
        }
    }
    Ok(ids)
}

/// Who answers when nobody is mentioned: the one asked for, or else the first.
pub(super) fn choose_lead(agents: &[Id], lead: Option<&str>) -> Result<Option<Id>, WorkspaceError> {
    let Some(lead) = lead else {
        return Ok(agents.first().cloned());
    };
    let found = agents.iter().find(|agent| agent.as_str() == lead);
    found.cloned().map(Some).ok_or_else(|| {
        WorkspaceError::refused("lead_not_in_agents", "lead: has to be one of the agents")
    })
}

/// The rows that put these agents into a channel or a session, in this order.
/// `table` is `channel_member` or `session_agent`.
pub(super) fn member_rows(
    table: &'static str,
    column: &'static str,
    of: &Id,
    agents: &[Id],
) -> Vec<RowChange> {
    let rows = agents.iter().zip(0i64..).map(|(agent, position)| {
        let key = [(column, of.into()), ("agent_id", agent.into())];
        RowChange::insert(table, key, [("position", position.into())])
    });
    rows.collect()
}
