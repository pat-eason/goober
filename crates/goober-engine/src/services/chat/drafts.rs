//! Requests that are no part of a conversation: a draft of a recap or a note
//! for a handoff, and trying out a key. They keep to the limits like any other.
//!
//! The text of a draft is given to whoever asked and stored nowhere. It becomes
//! part of something only when the user confirms it.

use goober_chat::call::{ContextUse, Refusal};
use goober_chat::context::{Block, Render, Role};
use goober_chat::provider::StopReason;
use goober_protocol::chat::{ModelName, ProviderProblem, ProviderTest};
use goober_store::Id;

use super::history::{self, Place};
use super::till::{Belongs, Errand, Held, How, Job, Order, Stop};
use super::turn::{MAX_REPLY, problem};
use super::{Chat, ChatError, lock, send, settings};
use crate::services::workspace::participants;

/// What a draft is for. Says what it is called in the books.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftPurpose {
    Recap,
    Handoff,
}

impl DraftPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recap => "recap",
            Self::Handoff => "handoff",
        }
    }
}

/// Asks an agent for a text about a conversation.
pub struct Draft {
    pub place: Place,
    pub purpose: DraftPurpose,
    /// Who writes it. None takes the one that spoke last, because the provider
    /// still has the conversation in its cache for that one.
    pub agent: Option<Id>,
    /// What to write. A fixed text of Goober's, shown as from the app.
    pub instruction: String,
}

pub struct Drafted {
    pub agent: Id,
    /// What there is of it, also when the provider broke off.
    pub text: String,
    /// The model came to its end by itself.
    pub complete: bool,
    pub problem: Option<ProviderProblem>,
}

/// Only collects the text.
#[derive(Default)]
struct Collect(String);

impl Errand for Collect {
    fn started(&mut self, _: ContextUse) -> Job {
        Box::new(|_| Ok(()))
    }

    fn text(&mut self, text: &str) -> bool {
        self.0.push_str(text);
        self.0.len() <= MAX_REPLY
    }

    fn ended(&mut self, _: How) -> Job {
        Box::new(|_| Ok(()))
    }
}

/// A count for a session in one of the lists of [`super::runner::Traffic`],
/// taken back when dropped.
pub(super) struct Counted {
    chat: Chat,
    session: Id,
    drafting: bool,
}

impl Counted {
    /// None while the other of the two goes on there: text must not be read
    /// and deleted at the same time.
    pub(super) fn begin(chat: &Chat, session: &Id, drafting: bool) -> Option<Self> {
        let mut traffic = lock(&chat.inner.traffic);
        let traffic = &mut *traffic;
        let (own, other) = match drafting {
            true => (&mut traffic.drafting, &traffic.purging),
            false => (&mut traffic.purging, &traffic.drafting),
        };
        if other.contains_key(session) {
            return None;
        }
        *own.entry(session.clone()).or_default() += 1;
        Some(Self {
            chat: chat.clone(),
            session: session.clone(),
            drafting,
        })
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let mut traffic = lock(&self.chat.inner.traffic);
        let own = match self.drafting {
            true => &mut traffic.drafting,
            false => &mut traffic.purging,
        };
        if let Some(count) = own.get_mut(&self.session) {
            *count -= 1;
            if *count == 0 {
                own.remove(&self.session);
            }
        }
    }
}

pub(super) fn busy() -> ChatError {
    ChatError::refused(
        "session_busy",
        "something is being written in this session; wait or stop it first",
    )
}

impl Chat {
    /// Returns when the draft is written. Dropping the future ends it. Is never
    /// asked about: a draft belongs to no burst, so only the limit of the day
    /// can refuse it.
    pub async fn draft(&self, draft: Draft) -> Result<Drafted, ChatError> {
        let Draft {
            place,
            purpose,
            agent,
            instruction,
        } = draft;
        let _drafting = Counted::begin(self, &place.session, true).ok_or_else(busy)?;
        let here = place.clone();
        let found = self
            .read(move |r| {
                let all = participants(r, &here.session)?.ok_or_else(send::no_session)?;
                if !settings::chosen(&settings::limits(r)?) {
                    return Err(settings::not_chosen());
                }
                let agent = match agent {
                    Some(agent) => Some(agent),
                    None => history::last_speaker(r, &here)?.or_else(|| history::lead(&all)),
                };
                let Some(agent) = agent else {
                    return Ok(None);
                };
                let view = history::view(r, &here, &agent)?;
                Ok(view.map(|view| (agent, view)))
            })
            .await?;
        let (agent, view) = found.ok_or_else(|| {
            ChatError::refused(
                "nobody_to_answer",
                "the agent is archived or not in this session",
            )
        })?;
        let known = lock(&self.inner.known)
            .get(&(place.clone(), agent.clone()))
            .cloned();
        let order = Order {
            provider: view.provider,
            request: view.render.draft(view.model, &instruction),
            purpose: purpose.as_str(),
            belongs: Belongs {
                session: Some(place.session),
                agent: Some(agent.clone()),
                ..Belongs::default()
            },
            burst: None,
            known: known.as_ref(),
            approval: None,
        };
        let (text, how) = self.collect(order).await?;
        Ok(Drafted {
            agent,
            text,
            complete: how == How::Done(StopReason::EndTurn),
            problem: match how {
                How::Failed(err) => Some(problem(err)),
                _ => None,
            },
        })
    }

    /// Ask a model for one token, to find out whether the key and the model are
    /// good. It costs a little and counts like everything else.
    pub async fn test_provider(&self, params: ModelName) -> Result<ProviderTest, ChatError> {
        let provider = settings::provider(&params.provider)?;
        settings::model(&params.model)?;
        let hello = Render {
            system: Vec::new(),
            blocks: vec![Block {
                role: Role::User,
                text: "Hello".to_owned(),
            }],
            shared: 0,
        };
        let order = Order {
            provider,
            request: hello.request(params.model).max_tokens(1),
            purpose: "test",
            belongs: Belongs::default(),
            burst: None,
            known: None,
            approval: None,
        };
        let (_, how) = self.collect(order).await?;
        Ok(ProviderTest {
            problem: match how {
                How::Failed(err) => Some(problem(err)),
                _ => None,
            },
        })
    }

    async fn collect(&self, order: Order<'_>) -> Result<(String, How), ChatError> {
        let mut text = Collect::default();
        // Nobody stops it: kept so that it is not taken for an abandoned one.
        let (_keep, stop) = Stop::new();
        let done = self.inner.till.call(order, &mut text, stop).await;
        Ok((text.0, done.map_err(refused)?.how))
    }
}

/// Why a request was not sent, for somebody who cannot be asked.
fn refused(held: Held) -> ChatError {
    match held {
        Held::Store(err) => ChatError::Store(err),
        Held::Refused(Refusal::LimitsNotSet) => settings::not_chosen(),
        Held::Refused(refusal) => {
            let message = match &refusal {
                Refusal::PriceUnknown => {
                    "nobody knows what the model costs; enter its price, or turn both limits off"
                        .to_owned()
                }
                Refusal::ContextFull { .. } => {
                    "the conversation is longer than the model can read".to_owned()
                }
                Refusal::DailyStop { spent, limit, .. } => {
                    format!("this could pass the limit of the day: {spent} of {limit} are spent")
                }
                Refusal::LimitsNotSet | Refusal::Ask(_) => "it needs a yes first".to_owned(),
            };
            ChatError::refused(refusal.code(), message)
        }
        Held::NoKey => ChatError::refused("no_key", "there is no API key for this provider"),
        Held::Keys(code) => {
            ChatError::refused(code, "the place where keys are kept did not allow this")
        }
        Held::NoProvider => ChatError::refused(
            "provider_unavailable",
            "the engine could not set up a connection; its log says more",
        ),
        Held::Stopped => ChatError::refused("stopped", "it was stopped"),
    }
}
