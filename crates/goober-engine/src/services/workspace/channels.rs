//! Channels, and which agents are in them.

use goober_protocol::workspace::{
    ChatChannel, CreateChannel, Limits, ListChannels, Page, SetChannelAgents, Versioned,
};
use goober_store::{Actor, ContentKind, Id, NewEvent, Row, RowChange, Value, WriteTx};

use super::agents::{check_list, choose_lead, member_rows};
use super::error::not_found;
use super::rows::{Window, id, ids, some_text, text, versioned};
use super::words::{self, Look};
use super::{Rows, Workspace, WorkspaceError};

/// The event that made it comes last.
const CHANNEL: &str = "
    SELECT c.id, c.name_content_id, n.body, c.purpose_content_id, p.body, c.color, c.icon,
      (SELECT json_group_array(m.agent_id ORDER BY m.position) FROM channel_member AS m
       WHERE m.channel_id = c.id),
      c.lead_agent_id, c.archived, c.created_seq
    FROM channel AS c
      LEFT JOIN content AS n ON n.id = c.name_content_id
      LEFT JOIN content AS p ON p.id = c.purpose_content_id";

fn channel(row: &Row<'_>) -> rusqlite::Result<ChatChannel> {
    Ok(ChatChannel {
        id: row.get(0)?,
        name: some_text(row, 1, 2)?,
        purpose: text(row, 3, 4)?,
        color: row.get(5)?,
        icon: row.get(6)?,
        agents: ids(row, 7)?,
        lead: row.get(8)?,
        archived: row.get(9)?,
    })
}

impl Workspace {
    pub async fn channel(&self, id: String) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        self.read(move |r| versioned(r, find(r, &id)?.1)).await
    }

    /// Oldest first. Archived ones only when they are asked for.
    pub async fn channels(
        &self,
        params: ListChannels,
    ) -> Result<Page<ChatChannel>, WorkspaceError> {
        let window = Window::new(params.after, params.limit);
        let all = params.with_archived;
        self.read(move |r| {
            let sql = format!(
                "{CHANNEL} WHERE c.created_seq > ?1 AND (?3 OR c.archived = 0)
                 ORDER BY c.created_seq LIMIT ?2"
            );
            let found = r.rows(&sql, (window.after(), window.rows(), all), |row| {
                Ok((row.get(10)?, channel(row)?))
            })?;
            window.page(r, found)
        })
        .await
    }

    pub async fn create_channel(
        &self,
        actor: Actor,
        params: CreateChannel,
    ) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        let done = self.write(move |tx| create(tx, actor, &params)).await?;
        Ok(done.value)
    }

    /// Replace the agents of a channel. Sessions that exist keep theirs.
    pub async fn set_channel_agents(
        &self,
        actor: Actor,
        params: SetChannelAgents,
    ) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        let done = self.write(move |tx| set_agents(tx, actor, &params)).await?;
        Ok(done.value)
    }
}

pub(super) fn find(db: &impl Rows, text_id: &str) -> Result<(Id, ChatChannel), WorkspaceError> {
    let id = id(text_id).ok_or_else(|| not_found("channel"))?;
    let sql = format!("{CHANNEL} WHERE c.id = ?1");
    let found = db.one(&sql, [id.as_str()], channel)?;
    let found = found.ok_or_else(|| not_found("channel"))?;
    Ok((id, found))
}

/// Refuse a channel that is archived, for something that would be hidden in it.
pub(super) fn check_listed(channel: &ChatChannel) -> Result<(), WorkspaceError> {
    if channel.archived {
        return Err(WorkspaceError::refused(
            "channel_archived",
            "channel_id: this channel is archived",
        ));
    }
    Ok(())
}

pub(super) fn answer(tx: &WriteTx<'_>, id: &Id) -> Result<Versioned<ChatChannel>, WorkspaceError> {
    versioned(tx, find(tx, id.as_str())?.1)
}

fn create(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: &CreateChannel,
) -> Result<Versioned<ChatChannel>, WorkspaceError> {
    let name = words::name("name", &params.name)?;
    let purpose = params.purpose.clone().unwrap_or_default();
    let purpose = words::long("purpose", purpose, Limits::PURPOSE)?;
    let look = Look::parse(params.color.as_deref(), params.icon.as_deref())?;
    let agents = check_list(tx, &params.agents, &[])?;
    let lead = choose_lead(&agents, params.lead.as_deref())?;
    let (color, icon) = look.or_next(tx, "channel")?;

    let id = Id::new();
    let name = tx.text(ContentKind::NAME, name);
    let purpose = purpose.map(|purpose| tx.text(ContentKind::PURPOSE, purpose));
    let mut event = NewEvent::new(actor, "channel.created", "channel", &id).row(RowChange::insert(
        "channel",
        [("id", (&id).into())],
        [
            ("name_content_id", (&name).into()),
            ("purpose_content_id", purpose.as_ref().into()),
            ("color", color.into()),
            ("icon", icon.into()),
            ("lead_agent_id", lead.as_ref().into()),
            ("created_seq", Value::SEQ),
            ("updated_seq", Value::SEQ),
        ],
    ));
    for row in member_rows("channel_member", "channel_id", &id, &agents) {
        event = event.row(row);
    }
    tx.append(event)?;
    answer(tx, &id)
}

fn set_agents(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: &SetChannelAgents,
) -> Result<Versioned<ChatChannel>, WorkspaceError> {
    let (id, now) = find(tx, &params.id)?;
    let agents = check_list(tx, &params.agents, &now.agents)?;
    let lead = choose_lead(&agents, params.lead.as_deref())?;
    if params.agents != now.agents || lead.as_ref().map(Id::as_str) != now.lead.as_deref() {
        let mut event = NewEvent::new(actor, "channel.agents_set", "channel", &id)
            .data("agent_ids", Value::ids(&agents))
            .data("lead_agent_id", lead.as_ref())
            .row(RowChange::update(
                "channel",
                [("id", (&id).into())],
                [
                    ("lead_agent_id", lead.as_ref().into()),
                    ("updated_seq", Value::SEQ),
                ],
            ))
            .row(RowChange::delete(
                "channel_member",
                [("channel_id", (&id).into())],
            ));
        for row in member_rows("channel_member", "channel_id", &id, &agents) {
            event = event.row(row);
        }
        tx.append(event)?;
    }
    answer(tx, &id)
}
