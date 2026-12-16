//! A conversation as an agent is shown it.

use goober_chat::AgentId;
use goober_chat::context::{Body, Entry, Render, Speaker, Viewer, render};
use goober_chat::mentions::Member;
use goober_chat::provider::ProviderId;
use goober_protocol::workspace::StoredText;
use goober_store::{ContentId, Id, StoreError};

use super::names::Names;
use crate::services::workspace::{Participant, Participants, Rows, participants};

/// Where a conversation goes on: the main line of a session, or a thread in it.
/// Each has its own queue and its own burst.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    pub session: Id,
    pub thread: Option<Id>,
}

impl Place {
    pub fn main(session: Id) -> Self {
        Self {
            session,
            thread: None,
        }
    }
}

/// A stretch of one line of a conversation, up to and with a place in it.
struct Stretch {
    thread: Option<Id>,
    up_to: i64,
}

/// What a conversation is made of, in reading order.
///
/// Nothing makes threads yet, so a thread has only its own messages here. What
/// it has to begin with is the line it branched from, up to the branch. That
/// belongs into this function, and everything else follows from it.
fn stretches(place: &Place) -> Vec<Stretch> {
    vec![Stretch {
        thread: place.thread.clone(),
        up_to: i64::MAX,
    }]
}

/// Everything that a request to one agent needs.
pub(super) struct View {
    pub provider: ProviderId,
    pub model: String,
    pub render: Render,
}

/// The conversation as this agent is shown it now. None when the agent does not
/// take part, is archived, or has a provider that this build does not know.
pub(super) fn view(db: &impl Rows, place: &Place, agent: &Id) -> Result<Option<View>, StoreError> {
    let Some(all) = participants(db, &place.session)? else {
        return Ok(None);
    };
    let Some(me) = all.agents.iter().find(|it| it.id == *agent && !it.archived) else {
        return Ok(None);
    };
    let Some(provider) = ProviderId::from_name(&me.provider) else {
        return Ok(None);
    };
    let names = names(db, &all)?;
    let started = db.one(
        "SELECT created_seq FROM session WHERE id = ?1",
        [place.session.as_str()],
        |row| row.get::<_, i64>(0),
    )?;
    let viewer = Viewer {
        id: AgentId::new(agent.as_str()),
        // Its name now. After a new one its own instructions change, once, and
        // nobody else's do.
        handle: names.agent(agent, i64::MAX),
        persona: text(me.persona.as_ref()),
        // With the text about them, as both were when the session started.
        user: names.user(started.unwrap_or(0)),
        about_user: text(all.profile.as_ref().map(|(_, text)| text)),
    };
    let entries = entries(db, place, &names)?;
    Ok(Some(View {
        provider,
        model: me.model.clone(),
        render: render(&viewer, &entries),
    }))
}

/// Text that was purged is as good as none here.
fn text(text: Option<&StoredText>) -> String {
    match text {
        Some(StoredText::Text(text)) => text.clone(),
        Some(StoredText::Purged) | None => String::new(),
    }
}

fn names(db: &impl Rows, all: &Participants) -> Result<Names, StoreError> {
    let agents: Vec<Id> = all.agents.iter().map(|agent| agent.id.clone()).collect();
    Names::read(db, &agents)
}

/// Who can be asked now, by the names they have now.
pub(super) fn members(db: &impl Rows, all: &Participants) -> Result<Vec<Member>, StoreError> {
    let names = names(db, all)?;
    let here = all.agents.iter().filter(|agent| can_reply(agent));
    Ok(here
        .map(|agent| Member {
            id: AgentId::new(agent.id.as_str()),
            handle: names.agent(&agent.id, i64::MAX),
        })
        .collect())
}

pub(super) fn can_reply(agent: &Participant) -> bool {
    !agent.archived && ProviderId::from_name(&agent.provider).is_some()
}

/// Who replies when nobody is mentioned: the lead agent, or the first one that
/// can if the lead is archived.
pub(super) fn lead(all: &Participants) -> Option<Id> {
    let mut here = all.agents.iter().filter(|agent| can_reply(agent));
    let lead = here
        .clone()
        .find(|agent| Some(&agent.id) == all.lead.as_ref());
    lead.or_else(|| here.next()).map(|agent| agent.id.clone())
}

/// What has been said. Left out is what nobody has seen: messages that wait for
/// their turn, the reply that is being written, and replies that broke off
/// before their first word.
fn entries(db: &impl Rows, place: &Place, names: &Names) -> Result<Vec<Entry>, StoreError> {
    let mut entries = Vec::new();
    for stretch in stretches(place) {
        let rows = db.rows(
            "SELECT m.author, m.agent_id, m.note, c.body, m.created_seq
             FROM message AS m LEFT JOIN content AS c ON c.id = m.body_content_id
             WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND m.placed_seq <= ?3
               AND m.state <> 'streaming' AND m.body_content_id IS NOT NULL
             ORDER BY m.placed_seq, m.created_seq",
            (
                place.session.as_str(),
                stretch.thread.as_ref().map(Id::as_str),
                stretch.up_to,
            ),
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        )?;
        for (author, agent, note, body, seq) in rows {
            let body = body.map_or(Body::Purged, Body::Text);
            let agent = agent.map(|agent| Id::parse(&agent)).transpose()?;
            entries.push(match (author.as_str(), agent, note.as_deref()) {
                (_, _, Some("profile")) => Entry::ProfileEdit {
                    user: names.user(seq),
                    about: match body {
                        // Deleting the text about oneself means having none.
                        Body::Purged => Body::Text(String::new()),
                        body => body,
                    },
                },
                ("user", ..) => said(Speaker::User(names.user(seq)), body),
                (_, Some(agent), _) => {
                    let speaker = Speaker::Agent {
                        id: AgentId::new(agent.as_str()),
                        handle: names.agent(&agent, seq),
                    };
                    said(speaker, body)
                }
                _ => said(Speaker::App, body),
            });
        }
    }
    Ok(entries)
}

fn said(speaker: Speaker, body: Body) -> Entry {
    Entry::Message { speaker, body }
}

/// The agent that spoke last, whose cache of the conversation is the warmest.
pub(super) fn last_speaker(db: &impl Rows, place: &Place) -> Result<Option<Id>, StoreError> {
    for stretch in stretches(place).iter().rev() {
        let last = db.one(
            "SELECT m.agent_id FROM message AS m JOIN agent AS a ON a.id = m.agent_id
             WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND m.placed_seq <= ?3
               AND m.state <> 'streaming' AND m.body_content_id IS NOT NULL AND a.archived = 0
             ORDER BY m.placed_seq DESC LIMIT 1",
            (
                place.session.as_str(),
                stretch.thread.as_ref().map(Id::as_str),
                stretch.up_to,
            ),
            |row| row.get::<_, String>(0),
        )?;
        if let Some(last) = last {
            return Id::parse(&last).map(Some);
        }
    }
    Ok(None)
}

/// The text about the user that the agents here go by: the last change they
/// were told of, or the one from the start. An empty text is none, and so is
/// one that was purged.
fn profile_in_use(
    db: &impl Rows,
    place: &Place,
    all: &Participants,
) -> Result<Option<ContentId>, StoreError> {
    let mut noted = None;
    for stretch in stretches(place).iter().rev() {
        noted = db.one(
            "SELECT m.body_content_id, c.body FROM message AS m
               LEFT JOIN content AS c ON c.id = m.body_content_id
             WHERE m.session_id = ?1 AND m.thread_id IS ?2 AND m.placed_seq <= ?3
               AND m.note = 'profile'
             ORDER BY m.placed_seq DESC LIMIT 1",
            (
                place.session.as_str(),
                stretch.thread.as_ref().map(Id::as_str),
                stretch.up_to,
            ),
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
        )?;
        if noted.is_some() {
            break;
        }
    }
    match noted {
        Some((id, Some(text))) if !text.is_empty() => ContentId::parse(&id).map(Some),
        Some(_) => Ok(None),
        None => Ok(with_text(all.profile.as_ref())),
    }
}

fn with_text(profile: Option<&(ContentId, StoredText)>) -> Option<ContentId> {
    let (id, text) = profile?;
    matches!(text, StoredText::Text(text) if !text.is_empty()).then(|| id.clone())
}

/// A change to the text about the user that the agents here have not been told
/// of. The inner one is the new text, or None when there is none any more.
pub(super) fn profile_news(
    db: &impl Rows,
    place: &Place,
    all: &Participants,
) -> Result<Option<Option<ContentId>>, StoreError> {
    let now = with_text(all.profile_now.as_ref());
    let news = profile_in_use(db, place, all)? != now;
    Ok(news.then_some(now))
}
