//! Telling channels and projects apart and putting them in order: what they are
//! called and for, their colour and icon, and where they are.
//!
//! None of this touches a session, a workspace or a file, and each of these
//! commands can be taken back by another one. An event that replaces something
//! says what was there before, texts by their id. Replaced names and purposes
//! of a project stay in the content table until `project.purge`.
//!
//! A closed project can still be moved and get another colour: otherwise one
//! whose folder is gone, and which can therefore never be opened again, would
//! be stuck in its channel. Its texts are fixed, so that nothing comes back
//! after a purge.

use goober_protocol::workspace::{
    ChatChannel, CodingTool, Limits, MoveProject, Project, RenameProject, SetLook,
    SetProjectAgents, StoredText, UpdateChannel, UpdateProject, Versioned,
};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::agents::check_list;
use super::purge_channel::check_not_purged;
use super::rows::{content_id, same};
use super::words::{self, Look};
use super::{Workspace, WorkspaceError, channels, projects};

impl Workspace {
    /// Change what is given.
    pub async fn update_channel(
        &self,
        actor: Actor,
        params: UpdateChannel,
    ) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = channels::find(tx, &params.id)?;
            check_not_purged(&now)?;
            let name = params.name.map(|it| words::name("name", &it)).transpose()?;
            let purpose = purpose(params.purpose)?;
            let texts = [
                Text::name(name, &now.name),
                Text::purpose(purpose, &now.purpose),
            ];
            let event = NewEvent::new(actor, "channel.updated", "channel", &id);
            set_texts(tx, event, "channel", &id, texts, Vec::new())?;
            channels::answer(tx, &id)
        });
        Ok(done.await?.value)
    }

    pub async fn set_channel_look(
        &self,
        actor: Actor,
        params: SetLook,
    ) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = channels::find(tx, &params.id)?;
            let event = NewEvent::new(actor, "channel.look_set", "channel", &id);
            set_look(tx, event, "channel", &id, &params, (&now.color, &now.icon))?;
            channels::answer(tx, &id)
        });
        Ok(done.await?.value)
    }

    /// Take a channel and its projects out of the lists. That is all it does:
    /// what runs there goes on, and everything can still be opened by its id.
    pub async fn archive_channel(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        let done = self.write(move |tx| set_archived(tx, actor, &id, true));
        Ok(done.await?.value)
    }

    /// Bring an archived channel back, with the projects that are in it now.
    pub async fn restore_channel(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<ChatChannel>, WorkspaceError> {
        let done = self.write(move |tx| set_archived(tx, actor, &id, false));
        Ok(done.await?.value)
    }

    /// Change what is given. A new name is an ordinary rename.
    pub async fn update_project(
        &self,
        actor: Actor,
        params: UpdateProject,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = projects::find(tx, &params.id)?;
            projects::check_open(&now)?;
            if let Some(name) = params.name {
                let id = params.id;
                projects::rename(tx, actor, &RenameProject { id, name })?;
            }
            let purpose = Text::purpose(purpose(params.purpose)?, &now.purpose);
            let mut more = Vec::new();
            if let Some(tool) = params.coding_tool {
                let tool = coding_tool(&tool)?;
                if tool != now.coding_tool.as_deref() {
                    more.push(("coding_tool", tool.into()));
                }
            }
            let event = NewEvent::new(actor, "project.updated", "project", &id);
            set_texts(tx, event, "project", &id, [purpose], more)?;
            projects::answer(tx, &id)
        });
        Ok(done.await?.value)
    }

    pub async fn set_project_look(
        &self,
        actor: Actor,
        params: SetLook,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = projects::find(tx, &params.id)?;
            let event = NewEvent::new(actor, "project.look_set", "project", &id);
            set_look(tx, event, "project", &id, &params, (&now.color, &now.icon))?;
            projects::answer(tx, &id)
        });
        Ok(done.await?.value)
    }

    /// Put a project into another channel. Its sessions keep their agents; one
    /// that starts later gets those of the new channel. Out of an archived
    /// channel is fine, and into one is not: the project would disappear.
    pub async fn move_project(
        &self,
        actor: Actor,
        params: MoveProject,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = projects::find(tx, &params.id)?;
            let (channel, to) = channels::find(tx, &params.channel_id)?;
            if now.channel_id != to.id {
                channels::check_listed(&to)?;
                let from = Id::parse(&now.channel_id)?;
                let set = [
                    ("channel_id", (&channel).into()),
                    ("updated_seq", Value::SEQ),
                ];
                tx.append(
                    NewEvent::new(actor, "project.moved", "project", &id)
                        .data("channel_id", &channel)
                        .data("previous_channel_id", &from)
                        .row(RowChange::update("project", [("id", (&id).into())], set)),
                )?;
            }
            projects::answer(tx, &id)
        });
        Ok(done.await?.value)
    }

    /// Replace the agents that are in this project beside those of its channel.
    /// They belong to the project: they go with it into another channel, and
    /// stay through closing and reopening. Sessions that exist keep theirs.
    pub async fn set_project_agents(
        &self,
        actor: Actor,
        params: SetProjectAgents,
    ) -> Result<Versioned<Project>, WorkspaceError> {
        let done = self.write(move |tx| {
            let (id, now) = projects::find(tx, &params.id)?;
            projects::check_open(&now)?;
            let agents = check_list(tx, &params.agents, &now.agents)?;
            if params.agents != now.agents {
                let was: Vec<Id> = now
                    .agents
                    .iter()
                    .map(|it| Id::parse(it))
                    .collect::<Result<_, _>>()?;
                let of = || [("project_id", Value::from(&id))];
                let mut event = NewEvent::new(actor, "project.agents_set", "project", &id)
                    .data("agent_ids", Value::ids(&agents))
                    .data("previous_agent_ids", Value::ids(&was))
                    .row(RowChange::update(
                        "project",
                        [("id", (&id).into())],
                        [("updated_seq", Value::SEQ)],
                    ))
                    .row(RowChange::delete("project_agent", of()));
                // The table has no column for the order. Rows are read in the
                // order in which they were added, which a rebuild repeats.
                for agent in &agents {
                    let key = of().into_iter().chain([("agent_id", agent.into())]);
                    event = event.row(RowChange::insert("project_agent", key, []));
                }
                tx.append(event)?;
            }
            projects::answer(tx, &id)
        });
        Ok(done.await?.value)
    }
}

fn purpose(text: Option<String>) -> Result<Option<Option<String>>, WorkspaceError> {
    let text = text.map(|text| words::long("purpose", text, Limits::PURPOSE));
    text.transpose()
}

/// A text column of a channel or project, and what it should say.
struct Text<'a> {
    column: &'static str,
    /// The name of the replaced text's id in the event.
    previous: &'static str,
    kind: ContentKind,
    now: Option<&'a StoredText>,
    /// None to leave it as it is.
    new: Option<Option<String>>,
}

impl<'a> Text<'a> {
    fn name(new: Option<String>, now: &'a StoredText) -> Self {
        Self {
            column: "name_content_id",
            previous: "previous_name_content_id",
            kind: ContentKind::NAME,
            now: Some(now),
            new: new.map(Some),
        }
    }

    fn purpose(new: Option<Option<String>>, now: &'a Option<StoredText>) -> Self {
        Self {
            column: "purpose_content_id",
            previous: "previous_purpose_content_id",
            kind: ContentKind::PURPOSE,
            now: now.as_ref(),
            new,
        }
    }
}

/// Append `event` with the texts that change and `more`, or nothing when there
/// is neither.
fn set_texts<'a>(
    tx: &mut WriteTx<'_>,
    mut event: NewEvent,
    table: &'static str,
    id: &Id,
    texts: impl IntoIterator<Item = Text<'a>>,
    more: Vec<(&'static str, Value)>,
) -> Result<(), StoreError> {
    let mut set = more;
    for text in texts {
        let Some(new) = text.new else { continue };
        if same(text.now, new.as_deref()) {
            continue;
        }
        let old = format!("SELECT {} FROM {table} WHERE id = ?1", text.column);
        let old = content_id(tx, &old, [id.as_str()])?;
        let new = new.map(|new| tx.text(text.kind, new));
        event = event
            .data(text.column, new.as_ref())
            .data(text.previous, old.as_ref());
        set.push((text.column, new.as_ref().into()));
    }
    if !set.is_empty() {
        set.push(("updated_seq", Value::SEQ));
        tx.append(event.row(RowChange::update(table, [("id", id.into())], set)))?;
    }
    Ok(())
}

fn set_look(
    tx: &mut WriteTx<'_>,
    event: NewEvent,
    table: &'static str,
    id: &Id,
    params: &SetLook,
    now: (&str, &str),
) -> Result<(), WorkspaceError> {
    let look = Look::parse(params.color.as_deref(), params.icon.as_deref())?;
    let (color, icon) = look.names();
    if color.is_none_or(|it| it == now.0) && icon.is_none_or(|it| it == now.1) {
        return Ok(());
    }
    // Names from one of our lists, if perhaps from that of a later version.
    let was = (Value::token(now.0)?, Value::token(now.1)?);
    let color = color.map_or(was.0.clone(), Value::from);
    let icon = icon.map_or(was.1.clone(), Value::from);
    let set = [
        ("color", color.clone()),
        ("icon", icon.clone()),
        ("updated_seq", Value::SEQ),
    ];
    tx.append(
        event
            .data("color", color)
            .data("icon", icon)
            .data("previous_color", was.0)
            .data("previous_icon", was.1)
            .row(RowChange::update(table, [("id", id.into())], set)),
    )?;
    Ok(())
}

fn set_archived(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &str,
    archived: bool,
) -> Result<Versioned<ChatChannel>, WorkspaceError> {
    let (id, now) = channels::find(tx, id)?;
    if now.archived != archived {
        check_not_purged(&now)?;
        let kind = if archived {
            "channel.archived"
        } else {
            "channel.restored"
        };
        let set = [("archived", archived.into()), ("updated_seq", Value::SEQ)];
        let row = RowChange::update("channel", [("id", (&id).into())], set);
        tx.append(NewEvent::new(actor, kind, "channel", &id).row(row))?;
    }
    channels::answer(tx, &id)
}

/// None for the one in the settings.
fn coding_tool(name: &str) -> Result<Option<&'static str>, WorkspaceError> {
    if name.is_empty() {
        return Ok(None);
    }
    let tool = CodingTool::from_name(name).map(CodingTool::as_str);
    tool.map(Some).ok_or_else(|| {
        let known = CodingTool::NAMES.join(", ");
        WorkspaceError::refused(
            "coding_tool_unknown",
            format!("coding_tool: one of {known}"),
        )
    })
}
