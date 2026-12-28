//! Agents that look at the files of their project.
//!
//! - `access` decides which agent is given which tools, before every request.
//! - `look` does what an agent asks for, and `search` the part of it that goes
//!   through many files.
//! - `kept` writes down what was sent, without a word of what is in it, and
//!   answers whether something was read before a text was written.
//!
//! How a reply goes on after an agent has looked is the business of
//! [`reply`](super::reply). What it has read is in memory there while the reply
//! is written, and nowhere else.
//!
//! Here are the commands: the user's yes and no, and what there is to know about
//! it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use goober_chat::provider::{Address, ProviderId};
use goober_chat::tools::Support;
use goober_protocol::message::ErrorBody;
use goober_protocol::reading::{
    AgentFiles, AgentReading, CanRead, FilesRead, ProjectReading, ReadingPlace, SetAgentReading,
    WhyNotRead,
};
use goober_protocol::workspace::{Project, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, Value};

use super::{Chat, ChatError, messages, settings};
use crate::connection::AppOrigin;
use crate::registry::Registry;
use crate::services::files::IgnoreProvider;
use crate::services::providers_litellm::chosen;
use crate::services::tasks::check_project_open;
use crate::services::workspace::{Rows, find_project, versioned};

pub(super) mod access;
pub(super) mod kept;
pub(super) mod look;
mod search;

pub(in crate::services) use kept::{Written, was_read};
use look::Looker;

/// Whether agents are given tools at all, once the user has said yes.
///
/// It is on because the app shows what an agent has read, asks for every link in a
/// message that was written afterwards, and asks before the first look into a
/// project that was there before. Without those screens it has to be off: see
/// `app/e2e/reading.spec.ts`.
pub(crate) const AGENT_READING_LIVE: bool = true;

/// How long a reply keeps what its agent has read while it waits for the user.
/// After that it is let go of, and a later yes begins the reply again.
const HOLDS_FOR: Duration = Duration::from_secs(30 * 60);

/// What there is of all this in memory.
pub(super) struct Reading {
    pub looker: Looker,
    /// Only a test changes these two.
    is_live: AtomicBool,
    holds_for: AtomicU64,
}

impl Default for Reading {
    fn default() -> Self {
        let holds_for = u64::try_from(HOLDS_FOR.as_millis()).unwrap_or(u64::MAX);
        Self {
            looker: Looker::default(),
            is_live: AtomicBool::new(AGENT_READING_LIVE),
            holds_for: AtomicU64::new(holds_for),
        }
    }
}

impl Reading {
    pub(super) fn is_live(&self) -> bool {
        self.is_live.load(Ordering::Relaxed)
    }

    pub(super) fn holds_for(&self) -> Duration {
        Duration::from_millis(self.holds_for.load(Ordering::Relaxed))
    }

    /// An engine for tests can have what no other has yet, does not wait for half
    /// an hour, and gives a busy machine the time that it needs.
    #[cfg(feature = "test-providers")]
    pub(super) fn set(
        &self,
        is_live: bool,
        holds_for: Option<u64>,
        call: Option<u64>,
        search: Option<u64>,
    ) {
        self.is_live.store(is_live, Ordering::Relaxed);
        if let Some(holds_for) = holds_for {
            self.holds_for.store(holds_for, Ordering::Relaxed);
        }
        let mut longest = self.looker.longest();
        if let Some(call) = call.map(Duration::from_millis) {
            longest.call = call;
            longest.list = call;
            longest.search = call;
        }
        if let Some(search) = search.map(Duration::from_millis) {
            longest.search = search;
        }
        self.looker.set_longest(longest);
    }
}

impl Chat {
    /// Until somebody does, no agent gets anything of a file: nobody could say
    /// what git ignores.
    pub fn provide_ignored(&self, provider: std::sync::Arc<dyn IgnoreProvider>) {
        self.inner.reading.looker.provide_ignored(provider);
    }

    /// The user's yes or no to agents that read the files of a project. It takes
    /// an [`AppOrigin`], because nobody says that for the user.
    pub async fn set_agent_reading(
        &self,
        _origin: &AppOrigin,
        params: SetAgentReading,
    ) -> Result<Versioned<Project>, ChatError> {
        let done = self.write(move |tx| {
            check_project_open(tx, &params.id)?;
            let (id, now) = find_project(tx, &params.id)?;
            let new = match params.on {
                true => AgentReading::On,
                false => AgentReading::Off,
            };
            if now.agent_reading != new {
                let set = [
                    ("agent_reading", new.as_str().into()),
                    ("updated_seq", Value::SEQ),
                ];
                let row = RowChange::update("project", [("id", (&id).into())], set);
                let event = NewEvent::new(Actor::User, "project.agent_reading_set", "project", &id);
                tx.append(event.data("agent_reading", new.as_str()).row(row))?;
            }
            versioned(tx, find_project(tx, &params.id)?.1)
        });
        Ok(done.await?.value)
    }

    /// What to tell the user before they say it.
    pub async fn agent_reading(&self, id: String) -> Result<Versioned<ProjectReading>, ChatError> {
        self.read(move |r| {
            let (id, project) = find_project(r, &id)?;
            // Those of its channel join every new session, and a session can have
            // others than both have by now.
            let agents = r.rows(
                "SELECT a.id FROM agent AS a
                 WHERE a.archived = 0 AND a.id IN (
                   SELECT agent_id FROM project_agent WHERE project_id = ?1
                   UNION
                   SELECT m.agent_id FROM channel_member AS m JOIN project AS p
                     ON p.channel_id = m.channel_id
                   WHERE p.id = ?1
                   UNION
                   SELECT m.agent_id FROM session_agent AS m JOIN session AS s
                     ON s.id = m.session_id AND s.state = 'open'
                   WHERE s.project_id = ?1)
                 ORDER BY a.created_seq",
                [id.as_str()],
                |row| row.get::<_, String>(0),
            )?;
            let agents = agents.iter().map(|agent| of_agent(r, agent));
            let agents = agents.collect::<Result<Vec<_>, ChatError>>()?;
            let mut places: Vec<ReadingPlace> = Vec::new();
            for agent in agents.iter().filter(|it| it.can_read != CanRead::No) {
                if !places.contains(&agent.place) {
                    places.push(agent.place.clone());
                }
            }
            let value = ProjectReading {
                agent_reading: project.agent_reading,
                places,
                agents,
            };
            versioned(r, value)
        })
        .await
    }

    /// Whether this agent can read files, and why not.
    pub async fn file_access(&self, agent: String) -> Result<Versioned<AgentFiles>, ChatError> {
        self.read(move |r| versioned(r, of_agent(r, &agent)?)).await
    }

    /// Forget that a model has refused tools. Its next reply is given them.
    pub async fn try_files_again(
        &self,
        actor: Actor,
        agent: String,
    ) -> Result<Versioned<AgentFiles>, ChatError> {
        let done = self.write(move |tx| {
            let (_, provider, model) = find_agent(tx, &agent)?;
            let at = access::At::read(tx, provider)?;
            access::forget(tx, actor, &at, &model)?;
            versioned(tx, of_agent(tx, &agent)?)
        });
        Ok(done.await?.value)
    }

    /// Which files an agent was given for a reply.
    pub async fn files_read(&self, message: String) -> Result<Versioned<FilesRead>, ChatError> {
        let id = Id::parse(&message).map_err(|_| messages::no_message())?;
        self.read(move |r| {
            let found = kept::files_read(r, &id)?;
            versioned(r, found.ok_or_else(messages::no_message)?)
        })
        .await
    }
}

/// The one method that takes who asks: nobody but the user's own hands.
pub(super) fn register(registry: &mut Registry, chat: &Chat) {
    let chat = chat.clone();
    registry.method(
        "project.set_agent_reading",
        move |origin: AppOrigin, params: SetAgentReading| {
            let chat = chat.clone();
            async move {
                let done = chat.set_agent_reading(&origin, params).await;
                done.map_err(ErrorBody::from)
            }
        },
    );
}

/// An agent, its provider and its model.
fn find_agent(db: &impl Rows, agent: &str) -> Result<(Id, ProviderId, String), ChatError> {
    let missing = || ChatError::refused("agent_not_found", "there is no such agent");
    let id = Id::parse(agent).map_err(|_| missing())?;
    let found = db.one(
        "SELECT provider, model FROM agent WHERE id = ?1",
        [id.as_str()],
        |row| Ok((row.get::<_, String>(0)?, row.get(1)?)),
    )?;
    let (provider, model) = found.ok_or_else(missing)?;
    Ok((id, settings::provider(&provider)?, model))
}

fn of_agent(db: &impl Rows, agent: &str) -> Result<AgentFiles, ChatError> {
    let (id, provider, model) = find_agent(db, agent)?;
    let support = access::support(db, provider, &model)?;
    let seen = access::seen(db, &access::At::read(db, provider)?, &model)?;
    let address = match provider {
        ProviderId::LiteLlm => chosen(db)?.map(|it| Address::short(&it.address).to_owned()),
        _ => None,
    };
    Ok(AgentFiles {
        agent_id: id.to_string(),
        place: ReadingPlace {
            provider: provider.as_str().to_owned(),
            address,
        },
        model,
        can_read: match support {
            Support::Yes => CanRead::Yes,
            Support::No => CanRead::No,
            Support::Unknown => CanRead::Unknown,
        },
        why_not: (support == Support::No).then_some(match seen {
            Some(_) => WhyNotRead::Refused,
            None => WhyNotRead::Route,
        }),
    })
}

#[cfg(test)]
mod tests {
    use goober_chat::tools::{
        CALLS_PER_ROUND, ROUNDS_PER_BURST, ROUNDS_PER_REPLY, TEXT_PER_CALL, TEXT_PER_REPLY,
        TEXT_PER_REPLY_OF_UNKNOWN_SIZE,
    };

    use super::*;

    /// The user has to see what an agent has read, and is asked about every link in
    /// what was written after that. Whoever takes one of those screens away turns
    /// this off as well.
    #[test]
    fn on_with_the_screens() {
        let has = |file: &str, what: &str| assert!(file.contains(what), "{what}");
        let message = include_str!("../../../../../../app/src/renderer/chat/message.tsx");
        has(message, "<ReadLine message={message} />");
        has(
            message,
            "<AlwaysAsk value={message.after_reading === true}>",
        );
        let talk = include_str!("../../../../../../app/src/renderer/chat/conversation.tsx");
        has(talk, "<ReadingQuestion");
        // And, with an agent on a ChatGPT plan, that OpenAI may train on it.
        let ask = include_str!("../../../../../../app/src/renderer/reading/ask.tsx");
        has(ask, "<MayTrain text={training} />");
        assert!(Reading::default().is_live(), "see AGENT_READING_LIVE");
        assert_eq!(Reading::default().holds_for(), Duration::from_secs(1_800));
    }

    fn words(document: &str) -> String {
        document.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// What the user can read about this is what it does, once and in one place.
    #[test]
    fn docs_and_roadmap() {
        let security = words(include_str!("../../../../../../docs/SECURITY.md"));
        let roadmap = words(include_str!("../../../../../../docs/ROADMAP.md"));
        let kib = |bytes: usize| bytes / 1024;
        for (document, phrase) in [
            (&security, "## Agents reading files"),
            (
                &security,
                "What an agent reads goes to the provider of that agent",
            ),
            (
                &security,
                "A provider keeps what it got for as long as its own terms say",
            ),
            (
                &security,
                "Submodules and other repositories in the folder are not entered",
            ),
            (&security, "That is a best effort, and no promise."),
            (
                &security,
                "It misses a password in source code or in a sentence",
            ),
            (&security, "In a folder without git nothing is ignored"),
            (&security, "A search has the same rules, for every file."),
            (
                &security,
                "How many entries are left out doesn't depend on what is looked for.",
            ),
            (&security, "Nothing of a file is kept."),
            (
                &security,
                "What an agent quotes in its answer is a part of the conversation",
            ),
            (
                &security,
                "no chat agent having a tool that sends anything to anybody but",
            ),
            (&security, "A change of that needs a security review first"),
            (
                &security,
                "A hard link that leads to a file outside of the project is read",
            ),
            (&security, "What is written there is not marked."),
            (&security, "## What leaves the Mac"),
            (&security, "and the text of the files that it reads"),
            (
                &roadmap,
                "they can read files of their project if you allow it, and write plan documents \
                 inside Goober",
            ),
        ] {
            assert_eq!(document.matches(phrase).count(), 1, "{phrase}");
        }
        assert!(!roadmap.contains("tools for chat agents in channels"));
        for limit in [
            format!("at most {ROUNDS_PER_REPLY} times for a reply"),
            format!("at up to {CALLS_PER_ROUND} things each time"),
            format!("all agents together {ROUNDS_PER_BURST} times in a burst"),
            format!("at most {} KiB of text from files", kib(TEXT_PER_REPLY)),
            format!("or {} KiB when nobody", kib(TEXT_PER_REPLY_OF_UNKNOWN_SIZE)),
            format!("one look at most {} KiB", kib(TEXT_PER_CALL)),
            format!("for {} minutes at most", HOLDS_FOR.as_secs() / 60),
        ] {
            assert!(security.contains(&limit), "{limit}");
        }

        // That it is off is said for as long as it is.
        let documents = [
            security,
            words(include_str!("../../../../../../docs/ARCHITECTURE.md")),
            words(include_str!("../../../../../../docs/LITELLM.md")),
            words(include_str!("../../../../../../docs/PROTOCOL.md")),
        ];
        for document in documents {
            let says_off = document.contains("not turned on yet");
            assert_eq!(says_off, !AGENT_READING_LIVE, "{document:.60}");
        }
    }
}
