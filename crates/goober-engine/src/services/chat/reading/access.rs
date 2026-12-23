//! Which agent is given which tools.
//!
//! [`allows`] is the one place that says yes or no, and it is asked before every
//! request. It goes by what the tools can do together and by how things are at
//! that moment, and never by what an agent was told: a prompt is no wall.
//!
//! Whether a model can use tools at all is another question. Nobody can look
//! that up for every model, least of all behind a proxy. So what a model did
//! last is remembered for the place it is at, and one that nobody knows is given
//! the tools and tried once without them if it refuses.

use std::collections::HashMap;

use goober_chat::abilities::FileAccess;
use goober_chat::provider::{ProviderId, ProviderRequest};
use goober_chat::tools::{Room, Support, Tool, ToolSet};
use goober_protocol::reading::AgentReading;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use crate::services::chat::settings;
use crate::services::workspace::{Participants, Rows};
use crate::settings_registry::LITELLM_ADDRESS;

/// What a set of tools can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::services::chat) struct Does {
    pub reads_private: bool,
    pub sends_out: bool,
    pub writes_in_goober: bool,
}

impl Does {
    pub(in crate::services::chat) fn of(tools: &[Tool]) -> Self {
        Self {
            reads_private: tools.iter().any(|it| it.reads_private()),
            sends_out: tools.iter().any(|it| it.sends_out()),
            writes_in_goober: tools.iter().any(|it| it.writes_in_goober()),
        }
    }
}

/// How things are when a request is about to leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services::chat) struct Now {
    /// The user has said that the agents of this project may read its files, and
    /// has not taken that back.
    pub may_read: bool,
    /// The request has something in it that only the user has: a conversation,
    /// what was read from a file, or a plan.
    pub has_private: bool,
}

/// Whether tools that can do this may go with a request.
///
/// A way out for what only the user has is refused, whoever asks for it and
/// whatever was clicked. That is also why something that sends does not write
/// here as well.
pub(in crate::services::chat) fn allows(does: Does, now: Now) -> bool {
    let is_way_out = does.sends_out && (does.reads_private || now.has_private);
    let sends_and_writes = does.sends_out && does.writes_in_goober;
    !is_way_out && !sends_and_writes && (now.may_read || !does.reads_private)
}

/// Where the models of a provider are, by a name that says nothing about it to
/// anybody else: the provider itself, or for the user's proxy the id of the text
/// that has its address. A new address is a new place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::services::chat) struct At(String);

impl At {
    pub(in crate::services::chat) fn read(
        db: &impl Rows,
        provider: ProviderId,
    ) -> Result<Self, StoreError> {
        if provider != ProviderId::LiteLlm {
            return Ok(Self(provider.as_str().to_owned()));
        }
        let address = db.one(
            "SELECT value_content_id FROM setting WHERE key = ?1",
            [LITELLM_ADDRESS],
            |row| row.get::<_, Option<String>>(0),
        )?;
        // Without an address nothing is sent, so nothing is learned about it.
        Ok(Self(address.flatten().unwrap_or_default()))
    }
}

/// Whether this model can use tools, as far as anybody knows.
pub(in crate::services::chat) fn support(
    db: &impl Rows,
    provider: ProviderId,
    model: &str,
) -> Result<Support, StoreError> {
    let listed = settings::prices(db, provider, model)?.model(provider, model);
    let seen = seen(db, &At::read(db, provider)?, model)?;
    Ok(Support::of(seen, listed.tools, None))
}

/// What the last reply showed. None when there was none.
pub(super) fn seen(db: &impl Rows, at: &At, model: &str) -> Result<Option<bool>, StoreError> {
    let sql = "SELECT takes FROM model_tools WHERE place = ?1 AND model = ?2";
    db.one(sql, [at.0.as_str(), model], |row| row.get(0))
}

/// Remember what a reply showed, unless that is known.
fn learn(tx: &mut WriteTx<'_>, at: &At, model: &str, takes: bool) -> Result<(), StoreError> {
    if at.0.is_empty() || seen(tx, at, model)? == Some(takes) {
        return Ok(());
    }
    let row = RowChange::upsert(
        "model_tools",
        [
            ("place", Value::token(&at.0)?),
            ("model", Value::token(model)?),
        ],
        [("takes", takes.into()), ("updated_seq", Value::SEQ)],
    );
    let event = event(Actor::System, "model.tools_seen", model)?.data("takes", takes);
    tx.append(event.row(row)).map(drop)
}

/// Forget it, so that the next reply finds out anew.
pub(super) fn forget(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    at: &At,
    model: &str,
) -> Result<(), StoreError> {
    if seen(tx, at, model)?.is_none() {
        return Ok(());
    }
    let row = RowChange::delete(
        "model_tools",
        [
            ("place", Value::token(&at.0)?),
            ("model", Value::token(model)?),
        ],
    );
    let event = event(actor, "model.tools_forgotten", model)?;
    tx.append(event.row(row)).map(drop)
}

fn event(actor: Actor, kind: &'static str, model: &str) -> Result<NewEvent, StoreError> {
    let event = NewEvent::new(actor, kind, "model_tools", "model_tools");
    Ok(event.data("model", Value::token(model)?))
}

/// What the agents of a conversation may do with the files of its project. Read
/// once for all of them.
#[derive(Default)]
pub(in crate::services::chat) struct Access(HashMap<Id, (Support, Leave)>);

impl Access {
    /// Nobody may do anything, as in a draft: that is one request for one text.
    pub(in crate::services::chat) fn none() -> Self {
        Self::default()
    }

    pub(in crate::services::chat) fn read(
        db: &impl Rows,
        all: &Participants,
        is_live: bool,
    ) -> Result<Self, StoreError> {
        let does = Does::of(ToolSet::files().tools());
        if !is_live || !allows(does, Now::of(db, &all.project)?) {
            return Ok(Self::none());
        }
        let mut found = HashMap::new();
        for agent in &all.agents {
            if let Some(provider) = ProviderId::from_name(&agent.provider) {
                let listed = settings::prices(db, provider, &agent.model)?;
                let same = Same {
                    does,
                    agent: agent.id.clone(),
                    project: all.project.clone(),
                    provider,
                    model: agent.model.clone(),
                    at: At::read(db, provider)?,
                };
                let room = Room::new(listed.model(provider, &agent.model).context);
                let support = support(db, provider, &agent.model)?;
                found.insert(agent.id.clone(), (support, Leave { same, room }));
            }
        }
        Ok(Self(found))
    }

    /// What this agent has. The text about what it can do and the tools that it
    /// is given come from here together, so that one never says more than the
    /// other.
    pub(in crate::services::chat) fn of(&self, agent: &Id) -> Files {
        let Some((support, leave)) = self.0.get(agent) else {
            return Files::NONE;
        };
        let access = match (leave.same.provider, support) {
            (_, Support::No) => return Files::NONE,
            // Between a proxy and a model a tool can get lost without a word,
            // today or after somebody has changed something there.
            (ProviderId::LiteLlm, _) | (_, Support::Unknown) => FileAccess::IfGiven,
            (_, Support::Yes) => FileAccess::On,
        };
        Files {
            access,
            support: *support,
            leave: Some(leave.clone()),
        }
    }
}

/// What one agent may do with files.
#[derive(Debug, Clone)]
pub(in crate::services::chat) struct Files {
    /// What it is told about that.
    pub access: FileAccess,
    support: Support,
    /// None when it has no tools.
    pub leave: Option<Leave>,
}

/// What a reply goes by in which an agent can look at something.
#[derive(Debug, Clone)]
pub(in crate::services::chat) struct Leave {
    pub same: Same,
    pub room: Room,
}

impl Files {
    const NONE: Self = Self {
        access: FileAccess::Off,
        support: Support::No,
        leave: None,
    };

    /// Put the tools to a request, if the agent has any.
    pub(in crate::services::chat) fn with(&self, request: ProviderRequest) -> ProviderRequest {
        match self.access {
            FileAccess::Off => request,
            FileAccess::On | FileAccess::IfGiven => {
                request.offering(ToolSet::files(), self.support)
            }
        }
    }
}

/// What the user has said about this project.
pub(super) fn switch(db: &impl Rows, project: &Id) -> Result<AgentReading, StoreError> {
    let found = db.one(
        "SELECT agent_reading FROM project WHERE id = ?1",
        [project.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let found = found.as_deref().and_then(AgentReading::from_name);
    Ok(found.unwrap_or(AgentReading::NotTold))
}

impl Now {
    /// For a request that is part of a conversation in this project.
    fn of(db: &impl Rows, project: &Id) -> Result<Self, StoreError> {
        Ok(Self {
            may_read: switch(db, project)? == AgentReading::On,
            has_private: true,
        })
    }
}

/// What has to stay as it is for as long as a reply is being written that has
/// read something: what it has read is for the place that it was read for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::services::chat) struct Same {
    /// What the tools can do that the reply began with.
    pub does: Does,
    pub agent: Id,
    pub project: Id,
    pub provider: ProviderId,
    pub model: String,
    pub at: At,
}

/// Why the rest of a reply can't be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::services::chat) enum Changed {
    /// The agents of this project may not read files any more.
    Off,
    /// The agent has another provider, model or address by now, or is gone.
    Agent,
}

impl Changed {
    /// The end of the reply, as it is stored.
    pub(in crate::services::chat) fn code(self) -> &'static str {
        match self {
            Self::Off => "reading_off",
            Self::Agent => "agent_changed",
        }
    }
}

impl Same {
    /// None when nothing has changed.
    pub(in crate::services::chat) fn changed(
        &self,
        db: &impl Rows,
    ) -> Result<Option<Changed>, StoreError> {
        if !allows(self.does, Now::of(db, &self.project)?) {
            return Ok(Some(Changed::Off));
        }
        let now = db.one(
            "SELECT provider, model FROM agent WHERE id = ?1 AND archived = 0",
            [self.agent.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        let is_same = now.is_some_and(|(provider, model)| {
            provider == self.provider.as_str() && model == self.model
        });
        let is_there = At::read(db, self.provider)? == self.at;
        Ok((!is_same || !is_there).then_some(Changed::Agent))
    }

    /// Remember what a reply has shown about the model.
    pub(in crate::services::chat) fn learn(
        &self,
        tx: &mut WriteTx<'_>,
        takes: bool,
    ) -> Result<(), StoreError> {
        learn(tx, &self.at, &self.model, takes)
    }
}

#[cfg(test)]
mod tests {
    use goober_chat::context::Render;

    use super::*;

    const ON: Now = Now {
        may_read: true,
        has_private: true,
    };

    /// What a later tool must never bring about, whoever adds it.
    #[test]
    fn one_place_decides() {
        let files = Does::of(ToolSet::files().tools());
        assert!(files.reads_private && !files.sends_out && !files.writes_in_goober);
        assert!(allows(files, ON));
        let off = Now {
            may_read: false,
            ..ON
        };
        assert!(!allows(files, off));

        let writes = Does {
            writes_in_goober: true,
            ..Does::default()
        };
        // It needs no yes for the files: it reaches none.
        assert!(allows(writes, off));
        let both = Does {
            reads_private: true,
            ..writes
        };
        assert!(allows(both, ON) && !allows(both, off));

        let sends = Does {
            sends_out: true,
            ..Does::default()
        };
        let empty = Now {
            may_read: true,
            has_private: false,
        };
        assert!(allows(sends, empty));
        assert!(!allows(sends, ON), "with a conversation");
        for more in [files, writes, both] {
            let does = Does {
                sends_out: true,
                ..more
            };
            assert!(!allows(does, ON) && !allows(does, empty), "{does:?}");
        }
    }

    /// The text never says more than the tools allow, and never less.
    #[test]
    fn text_and_tools_belong_together() {
        let agent = Id::new();
        let of = |provider, support| {
            let same = Same {
                does: Does::of(ToolSet::files().tools()),
                agent: agent.clone(),
                project: Id::new(),
                provider,
                model: "model".to_owned(),
                at: At(String::new()),
            };
            let room = Room::new(None);
            let all = HashMap::from([(agent.clone(), (support, Leave { same, room }))]);
            let files = Access(all).of(&agent);
            let request = files.with(Render::default().request("model"));
            assert_eq!(request.has_tools(), files.access != FileAccess::Off);
            assert_eq!(request.has_tools(), files.leave.is_some());
            files.access
        };
        let (company, proxy) = (ProviderId::Anthropic, ProviderId::LiteLlm);
        assert_eq!(of(company, Support::Yes), FileAccess::On);
        assert_eq!(of(company, Support::Unknown), FileAccess::IfGiven);
        assert_eq!(of(proxy, Support::Yes), FileAccess::IfGiven);
        assert_eq!(of(proxy, Support::Unknown), FileAccess::IfGiven);
        for provider in [company, proxy] {
            assert_eq!(of(provider, Support::No), FileAccess::Off);
        }
        assert_eq!(Access::none().of(&agent).access, FileAccess::Off);
    }
}
