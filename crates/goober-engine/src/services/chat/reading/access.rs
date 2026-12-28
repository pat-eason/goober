//! Which agent is given which tools.
//!
//! [`allows`] is the one place that says yes or no, and it is asked before every
//! request. It goes by what the tools can do together and by how things are at
//! that moment, and never by what an agent was told: a prompt is no wall.
//!
//! There are two switches, both off at first and both only for the user. That of
//! a project is about its files, and holds for all of its agents. That of an agent
//! is about plan documents, wherever it takes part. An agent gets the largest set
//! of tools that both allow.
//!
//! Whether a model can use tools at all is another question. Nobody can look
//! that up for every model, least of all behind a proxy. So what a model did
//! last is remembered for the place it is at, and one that nobody knows is given
//! the tools and tried once without them if it refuses. An agent on a plan has none
//! at all so far, whatever its model can do: see [`PLANS_TAKE_TOOLS`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use goober_chat::abilities::{DocumentAccess, FileAccess};
use goober_chat::documents::Listed;
use goober_chat::provider::{ProviderId, ProviderRequest};
use goober_chat::spend::Pays;
use goober_chat::tools::{Room, Support, Tool, ToolSet};
use goober_protocol::reading::AgentReading;
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use crate::services::chat::{documents, settings};
use crate::services::workspace::{Participants, Rows};
use crate::settings_registry::LITELLM_ADDRESS;

/// What a set of tools can do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Does {
    reads_files: bool,
    reads_private: bool,
    sends_out: bool,
    writes_in_goober: bool,
    is_of_documents: bool,
}

impl Does {
    fn of(tools: &[Tool]) -> Self {
        let any = |can: fn(Tool) -> bool| tools.iter().any(|it| can(*it));
        Self {
            reads_files: any(Tool::reads_files),
            reads_private: any(Tool::reads_private),
            sends_out: any(Tool::sends_out),
            writes_in_goober: any(Tool::writes_in_goober),
            is_of_documents: any(Tool::is_of_documents),
        }
    }
}

/// How things are when a request is about to leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Now {
    /// The user has said that the agents of this project may read its files, and
    /// has not taken that back.
    may_read: bool,
    /// The user has said that this agent may read and write plan documents, and
    /// has not taken that back.
    may_plan: bool,
    /// The request has something in it that only the user has: a conversation,
    /// what was read from a file, or a plan.
    has_private: bool,
}

/// Whether tools that can do this may go with a request.
///
/// A way out for what only the user has is refused, whoever asks for it and
/// whatever was clicked. That is also why something that sends does not write
/// here as well.
fn allows(does: Does, now: Now) -> bool {
    let is_way_out = does.sends_out && (does.reads_private || now.has_private);
    let sends_and_writes = does.sends_out && does.writes_in_goober;
    let is_allowed = (now.may_read || !does.reads_files) && (now.may_plan || !does.is_of_documents);
    !is_way_out && !sends_and_writes && is_allowed
}

/// The largest set of tools that an agent may have now.
fn largest(now: Now) -> Option<ToolSet> {
    let sets = [ToolSet::files_and_plan(), ToolSet::files(), ToolSet::plan()];
    sets.into_iter()
        .find(|it| allows(Does::of(it.tools()), now))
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

/// Whether agents on a plan of the user's, whichever it is, are given tools. They are not: no way to a
/// plan takes any from Goober yet. So such an agent is told that it can't look at
/// files, also where the user has said yes to that, and gets no list of documents,
/// because it could do nothing with one.
///
/// Only a test changes this, to see what a reply on a plan does that takes more than
/// one request.
static PLANS_TAKE_TOOLS: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "test-providers")]
pub(in crate::services::chat) fn let_plans_take_tools(is_so: bool) {
    PLANS_TAKE_TOOLS.store(is_so, Ordering::Relaxed);
}

/// Whether this model can use tools, as far as anybody knows.
pub(in crate::services::chat) fn support(
    db: &impl Rows,
    provider: ProviderId,
    model: &str,
) -> Result<Support, StoreError> {
    if provider.pays() == Pays::Plan && !PLANS_TAKE_TOOLS.load(Ordering::Relaxed) {
        return Ok(Support::No);
    }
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

/// What the agents of a conversation may do with the files of its project and with
/// its plan documents. Read once for all of them.
#[derive(Default)]
pub(in crate::services::chat) struct Access {
    agents: HashMap<Id, (Support, Leave)>,
    /// The plan documents that there are. Only read if somebody can open one.
    listed: Vec<Listed>,
}

impl Access {
    /// Nobody may do anything, as in a draft: that is one request for one text.
    pub(in crate::services::chat) fn none() -> Self {
        Self::default()
    }

    /// `is_live` says whether this engine lets agents read files at all.
    pub(in crate::services::chat) fn read(
        db: &impl Rows,
        session: &Id,
        all: &Participants,
        is_live: bool,
    ) -> Result<Self, StoreError> {
        let mut agents = HashMap::new();
        for agent in &all.agents {
            let Some(provider) = ProviderId::from_name(&agent.provider) else {
                continue;
            };
            let mut now = Now::of(db, &all.project, &agent.id)?;
            now.may_read &= is_live;
            let Some(set) = largest(now) else {
                continue;
            };
            let listed = settings::prices(db, provider, &agent.model)?;
            let same = Same {
                set,
                agent: agent.id.clone(),
                project: all.project.clone(),
                provider,
                model: agent.model.clone(),
                at: At::read(db, provider)?,
            };
            let room = Room::new(listed.model(provider, &agent.model).context);
            let support = support(db, provider, &agent.model)?;
            agents.insert(agent.id.clone(), (support, Leave { same, room }));
        }
        let mut sets = agents.values().map(|(_, leave)| leave.same.set);
        let listed = match sets.any(ToolSet::has_documents) {
            true => documents::listed(db, session)?,
            false => Vec::new(),
        };
        Ok(Self { agents, listed })
    }

    /// What this agent has. The text about what it can do and the tools that it
    /// is given come from here together, so that one never says more than the
    /// other.
    pub(in crate::services::chat) fn of(&self, agent: &Id) -> Given {
        let Some((support, leave)) = self.agents.get(agent) else {
            return Given::NONE;
        };
        let is_sure = match (leave.same.provider, support) {
            (_, Support::No) => return Given::NONE,
            // Between a proxy and a model a tool can get lost without a word,
            // today or after somebody has changed something there.
            (ProviderId::LiteLlm, _) | (_, Support::Unknown) => false,
            (_, Support::Yes) => true,
        };
        let set = leave.same.set;
        Given {
            files: match (set.has_files(), is_sure) {
                (false, _) => FileAccess::Off,
                (true, true) => FileAccess::On,
                (true, false) => FileAccess::IfGiven,
            },
            documents: match (set.has_documents(), is_sure) {
                (false, _) => DocumentAccess::Off,
                (true, true) => DocumentAccess::On,
                (true, false) => DocumentAccess::IfGiven,
            },
            support: *support,
            leave: Some(leave.clone()),
            listed: match set.has_documents() {
                true => self.listed.clone(),
                false => Vec::new(),
            },
        }
    }
}

/// What one agent is given.
#[derive(Debug, Clone)]
pub(in crate::services::chat) struct Given {
    /// What it is told about files, and about plan documents.
    pub files: FileAccess,
    pub documents: DocumentAccess,
    support: Support,
    /// None when it has no tools.
    pub leave: Option<Leave>,
    /// The plan documents that it can open.
    listed: Vec<Listed>,
}

/// What a reply goes by in which an agent can look at something.
#[derive(Debug, Clone)]
pub(in crate::services::chat) struct Leave {
    pub same: Same,
    pub room: Room,
}

impl Given {
    const NONE: Self = Self {
        files: FileAccess::Off,
        documents: DocumentAccess::Off,
        support: Support::No,
        leave: None,
        listed: Vec::new(),
    };

    /// Put the tools to a request, if the agent has any, and with those for plan
    /// documents the list of what there is.
    pub(in crate::services::chat) fn with(&self, request: ProviderRequest) -> ProviderRequest {
        match &self.leave {
            None => request,
            Some(leave) => request
                .offering(leave.same.set, self.support)
                .listing(&self.listed),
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
    /// For a request to this agent that is part of a conversation in this project.
    fn of(db: &impl Rows, project: &Id, agent: &Id) -> Result<Self, StoreError> {
        let may_plan = db.one(
            "SELECT plan_documents FROM agent WHERE id = ?1",
            [agent.as_str()],
            |row| row.get::<_, bool>(0),
        )?;
        Ok(Self {
            may_read: switch(db, project)? == AgentReading::On,
            may_plan: may_plan.unwrap_or(false),
            has_private: true,
        })
    }
}

/// What has to stay as it is for as long as a reply is being written that has
/// read something: what it has read is for the place that it was read for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::services::chat) struct Same {
    /// The tools that the reply began with.
    pub set: ToolSet,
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
    Reading,
    /// This agent may not read and write plan documents any more.
    Documents,
    /// The agent has another provider, model or address by now, or is gone.
    Agent,
}

impl Changed {
    /// The end of the reply, as it is stored.
    pub(in crate::services::chat) fn code(self) -> &'static str {
        match self {
            Self::Reading => "reading_off",
            Self::Documents => "documents_off",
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
        let now = Now::of(db, &self.project, &self.agent)?;
        if !allows(Does::of(self.set.tools()), now) {
            return Ok(Some(match self.set.has_files() && !now.may_read {
                true => Changed::Reading,
                false => Changed::Documents,
            }));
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
    use goober_chat::decision::Writer;
    use goober_chat::documents::After;

    use super::*;

    const ON: Now = Now {
        may_read: true,
        may_plan: true,
        has_private: true,
    };

    /// Each switch opens its own tools and never those of the other.
    #[test]
    fn two_switches_and_three_sets() {
        let of = |may_read, may_plan| {
            largest(Now {
                may_read,
                may_plan,
                has_private: true,
            })
        };
        assert_eq!(of(false, false), None);
        assert_eq!(of(true, false), Some(ToolSet::files()));
        assert_eq!(of(false, true), Some(ToolSet::plan()));
        assert_eq!(of(true, true), Some(ToolSet::files_and_plan()));
    }

    /// What a later tool must never bring about, whoever adds it.
    #[test]
    fn one_place_decides() {
        let files = Does::of(ToolSet::files().tools());
        assert!(files.reads_files && files.reads_private);
        assert!(!files.sends_out && !files.writes_in_goober && !files.is_of_documents);
        let plan = Does::of(ToolSet::plan().tools());
        assert!(plan.is_of_documents && plan.reads_private && plan.writes_in_goober);
        assert!(!plan.sends_out && !plan.reads_files);
        let both = Does::of(ToolSet::files_and_plan().tools());
        let no_files = Now {
            may_read: false,
            ..ON
        };
        let no_plan = Now {
            may_plan: false,
            ..ON
        };
        for (does, with_no_files, with_no_plan) in [
            (files, false, true),
            (plan, true, false),
            (both, false, false),
        ] {
            assert!(allows(does, ON));
            assert_eq!(allows(does, no_files), with_no_files, "{does:?}");
            assert_eq!(allows(does, no_plan), with_no_plan, "{does:?}");
        }

        let sends = Does {
            sends_out: true,
            ..Does::default()
        };
        let empty = Now {
            has_private: false,
            ..ON
        };
        assert!(allows(sends, empty));
        assert!(!allows(sends, ON), "with a conversation");
        let writes = Does {
            writes_in_goober: true,
            ..Does::default()
        };
        assert!(allows(writes, ON));
        for more in [files, plan, both, writes] {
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
        const NOTHING: (FileAccess, DocumentAccess) = (FileAccess::Off, DocumentAccess::Off);
        let agent = Id::new();
        let of = |set: ToolSet, provider, support| {
            let same = Same {
                set,
                agent: agent.clone(),
                project: Id::new(),
                provider,
                model: "model".to_owned(),
                at: At(String::new()),
            };
            let room = Room::new(None);
            let agents = HashMap::from([(agent.clone(), (support, Leave { same, room }))]);
            let listed = vec![Listed {
                id: "one".to_owned(),
                title: "The garden".to_owned(),
                version: 1,
                bytes: 1,
                written_by: Writer::User,
                waiting: 0,
                after: After::default(),
            }];
            let given = Access { agents, listed }.of(&agent);
            let request = given.with(Render::default().request("model"));
            let access = (given.files, given.documents);
            assert_eq!(request.has_tools(), access != NOTHING);
            assert_eq!(request.has_tools(), given.leave.is_some());
            // The list is for those who can open what is in it.
            let told = format!("{request:?}").contains("garden");
            assert_eq!(told, given.documents != DocumentAccess::Off);
            access
        };
        let files = |access| (access, DocumentAccess::Off);
        let plan = |access| (FileAccess::Off, access);
        let (company, proxy) = (ProviderId::Anthropic, ProviderId::LiteLlm);
        for (provider, support, is_sure) in [
            (company, Support::Yes, true),
            (company, Support::Unknown, false),
            (proxy, Support::Yes, false),
            (proxy, Support::Unknown, false),
        ] {
            let (file, document) = match is_sure {
                true => (FileAccess::On, DocumentAccess::On),
                false => (FileAccess::IfGiven, DocumentAccess::IfGiven),
            };
            assert_eq!(of(ToolSet::files(), provider, support), files(file));
            assert_eq!(of(ToolSet::plan(), provider, support), plan(document));
            let both = of(ToolSet::files_and_plan(), provider, support);
            assert_eq!(both, (file, document));
        }
        for provider in [company, proxy] {
            for set in [ToolSet::files(), ToolSet::plan(), ToolSet::files_and_plan()] {
                assert_eq!(of(set, provider, Support::No), NOTHING);
            }
        }
        let none = Access::none().of(&agent);
        assert_eq!((none.files, none.documents), NOTHING);
    }
}
