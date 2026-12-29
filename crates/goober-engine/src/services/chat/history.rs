//! A conversation as an agent is shown it.

use std::collections::HashSet;

use goober_chat::context::{Body, Entry, Render, Speaker, Viewer};
use goober_chat::mentions::Member;
use goober_chat::provider::{ProviderId, Usage};
use goober_chat::{AgentId, threads};
use goober_protocol::context_meter::LastReply;
use goober_protocol::workspace::StoredText;
use goober_store::{ContentId, Id, StoreError};

use super::merges::{self, Kinds};
use super::names::Names;
use super::reading::access::{Access, Given};
use super::{skills, told};
use crate::services::workspace::{Participant, Participants, Rows, participants};
use crate::services::{decisions, tasks};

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

    /// From the two columns that many tables have.
    pub(in crate::services) fn stored(
        session: &str,
        thread: Option<&str>,
    ) -> Result<Self, StoreError> {
        Ok(Self {
            session: Id::parse(session)?,
            thread: thread.map(Id::parse).transpose()?,
        })
    }
}

/// The messages, as `m`, that the conversation in thread `?2` of session `?1` is
/// made of, to be followed by more conditions. It is the only place that says
/// what a thread begins with: the line it branched from, up to the branch, and
/// the same for that line. However deep it is, this is one query.
///
/// A place is the number of an event. A thread was made after the message that
/// it branched from had its place, and before any of its own had one. So all of
/// it together is in reading order when it is in the order of places, with what
/// the thread inherited first.
const CONVERSATION: &str = "
    WITH RECURSIVE line (thread_id, up_to) AS (
      SELECT ?2, 9223372036854775807
      UNION ALL
      SELECT t.parent_thread_id, coalesce(fork.placed_seq, 0)
        FROM line JOIN thread AS t ON t.id = line.thread_id
          LEFT JOIN message AS fork ON fork.id = t.fork_message_id
    ),
    m AS (
      SELECT message.* FROM line CROSS JOIN message
        ON message.session_id = ?1 AND message.thread_id IS line.thread_id
          AND message.placed_seq <= line.up_to
    )";

/// Where a text went, as `reach`: [`CONVERSATION`] read the other way round, and
/// on through everything that came out of threads, also into other sessions.
/// `seed` says where it begins. A row is one of two things:
///
/// - `text`: a message that says it or may say it. With `copy` it is another
///   text, which was made from a conversation that showed the first one: a
///   recap, or a note in a new session. It may repeat any of that.
/// - `line`: a line that shows it, from the place `place` on. `own` is 1 when it
///   is in the line itself and 0 when it is in what the line begins with. 2 is
///   for a note of the app in the line itself, which never leaves it.
///
/// And these are the steps from one to the next:
///
/// 1. A message is shown in its line.
/// 2. What a line shows, the threads show that branched from it later.
/// 3. What is in a thread itself is shown where the thread came back as a whole.
///    What it begins with is not.
/// 4. Out of everything that a thread shows somebody may have made a recap or a
///    note.
///
/// Every step leads to something that came later, so it ends. A message that
/// waits for its turn is shown nowhere and nothing was made from it.
const REACH: &str = "
    WITH RECURSIVE reach (what, id, session_id, thread_id, place, own, copy) AS (
      {seed}
      UNION
      SELECT 'line', NULL, r.session_id, r.thread_id, r.place, r.own, r.copy
        FROM reach AS r WHERE r.what = 'text'
      UNION
      SELECT 'line', NULL, t.session_id, t.id, 0, 0, r.copy
        FROM reach AS r CROSS JOIN thread AS t
            ON t.session_id = r.session_id AND t.parent_thread_id IS r.thread_id
          LEFT JOIN message AS fork ON fork.id = t.fork_message_id
        WHERE r.what = 'line' AND (r.own = 0 OR fork.placed_seq >= r.place)
      UNION
      SELECT 'line', NULL, m.session_id, m.thread_id, m.placed_seq, 1, r.copy
        FROM reach AS r CROSS JOIN thread AS t ON t.id = r.thread_id
          CROSS JOIN message AS m ON m.source_thread_id = t.id
        WHERE r.what = 'line' AND r.own = 1 AND t.merge_mode = 'full' AND m.kind = 'merge'
      UNION
      SELECT 'text', m.id, m.session_id, m.thread_id, m.placed_seq, 1, 1
        FROM reach AS r CROSS JOIN thread AS t ON t.id = r.thread_id
          CROSS JOIN message AS m ON m.source_thread_id = t.id
        WHERE r.what = 'line' AND t.merge_mode IS NOT 'full' AND m.created_seq > r.place
    )";

/// A seed of [`REACH`]: message `?1`.
pub(super) const A_MESSAGE: &str = "
    SELECT 'text', id, session_id, thread_id, placed_seq, iif(note IS NULL, 1, 2), 0
      FROM message WHERE id = ?1 AND placed_seq IS NOT NULL";

/// Another: everything in session `?1`.
pub(super) const A_SESSION: &str = "
    SELECT 'line', NULL, ?1, NULL, 0, 1, 0
    UNION SELECT 'line', NULL, session_id, id, 0, 1, 0 FROM thread WHERE session_id = ?1";

/// A query on where a text went.
pub(super) fn reach(seed: &str, query: &str) -> String {
    REACH.replace("{seed}", seed) + query
}

/// The conversations that a message is shown in. With `copies` also those that
/// show a text that was made from it.
pub(super) fn shown_in(
    db: &impl Rows,
    seed: &str,
    id: &Id,
    copies: bool,
) -> Result<HashSet<Place>, StoreError> {
    let sql = reach(
        seed,
        " SELECT DISTINCT session_id, thread_id FROM reach WHERE what = 'line' AND copy <= ?2",
    );
    let lines = db.rows(&sql, (id.as_str(), copies), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let places = lines
        .iter()
        .map(|(session, thread)| Place::stored(session, thread.as_deref()));
    places.collect()
}

/// Whether anything that this conversation shows was said, finished or deleted
/// after the event `seq`. Something deleted elsewhere in the session counts too,
/// because it can be shown here as part of a thread that came back.
pub(in crate::services) fn changed_since(
    db: &impl Rows,
    place: &Place,
    seq: u64,
) -> Result<bool, StoreError> {
    let sql = format!(
        "{CONVERSATION}
         SELECT EXISTS (SELECT 1 FROM m WHERE m.placed_seq > ?3)
           OR EXISTS (SELECT 1 FROM events AS e WHERE e.seq > ?3 AND (
             (e.entity_type = 'message' AND e.entity_id IN (SELECT id FROM m))
             OR (e.kind = 'message.purged' AND e.payload ->> '$.data.session_id' = ?1)
             OR (e.kind = 'session.purged' AND e.entity_id = ?1)))"
    );
    let (session, thread) = of(place);
    let seq = i64::try_from(seq).unwrap_or(i64::MAX);
    let changed = db.one(&sql, (session, thread, seq), |row| row.get(0))?;
    Ok(changed.unwrap_or(true))
}

/// The event with which something of this session was deleted for good, the last one of
/// them. None when nothing was.
pub(in crate::services) fn last_deletion(
    db: &impl Rows,
    session: &Id,
) -> Result<Option<i64>, StoreError> {
    let last = db.one(
        "SELECT max(e.seq) FROM events AS e
         WHERE (e.entity_type = 'session' AND e.entity_id = ?1 AND e.kind = 'session.purged')
           OR (e.entity_type = 'message' AND e.kind = 'message.purged' AND e.entity_id IN
             (SELECT id FROM message WHERE session_id = ?1 AND purged = 1))",
        [session.as_str()],
        |row| row.get(0),
    )?;
    Ok(last.flatten())
}

/// Everything that a request to one agent needs.
pub(super) struct View {
    pub provider: ProviderId,
    pub model: String,
    pub render: Render,
    pub counts: Counts,
    /// The user sent a skill in here. Also when that was deleted since: what was
    /// written with it is still there.
    pub has_skill: bool,
    /// The ids of all messages in it, also of those in threads that came back.
    pub made_from: Vec<String>,
    /// None before the first one that the provider took on.
    pub last_reply: Option<LastReply>,
    pub recorded: Option<Recorded>,
    /// The tools that belong to what `render` says of them.
    pub given: Given,
}

/// The last time that an agent had a prompt counted by the provider and for the
/// model that it has now. None when something was deleted since, because then
/// the count is of a text that is no longer there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Recorded {
    /// When the reply to that prompt began.
    pub at: i64,
    pub tokens: u64,
    /// How many of the blocks were in that prompt.
    pub blocks: usize,
    /// What the agent is told before the conversation may have changed since.
    pub told_anew: bool,
}

/// How many messages are in a view, and how many were left out of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Of people and agents, and what came back from threads. One whose text was
    /// deleted does not count, and neither does a note of the app.
    pub messages: usize,
    pub left_out: usize,
}

/// The conversation as this agent is shown it now. See [`Conversation::view`].
pub(super) fn view(
    db: &impl Rows,
    place: &Place,
    agent: &Id,
    tools: Tools,
) -> Result<Option<View>, StoreError> {
    view_of(db, place, agent, tools, None)
}

/// The same with `only` the messages of these kinds. None is for all of them.
pub(super) fn view_of(
    db: &impl Rows,
    place: &Place,
    agent: &Id,
    tools: Tools,
    only: Option<&[&str]>,
) -> Result<Option<View>, StoreError> {
    let conversation = conversation_of(db, place, tools, only)?;
    Ok(conversation.and_then(|it| it.view(agent)))
}

/// Whether agents can be given tools for what they are asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tools {
    /// For a draft, and for a reply when others have used theirs often enough.
    /// That is one request for one text, and the agent is told that it has only
    /// the conversation.
    None,
    /// For a reply. `files` says whether the engine lets agents read files at all.
    Given { files: bool },
}

/// Everything that the views of its agents are made of, read once for all of
/// them.
pub(super) struct Conversation {
    all: Participants,
    names: Names,
    /// The event that began the session.
    started: i64,
    suggest_tasks: bool,
    raise_decisions: bool,
    access: Access,
    said: Said,
    replies: Vec<Reply>,
}

/// None when there is no such session.
pub(super) fn conversation(
    db: &impl Rows,
    place: &Place,
    tools: Tools,
) -> Result<Option<Conversation>, StoreError> {
    conversation_of(db, place, tools, None)
}

fn conversation_of(
    db: &impl Rows,
    place: &Place,
    tools: Tools,
    only: Option<&[&str]>,
) -> Result<Option<Conversation>, StoreError> {
    let Some(all) = participants(db, &place.session)? else {
        return Ok(None);
    };
    let names = names(db, &all)?;
    let started = db.one(
        "SELECT created_seq FROM session WHERE id = ?1",
        [place.session.as_str()],
        |row| row.get::<_, i64>(0),
    )?;
    Ok(Some(Conversation {
        suggest_tasks: tasks::is_on(db, &all.project)?,
        raise_decisions: decisions::is_on(db, &all.project)?,
        access: match tools {
            Tools::None => Access::none(),
            Tools::Given { files } => Access::read(db, &place.session, &all, files)?,
        },
        started: started.unwrap_or(0),
        said: said(db, place, &names, only)?,
        replies: replies(db, place)?,
        names,
        all,
    }))
}

impl Conversation {
    pub(super) fn agents(&self) -> impl Iterator<Item = &Id> {
        self.all.agents.iter().map(|agent| &agent.id)
    }
    /// As this agent is shown it now. None when it does not take part, is
    /// archived, or has a provider that this build does not know.
    pub(super) fn view(&self, agent: &Id) -> Option<View> {
        let mut here = self.all.agents.iter();
        let me = here.find(|it| it.id == *agent && !it.archived)?;
        let provider = ProviderId::from_name(&me.provider)?;
        let given = self.access.of(agent);
        let viewer = Viewer {
            id: AgentId::new(agent.as_str()),
            // Its name now. After a new one its own instructions change, once,
            // and nobody else's do.
            handle: self.names.agent(agent, i64::MAX),
            persona: text(me.persona.as_ref()),
            // With the text about them, as both were when the session started.
            user: self.names.user(self.started),
            about_user: text(self.all.profile.as_ref().map(|(_, text)| text)),
            files: given.files,
            documents: given.documents,
            suggest_tasks: self.suggest_tasks,
            raise_decisions: self.raise_decisions,
        };
        let render = threads::render(&viewer, &self.said.inherited, &self.said.own);
        // The line at the start that the agent has when it spoke first.
        let opening = render.blocks.len() - self.said.placed.len();
        let mut mine = self.replies.iter().filter(|it| it.agent == agent.as_str());
        let last = mine.clone().max_by_key(|reply| reply.placed);
        let counted = mine.find(|it| {
            it.tokens.is_some() && (&it.provider, &it.model) == (&me.provider, &me.model)
        });
        // Otherwise the provider has counted more than there is here.
        let is_whole = self.said.counts.left_out == 0;
        Some(View {
            provider,
            model: me.model.clone(),
            given,
            render,
            counts: self.said.counts,
            has_skill: self.said.has_skill,
            made_from: self.said.made_from.clone(),
            last_reply: last.map(|reply| LastReply {
                at: reply.at,
                counted: reply.tokens.is_some(),
            }),
            recorded: counted
                .filter(|it| !it.deleted_since && is_whole)
                .and_then(|reply| {
                    let before = self.said.placed.partition_point(|at| *at < reply.placed);
                    Some(Recorded {
                        at: reply.at,
                        tokens: reply.tokens?,
                        blocks: before + opening,
                        told_anew: reply.told_anew,
                    })
                }),
        })
    }
}

/// One reply for each agent, model and answer to whether the provider counted:
/// the last one there is.
struct Reply {
    agent: String,
    provider: String,
    model: String,
    placed: i64,
    at: i64,
    /// The length of its prompt, if the provider said that.
    tokens: Option<u64>,
    /// The agent, or the project that it is in, was changed after it.
    told_anew: bool,
    /// Something in the session was deleted after it, wherever that was.
    deleted_since: bool,
}

/// What the books say about the replies in a conversation. One that the provider
/// did not take on is not in them.
fn replies(db: &impl Rows, place: &Place) -> Result<Vec<Reply>, StoreError> {
    // With max() the other columns are those of the row that has it.
    let sql = format!(
        "{CONVERSATION},
         gone AS (
           SELECT coalesce(max(e.seq), 0) AS seq FROM events AS e
           WHERE (e.entity_type = 'session' AND e.entity_id = ?1 AND e.kind = 'session.purged')
             OR (e.entity_type = 'message' AND e.kind = 'message.purged' AND e.entity_id IN
               (SELECT id FROM message WHERE session_id = ?1 AND purged = 1))
         )
         SELECT m.agent_id, u.provider, u.model, max(m.placed_seq), e.ts,
           u.input_tokens, u.cache_read_tokens, u.cache_write_tokens,
           max(a.updated_seq, p.updated_seq) > m.created_seq, gone.seq > m.created_seq
         FROM m CROSS JOIN gone
           JOIN usage_event AS u ON u.message_id = m.id AND u.purpose = 'reply'
           JOIN events AS e ON e.seq = m.created_seq
           JOIN agent AS a ON a.id = m.agent_id
           JOIN session AS s ON s.id = m.session_id
           JOIN project AS p ON p.id = s.project_id
         WHERE m.author = 'agent' AND m.state <> 'streaming'
         GROUP BY m.agent_id, u.provider, u.model,
           u.input_tokens + u.cache_read_tokens + u.cache_write_tokens > 0"
    );
    db.rows(&sql, of(place), |row| {
        let number = |column| {
            let number = row.get::<_, Option<i64>>(column)?;
            Ok::<_, rusqlite::Error>(number.map(i64::unsigned_abs))
        };
        let usage = Usage {
            input_tokens: number(5)?,
            cache_read_tokens: number(6)?,
            cache_write_tokens: number(7)?,
            ..Usage::default()
        };
        Ok(Reply {
            agent: row.get(0)?,
            provider: row.get(1)?,
            model: row.get(2)?,
            placed: row.get(3)?,
            at: row.get(4)?,
            tokens: usage.prompt_tokens(),
            told_anew: row.get(8)?,
            deleted_since: row.get(9)?,
        })
    })
}

/// Text that was purged is as good as none here.
fn text(text: Option<&StoredText>) -> String {
    match text {
        Some(StoredText::Text(text)) => text.clone(),
        Some(StoredText::Purged) | None => String::new(),
    }
}

pub(super) fn names(db: &impl Rows, all: &Participants) -> Result<Names, StoreError> {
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

pub(in crate::services) fn can_reply(agent: &Participant) -> bool {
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
/// before their first word. And with `only` the messages of all other kinds, which
/// are counted.
fn said(
    db: &impl Rows,
    place: &Place,
    names: &Names,
    only: Option<&[&str]>,
) -> Result<Said, StoreError> {
    let sql = format!(
        "{CONVERSATION}
         SELECT m.author, m.agent_id, m.note, c.body, m.created_seq, m.thread_id IS ?2, m.id,
           m.kind, m.placed_seq, {skill}, {had_skill}
         FROM m LEFT JOIN content AS c ON c.id = m.body_content_id
         WHERE m.state <> 'streaming' AND m.body_content_id IS NOT NULL
         ORDER BY m.placed_seq, m.created_seq",
        skill = skills::TEXT,
        had_skill = skills::HAD_ONE
    );
    let mut rows = db.rows(&sql, of(place), |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, bool>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, i64>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, bool>(10)?,
        ))
    })?;
    let mut said = Said::default();
    let mut kinds = Kinds {
        only,
        left_out: 0,
        taken: Vec::new(),
    };
    rows.retain(|row| kinds.takes(&row.7, &row.6));
    let ids = rows.iter().filter(|row| merges::may_be_merge(&row.7));
    let ids: Vec<_> = ids.map(|row| row.6.clone()).collect();
    let mut came_back = merges::read(db, names, &ids, Some(&mut kinds))?;
    said.counts.left_out = kinds.left_out;
    said.made_from = kinds.taken;
    let ids = rows.iter().filter(|row| row.7 == told::KIND);
    let ids: Vec<_> = ids.map(|row| row.6.clone()).collect();
    let mut decided = told::read(db, &ids)?;
    for (author, agent, note, body, seq, own, id, kind, placed, skill, had_skill) in rows {
        said.placed.push(placed);
        said.has_skill |= had_skill;
        let is_said = author != "system" || merges::may_be_merge(&kind);
        said.counts.messages += usize::from(is_said && body.is_some());
        let body = body.map_or(Body::Purged, Body::Text);
        let came_back = came_back.remove(&id).map(|it| Entry::Merge(it.merge));
        let told = || decided.remove(&id).map(|it| Entry::Decision(it.decision));
        let entry = match (came_back.or_else(told), note.as_deref()) {
            (Some(entry), _) => entry,
            (None, Some("profile")) => Entry::ProfileEdit {
                user: names.user(seq),
                about: match body {
                    // Deleting the text about oneself means having none.
                    Body::Purged => Body::Text(String::new()),
                    body => body,
                },
            },
            (None, _) => {
                let speaker = speaker(names, &author, agent.as_deref(), seq)?;
                match (speaker, skill.and_then(|it| skills::kept(&it))) {
                    (Speaker::User(user), Some(skill)) => Entry::WithSkill { user, body, skill },
                    (speaker, _) => Entry::Message { speaker, body },
                }
            }
        };
        match own {
            true => said.own.push(entry),
            false => said.inherited.push(entry),
        }
    }
    Ok(said)
}

/// Who wrote a message, by the name they had at the event `seq`.
pub(super) fn speaker(
    names: &Names,
    author: &str,
    agent: Option<&str>,
    seq: i64,
) -> Result<Speaker, StoreError> {
    Ok(match (author, agent) {
        ("user", _) => Speaker::User(names.user(seq)),
        (_, Some(agent)) => {
            let agent = Id::parse(agent)?;
            Speaker::Agent {
                id: AgentId::new(agent.as_str()),
                handle: names.agent(&agent, seq),
            }
        }
        _ => Speaker::App,
    })
}

/// A conversation in reading order: what a thread began with, and what is its
/// own. The main line inherited nothing.
#[derive(Default)]
struct Said {
    inherited: Vec<Entry>,
    own: Vec<Entry>,
    /// The places of all of them.
    placed: Vec<i64>,
    counts: Counts,
    has_skill: bool,
    made_from: Vec<String>,
}

/// The parameters of [`CONVERSATION`].
fn of(place: &Place) -> (&str, Option<&str>) {
    (
        place.session.as_str(),
        place.thread.as_ref().map(Id::as_str),
    )
}

/// The agent that spoke last, whose cache of the conversation is the warmest.
pub(super) fn last_speaker(db: &impl Rows, place: &Place) -> Result<Option<Id>, StoreError> {
    let sql = format!(
        "{CONVERSATION}
         SELECT m.agent_id FROM m JOIN agent AS a ON a.id = m.agent_id
         WHERE m.state <> 'streaming' AND m.body_content_id IS NOT NULL AND a.archived = 0
         ORDER BY m.placed_seq DESC LIMIT 1"
    );
    let last = db.one(&sql, of(place), |row| row.get::<_, String>(0))?;
    last.map(|last| Id::parse(&last)).transpose()
}

/// The text about the user that the agents here go by: the last change they
/// were told of, or the one from the start. An empty text is none, and so is
/// one that was purged.
///
/// A thread goes by what was said before it branched off. What the agents were
/// told of later, they were told elsewhere.
fn profile_in_use(
    db: &impl Rows,
    place: &Place,
    all: &Participants,
) -> Result<Option<ContentId>, StoreError> {
    let sql = format!(
        "{CONVERSATION}
         SELECT m.body_content_id, c.body FROM m
           LEFT JOIN content AS c ON c.id = m.body_content_id
         WHERE m.note = 'profile'
         ORDER BY m.placed_seq DESC LIMIT 1"
    );
    let noted = db.one(&sql, of(place), |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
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
