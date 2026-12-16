//! Who takes part in a session, for the service that lets them talk.

use goober_protocol::workspace::{SessionState, StoredText};
use goober_store::{ContentId, Id, StoreError};

use super::profile::THE_USER;
use super::rows::text;
use super::{Rows, Workspace, WorkspaceError};

/// A session as a conversation needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participants {
    pub session: Id,
    pub project: Id,
    pub state: SessionState,
    /// The text about the user as it was when the session started. The id
    /// tells whether the profile has changed since, which is when
    /// [`Self::profile_now`] is another one.
    ///
    /// Both can be purged at any time, and then the session goes on without.
    /// Whoever shows such a text somewhere else has to refer to it by its id,
    /// because a purge does not find a copy.
    pub profile: Option<(ContentId, StoredText)>,
    /// The text about the user that the profile has now.
    pub profile_now: Option<(ContentId, StoredText)>,
    /// Who answers when nobody is mentioned.
    pub lead: Option<Id>,
    /// In the order in which they were added. Archived ones are still here:
    /// the conversation has their messages.
    pub agents: Vec<Participant>,
}

/// An agent in a session, with everything that a request to its provider needs
/// except the key, which is stored under the name of the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Participant {
    pub id: Id,
    /// What it is mentioned by now. A message keeps the one its author had.
    pub handle: StoredText,
    pub name: StoredText,
    pub provider: String,
    pub model: String,
    /// Both None and [`StoredText::Purged`] mean that it works without one.
    pub persona: Option<StoredText>,
    pub archived: bool,
}

/// Read a session and its agents. Works in a read and inside a command, so
/// that it can be read in one go with the messages. None when there is no such
/// session. The assistant's own conversation is not one of these.
pub fn participants(db: &impl Rows, session: &Id) -> Result<Option<Participants>, StoreError> {
    let found = db.one(
        "SELECT s.project_id, s.state, s.lead_agent_id, s.profile_content_id, t.body,
           n.about_content_id, a.body
         FROM session AS s
           LEFT JOIN content AS t ON t.id = s.profile_content_id
           LEFT JOIN profile AS n ON n.id = ?2
           LEFT JOIN content AS a ON a.id = n.about_content_id
         WHERE s.id = ?1 AND s.kind = 'chat'",
        [session.as_str(), THE_USER],
        |row| {
            let with_id = |id, body| {
                let text = text(row, id, body)?;
                Ok::<_, rusqlite::Error>(row.get::<_, Option<String>>(id)?.zip(text))
            };
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                with_id(3, 4)?,
                with_id(5, 6)?,
            ))
        },
    )?;
    let Some((project, state, lead, profile, profile_now)) = found else {
        return Ok(None);
    };
    let content =
        |(id, text): (String, StoredText)| Ok::<_, StoreError>((ContentId::parse(&id)?, text));

    let agents = db.rows(
        "SELECT a.id, a.handle_content_id, h.body, a.name_content_id, n.body, a.provider, a.model,
           a.persona_content_id, p.body, a.archived
         FROM session_agent AS m
           JOIN agent AS a ON a.id = m.agent_id
           LEFT JOIN content AS h ON h.id = a.handle_content_id
           LEFT JOIN content AS n ON n.id = a.name_content_id
           LEFT JOIN content AS p ON p.id = a.persona_content_id
         WHERE m.session_id = ?1 ORDER BY m.position",
        [session.as_str()],
        |row| {
            let purged = StoredText::Purged;
            Ok((
                row.get::<_, String>(0)?,
                text(row, 1, 2)?.unwrap_or(purged.clone()),
                text(row, 3, 4)?.unwrap_or(purged),
                row.get(5)?,
                row.get(6)?,
                text(row, 7, 8)?,
                row.get(9)?,
            ))
        },
    )?;
    let agents =
        agents
            .into_iter()
            .map(|(id, handle, name, provider, model, persona, archived)| {
                Ok(Participant {
                    id: Id::parse(&id)?,
                    handle,
                    name,
                    provider,
                    model,
                    persona,
                    archived,
                })
            });
    Ok(Some(Participants {
        session: session.clone(),
        project: Id::parse(&project)?,
        // The schema allows no other, and a later one is not open.
        state: SessionState::from_name(&state).unwrap_or(SessionState::Closed),
        profile: profile.map(content).transpose()?,
        profile_now: profile_now.map(content).transpose()?,
        lead: lead.map(|lead| Id::parse(&lead)).transpose()?,
        agents: agents.collect::<Result<_, StoreError>>()?,
    }))
}

impl Workspace {
    /// [`participants`] in a read of its own.
    pub async fn participants(&self, session: Id) -> Result<Option<Participants>, WorkspaceError> {
        self.read(move |r| Ok(participants(r, &session)?)).await
    }
}
