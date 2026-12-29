//! Storing what the user says.

use goober_chat::AgentId;
use goober_chat::burst::Burst;
use goober_chat::provider::ProviderId;
use goober_chat::spend::Pays;
use goober_protocol::chat::{ChatLimits, Message, SendMessage};
use goober_protocol::message::Empty;
use goober_protocol::workspace::{SessionState, Versioned};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::history::{Place, can_reply, lead, members};
use super::skills::{Chosen, Of};
use super::{Chat, ChatError, messages, settings};
use crate::services::threads;
use crate::services::workspace::{Participant, Participants, Rows, participants};

/// A message of the user's.
pub struct NewMessage {
    pub place: Place,
    /// `chat`, or the kind of text it is, such as `review`.
    pub kind: &'static str,
    pub text: String,
    /// Who is to reply, in this order. None goes by the names in the text and
    /// otherwise to the lead agent. With a list the text is not searched, so
    /// nobody who is only quoted in it is asked.
    pub to: Option<Vec<Id>>,
}

impl NewMessage {
    pub(super) fn from_user(params: SendMessage) -> Result<Self, ChatError> {
        Ok(Self {
            place: place(&params.session_id, params.thread_id.as_deref())?,
            kind: "chat",
            text: params.text,
            to: None,
        })
    }
}

/// The id that a client gave a message: see [`SendMessage::client_id`]. A
/// message that is sent again with it is stored once.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClientId(String);

impl ClientId {
    fn parse(text: &str) -> Result<Self, ChatError> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
        let fits = (1..=ChatLimits::CLIENT_ID).contains(&text.len()) && text.bytes().all(allowed);
        // The log does not take one that looks like the hash of a text.
        if !fits || Value::token(text).is_err() {
            return Err(ChatError::refused(
                "client_id_invalid",
                format!(
                    "client_id: up to {} letters, digits and dashes, and not a hash",
                    ChatLimits::CLIENT_ID
                ),
            ));
        }
        Ok(Self(text.to_owned()))
    }
}

/// What became of a message that was sent with a [`ClientId`].
enum Sent {
    /// It is stored now.
    New(Versioned<Message>),
    /// It was stored before. This is how it is now.
    Again(Versioned<Message>),
}

/// The message that was stored with this id in this session, if there is one.
/// The same id with another text or in another line is a mistake of the
/// client's, and nothing is stored for it.
fn sent_before(
    db: &impl Rows,
    place: &Place,
    client: &ClientId,
    text: &str,
) -> Result<Option<Versioned<Message>>, ChatError> {
    let found = db.one(
        "SELECT m.id, m.thread_id, c.body
         FROM message AS m LEFT JOIN content AS c ON c.id = m.body_content_id
         WHERE m.session_id = ?1 AND m.client_id = ?2",
        [place.session.as_str(), client.0.as_str()],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        },
    )?;
    let Some((id, thread, body)) = found else {
        return Ok(None);
    };
    let same_line = thread.as_deref() == place.thread.as_ref().map(Id::as_str);
    // A message that was purged since has no text to compare. It is still the
    // one that was stored for this id.
    let same_text = body.is_none_or(|body| body == text);
    if !same_line || !same_text {
        return Err(ChatError::refused(
            "client_id_reused",
            "client_id: another message was sent with it",
        ));
    }
    Ok(Some(messages::stored(db, &Id::parse(&id)?)?))
}

pub(super) fn no_session() -> ChatError {
    ChatError::refused("session_not_found", "there is no such session")
}

/// The conversation that a client means.
pub(super) fn place(session: &str, thread: Option<&str>) -> Result<Place, ChatError> {
    Ok(Place {
        session: Id::parse(session).map_err(|_| no_session())?,
        thread: thread.map(threads::parse).transpose()?,
    })
}

impl Chat {
    /// Stores the message and returns. It waits for its turn, which comes at
    /// once if nothing else is going on there. Nothing is stored while the user
    /// has not chosen their spending limits.
    pub async fn send_message(
        &self,
        actor: Actor,
        message: NewMessage,
    ) -> Result<Versioned<Message>, ChatError> {
        let place = message.place.clone();
        let stored = self
            .write(move |tx| store_message(tx, actor, message))
            .await?;
        self.start(place);
        Ok(stored.value)
    }

    /// What the app sends for the user. With a [`ClientId`] the message is
    /// stored once, however often it is sent and whatever the engine went
    /// through in between. Sent again, nothing is started: the message has had
    /// its turn, or is under way, or waits as every message does that the
    /// engine had when it started.
    pub async fn send_from_user(
        &self,
        actor: Actor,
        mut params: SendMessage,
    ) -> Result<Versioned<Message>, ChatError> {
        let client = params.client_id.as_deref().map(ClientId::parse);
        let client = client.transpose()?;
        let chosen = params.skill.take();
        // Whatever writes in the name of the user, it is not the user who chose this.
        // Asked before anything is looked for, so nobody else learns what is there.
        if chosen.is_some() && actor != Actor::User {
            return Err(ChatError::refused(
                "skill_only_by_user",
                "skill: only the user can choose one",
            ));
        }
        let message = NewMessage::from_user(params)?;
        let place = message.place.clone();
        let skill = match chosen {
            Some(chosen) => {
                // Stored before, it has the skill as it was then. The file can be
                // gone by now.
                if let Some(client) = client.clone() {
                    let (place, text) = (place.clone(), message.text.clone());
                    let found = self.read(move |r| sent_before(r, &place, &client, &text));
                    if let Some(found) = found.await? {
                        return Ok(found);
                    }
                }
                let of = Of::Session(place.session.clone());
                Some(self.skill_for(of, message.text.clone(), chosen).await?)
            }
            None => None,
        };
        // Transactions run one at a time, so of two that send the same id at
        // the same moment the second one finds the first one's message.
        let sent = self
            .write(move |tx| {
                if let Some(client) = &client {
                    let found = sent_before(tx, &message.place, client, &message.text)?;
                    if let Some(found) = found {
                        return Ok(Sent::Again(found));
                    }
                }
                store(tx, actor, message, client.as_ref(), skill).map(Sent::New)
            })
            .await?;
        match sent.value {
            Sent::New(stored) => {
                self.start(place);
                Ok(stored)
            }
            Sent::Again(stored) => Ok(stored),
        }
    }

    /// Let messages have their turn that are still waiting from before the
    /// engine started. Goober does not spend money on its own when it starts.
    /// They also go first when the user says something new. The same is true of
    /// those in a thread that was parked and is open again. While it is parked
    /// they are left alone.
    pub async fn send_waiting(&self, session: String) -> Result<Empty, ChatError> {
        let session = Id::parse(&session).map_err(|_| no_session())?;
        let places = self
            .read(move |r| {
                let all = participants(r, &session)?.ok_or_else(no_session)?;
                check_session_open(&all)?;
                // Only if there is nobody who could be asked. The till holds
                // back the others.
                let mut paid = all.agents.iter().filter(|it| can_reply(it));
                let mut paid = paid.by_ref().filter_map(pays).peekable();
                if let Some(first) = paid.peek().copied() {
                    let limits = settings::limits(r)?;
                    if paid.all(|pays| limits.unset(pays)) {
                        return Err(settings::not_chosen(first));
                    }
                }
                let threads = r.rows(
                    "SELECT DISTINCT m.thread_id
                     FROM message AS m LEFT JOIN thread AS t ON t.id = m.thread_id
                     WHERE m.session_id = ?1 AND m.state = 'queued' AND m.purged = 0
                       AND coalesce(t.status, 'open') = 'open'",
                    [session.as_str()],
                    |row| row.get::<_, Option<String>>(0),
                )?;
                let places = threads
                    .iter()
                    .map(|thread| Place::stored(session.as_str(), thread.as_deref()));
                Ok(places.collect::<Result<Vec<_>, StoreError>>()?)
            })
            .await?;
        for place in places {
            self.start(place);
        }
        Ok(Empty {})
    }
}

fn check_session_open(all: &Participants) -> Result<(), ChatError> {
    if all.state != SessionState::Open {
        return Err(ChatError::refused(
            "session_closed",
            "the session is closed",
        ));
    }
    Ok(())
}

/// How the replies of this agent are paid for.
fn pays(agent: &Participant) -> Option<Pays> {
    ProviderId::from_name(&agent.provider).map(ProviderId::pays)
}

/// Whether the user has chosen the limits that each of these agents needs. An
/// agent on a plan needs others than one with a key. Those who are asked only
/// later, by another agent, do not count here: the till holds their request, and
/// then the user is asked in the conversation.
fn check_limits(db: &impl Rows, all: &Participants, asked: &[Id]) -> Result<(), ChatError> {
    let asked = all.agents.iter().filter(|agent| asked.contains(&agent.id));
    for pays in asked.filter_map(pays) {
        settings::check_chosen(db, pays)?;
    }
    Ok(())
}

/// Who is asked first about a message that names nobody but in its text.
fn asked_in(
    db: &impl Rows,
    all: &Participants,
    text: &str,
    lead: &Id,
) -> Result<Vec<Id>, StoreError> {
    let mut burst = Burst::new(text, members(db, all)?, &AgentId::new(lead.as_str()));
    std::iter::from_fn(|| burst.next_turn())
        .map(|agent| Id::parse(agent.as_str()))
        .collect()
}

pub(super) fn nobody() -> ChatError {
    ChatError::refused(
        "nobody_to_answer",
        "every agent that could answer is archived or not in this session",
    )
}

/// Whether this agent can go on in this conversation: with the same answers as
/// for a message that the user sends there for it.
pub(in crate::services) fn can_go_on(
    db: &impl Rows,
    place: &Place,
    agent: &Id,
) -> Result<(), ChatError> {
    let all = participants(db, &place.session)?.ok_or_else(no_session)?;
    check_session_open(&all)?;
    check_limits(db, &all, std::slice::from_ref(agent))?;
    threads::check_open(db, place)?;
    let here = all.agents.iter().any(|it| it.id == *agent && can_reply(it));
    here.then_some(()).ok_or_else(nobody)
}

/// Store a message as part of a command, such as one that makes the thread for
/// it. Nobody answers it before [`Chat::start`] is called, once the command is
/// committed.
pub fn store_message(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    message: NewMessage,
) -> Result<Versioned<Message>, ChatError> {
    store(tx, actor, message, None, None)
}

/// `skill` is one that the user has chosen.
fn store(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    message: NewMessage,
    client: Option<&ClientId>,
    skill: Option<Chosen>,
) -> Result<Versioned<Message>, ChatError> {
    let NewMessage {
        place,
        kind,
        text,
        to,
    } = message;
    if text.trim().is_empty() {
        return Err(ChatError::refused(
            "message_empty",
            "text: there has to be some",
        ));
    }
    if text.chars().nth(ChatLimits::MESSAGE).is_some() {
        return Err(ChatError::refused(
            "text_too_long",
            format!("text: at most {} characters", ChatLimits::MESSAGE),
        ));
    }
    let all = participants(tx, &place.session)?.ok_or_else(no_session)?;
    check_session_open(&all)?;
    threads::check_open(tx, &place)?;
    let lead = lead(&all).ok_or_else(nobody)?;
    let here = |id: &Id| all.agents.iter().any(|it| it.id == *id && can_reply(it));
    let asked = match &to {
        Some(to) if to.is_empty() || !to.iter().all(here) => return Err(nobody()),
        Some(to) => to.clone(),
        None => asked_in(tx, &all, &text, &lead)?,
    };
    check_limits(tx, &all, &asked)?;

    let id = Id::new();
    let body = tx.text(ContentKind::MESSAGE, text);
    // The assistant only ever writes what the user has approved.
    let via = (actor == Actor::Assistant).then_some("assistant");
    // Checked when it was parsed. The event has it too, so that a rebuild of
    // the tables keeps it.
    let client = client.map(|it| Value::token(&it.0)).transpose()?;
    let mut event = NewEvent::new(actor, "message.queued", "message", &id)
        .data("session_id", &place.session)
        .data("thread_id", place.thread.as_ref())
        .row(RowChange::insert(
            "message",
            [("id", (&id).into())],
            [
                ("session_id", (&place.session).into()),
                ("thread_id", place.thread.as_ref().into()),
                ("kind", kind.into()),
                ("author", "user".into()),
                ("body_content_id", (&body).into()),
                ("state", "queued".into()),
                ("via", via.into()),
                ("client_id", client.unwrap_or(Value::NULL)),
                ("created_seq", Value::SEQ),
            ],
        ));
    if let Some(skill) = skill {
        event = event.data("skill_content_id", &skill.store(tx));
    }
    for (agent, position) in to.iter().flatten().zip(0i64..) {
        event = event.row(RowChange::insert(
            "message_recipient",
            [("message_id", (&id).into()), ("agent_id", agent.into())],
            [("position", position.into())],
        ));
    }
    tx.append(event)?;
    messages::stored(tx, &id)
}
