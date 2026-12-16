//! Storing what the user says.

use goober_protocol::chat::{ChatLimits, Message, SendMessage};
use goober_protocol::message::Empty;
use goober_protocol::workspace::{SessionState, Versioned};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use super::history::{Place, can_reply, lead};
use super::{Chat, ChatError, messages, settings};
use crate::services::threads;
use crate::services::workspace::{Participants, Rows, participants};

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
                ready(r, &all)?;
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

/// Whether anything can be sent in this session at all.
fn ready(db: &impl Rows, all: &Participants) -> Result<(), ChatError> {
    if all.state != SessionState::Open {
        return Err(ChatError::refused(
            "session_closed",
            "the session is closed",
        ));
    }
    if !settings::chosen(&settings::limits(db)?) {
        return Err(settings::not_chosen());
    }
    Ok(())
}

/// Store a message as part of a command, such as one that makes the thread for
/// it. Nobody answers it before [`Chat::start`] is called, once the command is
/// committed.
pub fn store_message(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    message: NewMessage,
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
    ready(tx, &all)?;
    threads::check_open(tx, &place)?;
    let nobody = || {
        ChatError::refused(
            "nobody_to_answer",
            "every agent that could answer is archived or not in this session",
        )
    };
    lead(&all).ok_or_else(nobody)?;
    let here = |id: &Id| all.agents.iter().any(|it| it.id == *id && can_reply(it));
    if to
        .as_ref()
        .is_some_and(|to| to.is_empty() || !to.iter().all(here))
    {
        return Err(nobody());
    }

    let id = Id::new();
    let body = tx.text(ContentKind::MESSAGE, text);
    // The assistant only ever writes what the user has approved.
    let via = (actor == Actor::Assistant).then_some("assistant");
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
                ("created_seq", Value::SEQ),
            ],
        ));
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
