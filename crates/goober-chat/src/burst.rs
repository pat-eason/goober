//! Who speaks next.
//!
//! A burst is one human message and the replies it leads to. The agents the
//! message mentions reply in order, or the lead agent when it mentions none.
//! An agent can mention others in its reply, and they reply after everyone who
//! was already waiting. Two limits keep agents from talking on forever.

use std::collections::{BTreeMap, VecDeque};

use crate::mentions::{Member, mentions};
use crate::names::{AgentId, Handle};

/// Replies that agents can ask other agents for in one burst.
pub const MAX_HOPS: u32 = 4;
/// Replies of one agent in one burst.
pub const MAX_TURNS: u32 = 2;

/// The limit that kept an agent from replying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Halt {
    /// [`MAX_HOPS`] was reached.
    Hops,
    /// [`MAX_TURNS`] was reached for the agent.
    Turns,
}

/// A mention that did not lead to a reply. Post it into the conversation, so
/// that the user and the agents see why nobody answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halted {
    pub why: Halt,
    /// Who would have replied.
    pub agent: AgentId,
    /// The text of the message to post, from the app.
    pub notice: String,
}

/// The replies that are still due after one human message.
#[derive(Debug)]
pub struct Burst {
    members: Vec<Member>,
    waiting: VecDeque<AgentId>,
    turns: BTreeMap<AgentId, u32>,
    hops: u32,
    halted: Vec<(Halt, AgentId)>,
}

impl Burst {
    /// `members` are the agents of the conversation. The lead agent need not be
    /// mentioned to reply.
    pub fn new(message: &str, members: Vec<Member>, lead: &AgentId) -> Self {
        let mut waiting = mentions(message, &members);
        if waiting.is_empty() {
            waiting.push(lead.clone());
        }
        Self::for_agents(waiting, members)
    }

    /// For a message whose recipients were chosen and not written into it.
    pub fn for_agents(agents: Vec<AgentId>, members: Vec<Member>) -> Self {
        Self {
            members,
            waiting: agents.into(),
            turns: BTreeMap::new(),
            hops: 0,
            halted: Vec::new(),
        }
    }

    /// Who replies now. None when the burst is over. Counts as that agent's
    /// turn, also if the reply then fails.
    pub fn next_turn(&mut self) -> Option<AgentId> {
        let agent = self.waiting.pop_front()?;
        *self.turns.entry(agent.clone()).or_default() += 1;
        Some(agent)
    }

    /// Takes in a finished reply. The agents it mentions will reply too, unless
    /// a limit says no. Each limit is reported once per agent.
    ///
    /// Mentioning an agent that is already waiting adds nothing, because it
    /// will see this reply before it speaks.
    pub fn replied(&mut self, agent: &AgentId, text: &str) -> Vec<Halted> {
        let mut halted = Vec::new();
        for next in mentions(text, &self.members) {
            if next == *agent || self.waiting.contains(&next) {
                continue;
            }
            let why = if self.turns.get(&next).is_some_and(|n| *n >= MAX_TURNS) {
                Halt::Turns
            } else if self.hops >= MAX_HOPS {
                Halt::Hops
            } else {
                self.hops += 1;
                self.waiting.push_back(next);
                continue;
            };
            if !self.halted.contains(&(why, next.clone())) {
                self.halted.push((why, next.clone()));
                halted.push(Halted {
                    why,
                    notice: notice(why, self.handle(&next)),
                    agent: next,
                });
            }
        }
        halted
    }

    /// How many replies agents have asked each other for.
    pub fn hops(&self) -> u32 {
        self.hops
    }

    fn handle(&self, id: &AgentId) -> &str {
        self.members
            .iter()
            .find(|m| m.id == *id)
            .map_or("", |m| Handle::as_str(&m.handle))
    }
}

fn notice(why: Halt, handle: &str) -> String {
    match why {
        Halt::Hops => format!(
            "{handle} did not reply. Agents can ask each other for {MAX_HOPS} replies \
             per message from the user."
        ),
        Halt::Turns => format!(
            "{handle} did not reply again. An agent can reply {MAX_TURNS} times \
             per message from the user."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abilities::{DocumentAccess, FileAccess};
    use crate::context::{Entry, Speaker, Viewer, render};
    use crate::provider::{ChatProvider, Chunk, FakeProvider};

    fn id(handle: &str) -> AgentId {
        AgentId::new(format!("id-{handle}"))
    }

    fn members(handles: &[&str]) -> Vec<Member> {
        handles
            .iter()
            .map(|handle| Member {
                id: id(handle),
                handle: Handle::new(handle).expect("valid"),
            })
            .collect()
    }

    /// Runs a burst in which every agent always says the same. Returns the
    /// order of the replies, the limits hit, and the conversation.
    async fn talk(message: &str, replies: &[(&str, &str)]) -> (Vec<String>, Vec<Halt>, Vec<Entry>) {
        let members = members(&replies.iter().map(|(h, _)| *h).collect::<Vec<_>>());
        let mut burst = Burst::new(message, members.clone(), &id(replies[0].0));
        let mut entries = vec![Entry::message(
            Speaker::User(Handle::new("pat").expect("valid")),
            message,
        )];
        let (mut order, mut halts) = (Vec::new(), Vec::new());
        while let Some(agent) = burst.next_turn() {
            let member = members.iter().find(|m| m.id == agent).expect("a member");
            let said = replies
                .iter()
                .find(|(h, _)| member.handle.is(h))
                .expect("a script")
                .1;
            let provider = FakeProvider::new();
            provider.reply(said);
            let viewer = Viewer {
                id: agent.clone(),
                handle: member.handle.clone(),
                persona: "Helps.".to_owned(),
                user: Handle::new("pat").expect("valid"),
                about_user: String::new(),
                files: FileAccess::Off,
                documents: DocumentAccess::Off,
                suggest_tasks: false,
                raise_decisions: false,
            };
            let request = render(&viewer, &entries).request("model");
            let key = goober_secrets::Secret::new("unused".to_owned());
            let mut stream = provider.stream(&request, &key).await.expect("streams");
            let mut text = String::new();
            while let Some(chunk) = stream.next().await {
                if let Chunk::Text(part) = chunk {
                    text.push_str(&part);
                }
            }
            order.push(member.handle.as_str().to_owned());
            entries.push(Entry::message(
                Speaker::Agent {
                    id: agent.clone(),
                    handle: member.handle.clone(),
                },
                &text,
            ));
            for halted in burst.replied(&agent, &text) {
                halts.push(halted.why);
                entries.push(Entry::message(Speaker::App, halted.notice));
            }
        }
        (order, halts, entries)
    }

    fn app_messages(entries: &[Entry]) -> usize {
        entries
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Entry::Message {
                        speaker: Speaker::App,
                        ..
                    }
                )
            })
            .count()
    }

    #[tokio::test]
    async fn burst_limits() {
        // Two agents that always ask each other: the turns end it.
        let (order, halts, entries) = talk("@a go", &[("a", "@b?"), ("b", "@a?")]).await;
        assert_eq!(order, ["a", "b", "a", "b"]);
        assert_eq!(halts, [Halt::Turns]);
        assert_eq!(app_messages(&entries), 1);

        // Enough agents that the turns do not matter: the hops end it.
        let (order, halts, entries) = talk(
            "@a go",
            &[
                ("a", "@b?"),
                ("b", "@c?"),
                ("c", "@d?"),
                ("d", "@e?"),
                ("e", "@f?"),
                ("f", "never asked"),
            ],
        )
        .await;
        assert_eq!(order, ["a", "b", "c", "d", "e"]);
        assert_eq!(halts, [Halt::Hops]);
        assert_eq!(app_messages(&entries), 1);
    }

    #[tokio::test]
    async fn burst_order() {
        // No mention: the lead. Order of mentions otherwise.
        let quiet = [("a", "ok"), ("b", "ok"), ("c", "ok")];
        assert_eq!(talk("hello", &quiet).await.0, ["a"]);
        assert_eq!(talk("@c @b", &quiet).await.0, ["c", "b"]);
        // A direct mention is no hop, however many there are, and an agent that
        // is waiting already is not asked twice.
        let (order, halts, _) =
            talk("@a @b @c", &[("a", "@b @c?"), ("b", "@c?"), ("c", "ok")]).await;
        assert_eq!(order, ["a", "b", "c"]);
        assert_eq!(halts, []);
        // Mentioning oneself leads to nothing.
        assert_eq!(talk("@a", &[("a", "I, @a, agree")]).await.0, ["a"]);
    }

    #[test]
    fn burst_notices_do_not_mention_anyone() {
        for why in [Halt::Hops, Halt::Turns] {
            assert!(mentions(&notice(why, "kim"), &members(&["kim"])).is_empty());
        }
    }
}
