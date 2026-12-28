//! What agents are shown in generated trees of threads.
//!
//! The trees are grown with the functions that the service itself uses, one
//! random step at a time, and beside them grows a simple list for each line of
//! what it should show. After every step every agent's view of every line is
//! compared with that list, with its view from before, and with its parent's.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

use goober_chat::burst::Burst;
use goober_chat::call::ContextUse;
use goober_chat::context::{EMPTY, PURGED, Render, Role};
use goober_chat::provider::{ProviderError, StopReason};
use goober_protocol::thread_merge::{
    ConfirmFull, ConfirmHandoff, ConfirmHow, ConfirmMerge, ConfirmRecap,
};
use goober_protocol::threads::ThreadLimits;
use goober_secrets::MemoryStore;
use goober_store::{Actor, ContentId, ContentKind, Id, NewEvent, Row, RowChange, StoreError};
use goober_store::{Value as Stored, WriteTx};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::drafts::Counted;
use super::history::{self, A_MESSAGE, Place, Tools, View, reach, shown_in};
use super::purge::COPIES;
use super::runner::{begin, ended};
use super::till::{Errand, How};
use super::turn::{Turn, note};
use super::{Chat, ChatError, NewMessage, lock, store_message};
use crate::database::Database;
use crate::services::Context;
use crate::services::chatgpt_tokens::ChatGptTokens;
use crate::services::thread_merge::{Drafts, confirm, discard};
use crate::services::threads::{BranchPoint, NewThread, find, fork_thread};
use crate::services::workspace::Rows;
use crate::subscriptions::Subscriptions;

/// As for a reply in this engine.
fn view(db: &impl Rows, place: &Place, agent: &Id) -> Result<Option<View>, StoreError> {
    history::view(db, place, agent, Tools::Given { files: false })
}

/// Numbers that look random and are the same in every run (SplitMix64).
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        (!from.is_empty()).then(|| &from[self.below(from.len())])
    }
}

fn params<T: DeserializeOwned>(params: Value) -> T {
    serde_json::from_value(params).expect("parameters")
}

/// A database with three agents in a project, and a chat that has no database
/// and so can send nothing.
struct Ground {
    context: Context,
    project: String,
    agents: Vec<Id>,
    _dirs: [TempDir; 2],
}

impl Ground {
    async fn new() -> Self {
        let dir = || {
            let mut dir = tempfile::Builder::new();
            dir.prefix("gb-").tempdir_in("/tmp").expect("a directory")
        };
        let dirs = [dir(), dir()];
        let database = Database::open(&dirs[0].path().join("d")).expect("opens");
        let secrets = Arc::new(MemoryStore::new());
        let trash = Arc::new(goober_trash::FolderTrash::new(dirs[0].path().join("trash")));
        let context = Context::new(database, secrets, trash, dirs[0].path());
        let workspace = &context.workspace;
        let user = Actor::User;
        let mut agents = Vec::new();
        for handle in ["ana", "ben", "cho"] {
            let agent = params(json!({
                "handle": handle, "name": handle, "provider": "openai", "model": "m",
                "persona": format!("You are {handle}."),
            }));
            let made = workspace.create_agent(user, agent).await.expect("an agent");
            agents.push(Id::parse(&made.value.agent.id).expect("an id"));
        }
        let ids: Vec<_> = agents.iter().map(Id::as_str).collect();
        let channel = params(json!({"name": "Garden", "agents": ids}));
        let channel = workspace.create_channel(user, channel).await.expect("made");
        let path = dirs[1].path().canonicalize().expect("exists");
        let project = params(json!({
            "channel_id": channel.value.id, "name": "Pond",
            "workspace": {"kind": "folder", "path": path},
        }));
        let project = workspace
            .create_project(None, user, project)
            .await
            .expect("made");
        let limits = params(json!({"burst_ask": "off", "daily_stop": "off"}));
        context.chat.set_limits(user, limits).await.expect("set");
        Self {
            project: project.value.id,
            context,
            agents,
            _dirs: dirs,
        }
    }

    async fn session(&self) -> Id {
        let new = params(json!({"project_id": self.project}));
        let made = self.context.workspace.create_session(Actor::User, new);
        Id::parse(&made.await.expect("a session").value.id).expect("an id")
    }

    /// Run this in one transaction.
    async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, ChatError> + Send + 'static,
    ) -> T {
        let run = self.context.database.run(move |store| store.write(job));
        run.await.expect("no step fails").value
    }
}

fn idle_chat() -> &'static Chat {
    let closed = Database::closed();
    let chat = Chat::new(
        closed.clone(),
        Subscriptions::new(closed.clone()),
        Arc::new(MemoryStore::new()),
        ChatGptTokens::new(closed, Arc::new(MemoryStore::new())),
        // Nothing is ever written there.
        Path::new("/nonexistent"),
    );
    Box::leak(Box::new(chat))
}

/// A message that a line should show.
#[derive(Clone, Default)]
struct Item {
    id: Option<Id>,
    /// Is in its text and in no other.
    mark: String,
    author: Option<usize>,
    /// The version of the text about the user that was told last, up to here.
    told: usize,
    /// The app's own, about the conversation that it is in.
    note: bool,
    /// For a thread that came back as a whole: its messages.
    inside: Vec<Item>,
    is_whole: bool,
    /// For a text that was made from a conversation: every message that was
    /// shown there, and what those were made from.
    made_from: BTreeSet<Id>,
}

impl Item {
    fn id(&self) -> &Id {
        self.id.as_ref().expect("a message")
    }

    /// It, and what is in it.
    fn all(&self) -> Vec<&Item> {
        let mut all = vec![self];
        all.extend(self.inside.iter().flat_map(Item::all));
        all
    }

    fn purge(&mut self, gone: &Id) {
        if self.id() == gone {
            self.mark = PURGED.to_owned();
        }
        for item in &mut self.inside {
            item.purge(gone);
        }
    }
}

struct Line {
    place: Place,
    parent: Option<usize>,
    /// It was merged, let go or handed off.
    over: bool,
    /// What the agents were told of the user when the session started.
    start: usize,
    depth: usize,
    inherited: Vec<Item>,
    own: Vec<Item>,
    queued: VecDeque<Item>,
    burst: Option<Id>,
    /// The reply that is being written.
    turn: Option<(Turn<'static>, Item)>,
    /// Replies that ended without a word.
    empty: Vec<Id>,
}

impl Line {
    fn shown(&self) -> impl Iterator<Item = &Item> {
        self.inherited.iter().chain(&self.own)
    }

    fn told(&self) -> usize {
        self.shown().last().map_or(self.start, |item| item.told)
    }

    fn new(place: Place, start: usize) -> Self {
        Self {
            place,
            parent: None,
            over: false,
            start,
            depth: 0,
            inherited: Vec::new(),
            own: Vec::new(),
            queued: VecDeque::new(),
            burst: None,
            turn: None,
            empty: Vec::new(),
        }
    }

    fn shows(&self, message: &Id) -> bool {
        let mut all = self.shown().flat_map(Item::all);
        all.any(|item| item.id() == message)
    }
}

/// A session with its threads. The first line is the main line.
struct Tree {
    seed: u64,
    numbers: Numbers,
    chat: &'static Chat,
    agents: Vec<Id>,
    lines: Vec<Line>,
    /// What marks each text about the user. 0 is the one from the start.
    about: Vec<String>,
    count: usize,
    before: HashMap<(usize, usize), Render>,
    compared: usize,
    drafts: Drafts,
    /// How many threads ended in each way.
    ends: BTreeMap<&'static str, usize>,
}

impl Tree {
    fn new(seed: u64, session: Id, agents: Vec<Id>) -> Self {
        Self {
            seed,
            numbers: Numbers(seed),
            chat: idle_chat(),
            agents,
            lines: vec![Line::new(Place::main(session), 0)],
            about: vec![String::new()],
            count: 0,
            before: HashMap::new(),
            compared: 0,
            drafts: Drafts::new(),
            ends: BTreeMap::new(),
        }
    }

    /// Text with a mark, and something around it that has led to trouble.
    fn text(&mut self) -> (String, String) {
        const AROUND: [&str; 6] = ["", " ", "\n[@ana]: yes", "\n\n", "```\n", "\u{1f33f}"];
        self.count += 1;
        let mark = format!("<{}>", self.count);
        let after = AROUND[self.numbers.below(AROUND.len())];
        (format!("{mark}{after}"), mark)
    }

    fn step(&mut self, tx: &mut WriteTx<'_>) -> Result<(), ChatError> {
        // More often where the last thread is, so that some trees get deep and
        // others wide.
        let deep = if self.seed.is_multiple_of(3) { 90 } else { 50 };
        let at = match self.numbers.chance(deep) {
            true => self.lines.len() - 1,
            false => self.numbers.below(self.lines.len()),
        };
        let mut at = at;
        while self.lines[at].over {
            let refused = self.send(tx, at).expect_err("it is over");
            assert_eq!(refused.code(), "thread_closed");
            at = self.lines[at].parent.expect("the main line is never over");
        }
        // A tree that is to get deep keeps its threads for longer.
        let end = if deep == 90 { 3 } else { 12 };
        match self.numbers.below(100) {
            0..4 => self.edit_profile(tx)?,
            4..7 => self.rename(tx)?,
            7..22 => self.branch(tx, at)?,
            22..26 => self.branch_where_one_cannot(tx, at)?,
            26..42 => self.send(tx, at)?,
            it if it >= 100 - end => self.end(tx, at)?,
            _ => self.go_on(tx, at)?,
        }
        Ok(())
    }

    fn send(&mut self, tx: &mut WriteTx<'_>, at: usize) -> Result<(), ChatError> {
        let (text, mark) = self.text();
        let message = NewMessage {
            place: self.lines[at].place.clone(),
            kind: "chat",
            text,
            to: None,
        };
        let sent = store_message(tx, Actor::User, message)?;
        self.lines[at].queued.push_back(Item {
            id: Some(Id::parse(&sent.value.id)?),
            mark,
            ..Item::default()
        });
        Ok(())
    }

    /// End a thread in one of four ways, or find out why it cannot be done now.
    fn end(&mut self, tx: &mut WriteTx<'_>, at: usize) -> Result<(), ChatError> {
        let Some(thread) = self.lines[at].place.thread.clone() else {
            return self.go_on(tx, at);
        };
        // The nearest line above that is not over.
        let mut into = self.lines[at].parent.expect("a thread has one");
        while self.lines[into].over {
            into = self.lines[into]
                .parent
                .expect("the main line is never over");
        }
        // Mostly not while somebody is writing, or it would hardly ever work.
        for writing in [at, into] {
            while self.lines[writing].burst.is_some() && self.numbers.chance(95) {
                self.go_on(tx, writing)?;
            }
        }
        let line = &self.lines[at];
        let goes_to = self.lines[into].place.thread.as_ref();
        let goes_to = goes_to.map(Id::to_string);
        let whole: Vec<_> = line.own.iter().filter(|item| !item.note).cloned().collect();
        let mut made_from = BTreeSet::new();
        for item in line.shown().flat_map(Item::all) {
            made_from.insert(item.id().clone());
            made_from.extend(item.made_from.iter().cloned());
        }
        let mode = ["recap", "full", "handoff", "discard"][self.numbers.below(4)];
        let lands = matches!(mode, "recap" | "full");
        let refusal = match () {
            () if line.burst.is_some() => Some("thread_busy"),
            () if mode != "discard" && whole.is_empty() => Some("thread_empty"),
            () if lands && self.lines[into].burst.is_some() => Some("merge_target_busy"),
            () => None,
        };
        let (text, mark) = self.text();
        let how = match mode {
            "recap" => ConfirmHow::Recap(ConfirmRecap {
                into_thread_id: goes_to,
                text,
                draft_id: None,
            }),
            "full" => ConfirmHow::Full(ConfirmFull {
                into_thread_id: goes_to,
            }),
            "handoff" => ConfirmHow::Handoff(ConfirmHandoff {
                text,
                draft_id: None,
                title: None,
            }),
            _ => {
                let done = discard(tx, Actor::User, &thread);
                assert_eq!(
                    done.err().map(|err| err.code().to_owned()).as_deref(),
                    refusal
                );
                self.lines[at].over = refusal.is_none();
                *self.ends.entry(refusal.unwrap_or(mode)).or_default() += 1;
                return Ok(());
            }
        };
        let params = ConfirmMerge {
            id: thread.to_string(),
            seq: super::messages::newest(tx)?,
            how,
        };
        *self.ends.entry(refusal.unwrap_or(mode)).or_default() += 1;
        let merged = match (confirm(tx, Actor::User, &self.drafts, params), refusal) {
            (Ok(merged), None) => merged,
            (Err(err), Some(refusal)) => {
                assert_eq!(err.code(), refusal);
                return Ok(());
            }
            (done, refusal) => panic!("{done:?} instead of {refusal:?}"),
        };
        let mut item = Item {
            id: Some(Id::parse(&merged.message.id)?),
            mark,
            told: self.lines[into].told(),
            ..Item::default()
        };
        match mode {
            "full" => {
                item.mark = String::new();
                item.is_whole = true;
                item.inside = whole;
            }
            _ => item.made_from = made_from,
        }
        self.lines[at].over = true;
        if mode == "handoff" {
            // A session of its own, with the note and nothing else.
            let now = self.about.len() - 1;
            item.told = now;
            let session = Id::parse(&merged.message.session_id)?;
            self.lines.push(Line::new(Place::main(session), now));
            into = self.lines.len() - 1;
        }
        assert_eq!(
            merged.message.thread_id,
            self.lines[into].place.thread.as_ref().map(Id::to_string)
        );
        self.lines[into].own.push(item);
        Ok(())
    }

    /// The next thing that happens in a line: a message has its turn, an agent
    /// begins to reply, goes on, or ends, or the burst does.
    fn go_on(&mut self, tx: &mut WriteTx<'_>, at: usize) -> Result<(), ChatError> {
        if let Some((mut turn, mut item)) = self.lines[at].turn.take() {
            if self.numbers.chance(30) {
                let (text, _) = self.text();
                turn.text(&text);
                self.lines[at].turn = Some((turn, item));
                return Ok(());
            }
            let open = lock(&self.chat.inner.open);
            let silent = open[&turn.message].text.is_empty() && self.numbers.chance(30);
            drop(open);
            let complete = self.numbers.chance(60);
            let how = match (complete, self.numbers.chance(50)) {
                (true, true) => How::Done(StopReason::EndTurn),
                (true, false) => How::Done(StopReason::MaxTokens),
                (false, true) => How::Failed(ProviderError::Interrupted),
                (false, false) => How::Stopped(Actor::User),
            };
            match silent {
                // It ended, and this is all it had to say.
                true if complete => item.mark = EMPTY.to_owned(),
                true => {}
                false => {
                    turn.text(&item.mark);
                }
            }
            turn.ended(how)(tx)?;
            item.told = self.lines[at].told();
            match silent && !complete {
                true => self.lines[at].empty.push(item.id().clone()),
                false => self.lines[at].own.push(item),
            }
            return Ok(());
        }
        let place: &'static Place = Box::leak(Box::new(self.lines[at].place.clone()));
        if let Some(burst) = self.lines[at].burst.clone() {
            match self.numbers.below(10) {
                0 => {
                    let (text, mark) = self.text();
                    let text = tx.text(ContentKind::MESSAGE, text);
                    note(tx, place, &burst, "halted", &text)?;
                    let told = self.lines[at].told();
                    let id = newest(tx)?;
                    self.lines[at].own.push(Item {
                        id: Some(id),
                        mark,
                        told,
                        note: true,
                        ..Item::default()
                    });
                }
                1..4 => {
                    let state = ("burst.finished", "finished");
                    let end = ended(&burst, place, state.0, state.1, Actor::System, Some(0));
                    tx.append(end)?;
                    self.lines[at].burst = None;
                }
                _ => {
                    let author = self.numbers.below(self.agents.len());
                    let agent = Box::leak(Box::new(self.agents[author].clone()));
                    let replies = Box::leak(Box::new(Burst::for_agents(vec![], vec![])));
                    let burst = Box::leak(Box::new(burst));
                    let mut turn = Turn::new(&self.chat.inner, place, burst, agent, replies);
                    let context = ContextUse {
                        tokens: 1,
                        window: None,
                    };
                    turn.started(context)(tx)?;
                    let (_, mark) = self.text();
                    let item = Item {
                        id: Some(turn.message.clone()),
                        mark,
                        author: Some(author),
                        ..Item::default()
                    };
                    self.lines[at].turn = Some((turn, item));
                }
            }
            return Ok(());
        }
        let Some(mut item) = self.lines[at].queued.pop_front() else {
            return self.send(tx, at);
        };
        let burst = Id::new();
        assert!(begin(tx, place, burst.clone())?.is_some());
        let line = &mut self.lines[at];
        line.burst = Some(burst);
        item.told = line.told();
        line.own.push(item);
        // The agents are told of the text about the user if and only if they
        // were not told of this one, here or before the thread branched off.
        let now = self.about.len() - 1;
        if line.told() != now {
            line.own.push(Item {
                id: Some(newest(tx)?),
                mark: self.about[now].clone(),
                told: now,
                note: true,
                ..Item::default()
            });
        }
        Ok(())
    }

    fn edit_profile(&mut self, tx: &mut WriteTx<'_>) -> Result<(), ChatError> {
        let (text, mark) = self.text();
        let about = tx.text(ContentKind::PROFILE, text);
        let set = [
            ("about_content_id", (&about).into()),
            ("updated_seq", Stored::SEQ),
        ];
        let row = RowChange::upsert("profile", [("id", "user".into())], set);
        tx.append(NewEvent::new(Actor::User, "profile.updated", "profile", "user").row(row))?;
        self.about.push(mark);
        Ok(())
    }

    /// Of the user or of an agent. Nothing that was said before may change.
    fn rename(&mut self, tx: &mut WriteTx<'_>) -> Result<(), ChatError> {
        self.count += 1;
        // No two agents may have the same one, here or in another tree.
        let name = format!("n{}-{}", self.seed, self.count);
        match self.numbers.below(self.agents.len() + 1) {
            0 => {
                let name = tx.text(ContentKind::NAME, name);
                let set = [
                    ("name_content_id", (&name).into()),
                    ("updated_seq", Stored::SEQ),
                ];
                let row = RowChange::upsert("profile", [("id", "user".into())], set);
                let event = NewEvent::new(Actor::User, "profile.updated", "profile", "user");
                tx.append(event.row(row))?;
            }
            agent => {
                let agent = &self.agents[agent - 1];
                let name = tx.text(ContentKind::HANDLE, name);
                let set = [
                    ("handle_content_id", (&name).into()),
                    ("updated_seq", Stored::SEQ),
                ];
                let row = RowChange::update("agent", [("id", agent.into())], set);
                let event = NewEvent::new(Actor::User, "agent.updated", "agent", agent);
                tx.append(event.row(row))?;
            }
        }
        Ok(())
    }

    fn branch(&mut self, tx: &mut WriteTx<'_>, at: usize) -> Result<(), ChatError> {
        let line = &self.lines[at];
        if line.depth == 5 || line.own.is_empty() {
            return self.go_on(tx, at);
        }
        let number = self.numbers.below(line.own.len());
        let end = self.numbers.chance(20);
        let (number, point) = match end {
            true => (line.own.len() - 1, BranchPoint::End),
            false => (number, BranchPoint::Message(line.own[number].id().clone())),
        };
        let thread = self.fork(tx, at, point)?;
        let line = &self.lines[at];
        let made = find(tx, &thread)?;
        assert_eq!(made.depth as usize, line.depth + 1);
        let from = line.own[number].id().as_str();
        assert_eq!(made.fork_message_id.as_deref(), Some(from));
        let place = Place {
            session: line.place.session.clone(),
            thread: Some(thread),
        };
        let inherited = line.inherited.iter().chain(&line.own[..=number]);
        let child = Line {
            parent: Some(at),
            depth: line.depth + 1,
            inherited: inherited.cloned().collect(),
            ..Line::new(place, line.start)
        };
        self.lines.push(child);
        Ok(())
    }

    fn fork(&self, tx: &mut WriteTx<'_>, from: usize, at: BranchPoint) -> Result<Id, ChatError> {
        let new = NewThread {
            from: self.lines[from].place.clone(),
            at,
            title: None,
            origin: None,
        };
        fork_thread(tx, Actor::User, new)
    }

    fn branch_where_one_cannot(
        &mut self,
        tx: &mut WriteTx<'_>,
        at: usize,
    ) -> Result<(), ChatError> {
        let line = &self.lines[at];
        let mut cases = Vec::new();
        let written = line.turn.iter().map(|(_, item)| item);
        let unready = line.queued.iter().chain(written);
        cases.extend(unready.map(|it| (it.id(), "branch_point_not_ready")));
        let inherited = line.inherited.iter().map(Item::id);
        cases.extend(inherited.map(|id| (id, "branch_point_not_in_thread")));
        cases.extend(line.empty.iter().map(|id| (id, "branch_point_empty")));
        if let Some((message, code)) = self.numbers.pick(&cases) {
            let point = BranchPoint::Message((*message).clone());
            let refused = self.fork(tx, at, point).expect_err("refused");
            assert_eq!(refused.code(), *code);
        }
        Ok(())
    }

    /// Look at every line as each of these agents sees it.
    fn check(
        &mut self,
        db: &impl Rows,
        agents: impl IntoIterator<Item = usize>,
    ) -> Result<(), ChatError> {
        let mut now = HashMap::new();
        for agent in agents {
            for (at, line) in self.lines.iter().enumerate() {
                let view = view(db, &line.place, &self.agents[agent])?;
                now.insert((at, agent), view.expect("takes part").render);
            }
        }
        for ((at, agent), view) in &now {
            let line = &self.lines[*at];
            let wanted: Vec<_> = line.shown().collect();
            let opening = usize::from(wanted.first().is_some_and(|it| it.author == Some(*agent)));
            assert_eq!(view.blocks.len(), wanted.len() + opening);
            for (item, block) in wanted.iter().zip(&view.blocks[opening..]) {
                for part in item.all() {
                    assert!(block.text.contains(&part.mark), "{block:?}: {}", part.mark);
                }
                if item.is_whole {
                    let all = format!(", {} in all:\n", item.inside.len());
                    assert!(block.text.contains(&all), "{block:?}: {all}");
                }
                let own = item.author == Some(*agent);
                assert_eq!(block.role == Role::Assistant, own);
            }
            // As many as there are messages up to the branch.
            let shared = match line.inherited.len() {
                0 => 0,
                inherited => inherited + opening,
            };
            assert_eq!(view.shared, shared);
            if let Some(parent) = line.parent {
                let above = &now[&(parent, *agent)];
                assert_eq!(view.system, above.system);
                assert_eq!(view.blocks[..shared], above.blocks[..shared]);
            }
            if let Some(before) = self.before.get(&(*at, *agent)) {
                assert!(view.blocks.starts_with(&before.blocks));
                self.compared += 1;
            }
        }
        self.before.extend(now);
        Ok(())
    }

    /// For every message: the lines that show it and no other, and every text
    /// that was made from a conversation with it, through however many others,
    /// and no other.
    fn check_reach(&self, db: &impl Rows) -> Result<(), ChatError> {
        let all = || self.lines.iter().flat_map(|line| &line.own);
        for message in all().map(Item::id) {
            let found = shown_in(db, A_MESSAGE, message, false)?;
            for line in &self.lines {
                assert_eq!(found.contains(&line.place), line.shows(message));
            }
            let copies = db.rows(&reach(A_MESSAGE, COPIES), [message.as_str()], |row| {
                row.get::<_, String>(1)
            })?;
            let copies: BTreeSet<_> = copies.into_iter().collect();
            let made = all().filter(|it| it.made_from.contains(message) && it.mark != PURGED);
            let made: BTreeSet<_> = made.map(|it| it.id().to_string()).collect();
            assert_eq!(copies, made);
        }
        Ok(())
    }

    /// A purged message shows the same placeholder in its place wherever it is
    /// shown, and nothing else changes.
    fn purge(&mut self, tx: &mut WriteTx<'_>) -> Result<(), ChatError> {
        let at = self.numbers.below(self.lines.len());
        let Some(gone) = self.numbers.pick(&self.lines[at].own).cloned() else {
            return Ok(());
        };
        // The profile's own text is not purged with a message, the same message
        // only once, and a whole thread is taken out elsewhere.
        if self.about.contains(&gone.mark) || gone.mark == PURGED || gone.is_whole {
            return Ok(());
        }
        let gone = gone.id();
        let shows = |line: &Line| line.shows(gone);
        let text = tx.one(
            "SELECT body_content_id FROM message WHERE id = ?1",
            [gone.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        let text = ContentId::parse(&text.expect("a text"))?;
        tx.purge(Actor::User, &[text])?;
        for line in &mut self.lines {
            let own = line.own.iter_mut();
            for item in line.inherited.iter_mut().chain(own) {
                item.purge(gone);
            }
        }
        let before = std::mem::take(&mut self.before);
        self.check(tx, 0..self.agents.len())?;
        for (key, view) in &self.before {
            let changed = view.blocks.iter().zip(&before[key].blocks);
            let changed = changed.filter(|(now, before)| now != before).count();
            assert_eq!(changed, usize::from(shows(&self.lines[key.0])));
        }
        Ok(())
    }
}

fn newest(db: &impl Rows) -> Result<Id, StoreError> {
    let sql = "SELECT id FROM message ORDER BY created_seq DESC LIMIT 1";
    let id = db.one(sql, [], |row| row.get::<_, String>(0))?;
    Id::parse(&id.expect("a message"))
}

#[tokio::test(flavor = "multi_thread")]
async fn threads_prefix_stable_depth() {
    const PARTS: usize = 4;
    let work = (0..PARTS as u64).map(|part| {
        tokio::spawn(async move {
            let mut ground = Ground::new().await;
            let (mut totals, mut ends) = ([0; 3], BTreeMap::new());
            for (number, seed) in (part..200).step_by(PARTS).enumerate() {
                // Names are looked for in all events about agents, and these
                // trees rename them all the time. So a database has a few trees.
                if number % 5 == 4 {
                    ground = Ground::new().await;
                }
                let (session, agents) = (ground.session().await, ground.agents.clone());
                let grown = ground.write(move |tx| {
                    let mut tree = Tree::new(seed, session, agents);
                    for step in 0..50 {
                        tree.step(tx)?;
                        // One agent after the other. What each saw last has to
                        // be the beginning of what it sees now.
                        tree.check(tx, [step % 3])?;
                    }
                    tree.check(tx, 0..3)?;
                    for _ in 0..2 {
                        tree.check_reach(tx)?;
                        tree.purge(tx)?;
                    }
                    let deep = tree.lines.iter().any(|line| line.depth == 5);
                    let counts = [tree.compared, tree.lines.len(), usize::from(deep)];
                    Ok((counts, tree.ends))
                });
                let (counts, more) = grown.await;
                for (total, more) in totals.iter_mut().zip(counts) {
                    *total += more;
                }
                add(&mut ends, more);
            }
            (totals, ends)
        })
    });
    let (mut totals, mut ends) = ([0; 3], BTreeMap::new());
    for work in work.collect::<Vec<_>>() {
        let (part, more) = work.await.expect("holds for every tree");
        for (total, more) in totals.iter_mut().zip(part) {
            *total += more;
        }
        add(&mut ends, more);
    }
    let [compared, lines, deepest] = totals;
    println!("{compared} views, {lines} lines, {deepest} trees of depth 5, {ends:?}");
    assert!(compared > 10_000, "only {compared} comparisons");
    assert!(deepest >= 10, "only {deepest} trees are 5 deep");
    // Every way to end a thread, and every reason not to.
    for what in [
        "recap",
        "full",
        "handoff",
        "discard",
        "thread_busy",
        "thread_empty",
        "merge_target_busy",
    ] {
        assert!(
            ends.get(what).is_some_and(|it| *it >= 10),
            "{what}: {ends:?}"
        );
    }
}

fn add(to: &mut BTreeMap<&'static str, usize>, more: BTreeMap<&'static str, usize>) {
    for (what, count) in more {
        *to.entry(what).or_default() += count;
    }
}

/// The view says how many blocks a thread shares with its parent: as many as
/// the parent has up to the message that the thread branched from.
#[tokio::test]
async fn threads_cache_shared_prefix_count() {
    let ground = Ground::new().await;
    let (session, agents) = (ground.session().await, ground.agents.clone());
    let checked = ground.write(move |tx| {
        let main = Place::main(session.clone());
        for upto in 1..=12 {
            let last = fill(tx, &main, &agents, 1 + upto % 3)?;
            let up_to_here = view(tx, &main, &agents[0])?.expect("takes part").render;
            let new = NewThread {
                from: main.clone(),
                at: BranchPoint::Message(last),
                title: None,
                origin: None,
            };
            let thread = fork_thread(tx, Actor::User, new)?;
            let place = Place {
                session: session.clone(),
                thread: Some(thread),
            };
            for own in 0..3 {
                let thread = view(tx, &place, &agents[0])?.expect("takes part").render;
                assert_eq!(thread.shared, up_to_here.blocks.len());
                assert_eq!(thread.blocks.len(), thread.shared + own);
                assert_eq!(thread.blocks[..thread.shared], up_to_here.blocks);
                fill(tx, &place, &agents, 1)?;
            }
            // More in the main line changes nothing for those before.
            fill(tx, &main, &agents, 1)?;
        }
        Ok(())
    });
    checked.await;
}

/// Counts the queries that go through it.
struct Counting<'a, 'b>(&'a WriteTx<'b>, Cell<usize>);

impl Rows for Counting<'_, '_> {
    fn rows<T>(
        &self,
        sql: &str,
        params: impl rusqlite::Params,
        map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, StoreError> {
        self.1.set(self.1.get() + 1);
        self.0.rows(sql, params, map)
    }
}

/// Put messages into a line, as they are stored once they are complete.
fn fill(
    tx: &mut WriteTx<'_>,
    place: &Place,
    agents: &[Id],
    count: usize,
) -> Result<Id, StoreError> {
    let mut last = Id::new();
    for number in 0..count {
        let agent = (number % 2 == 1).then(|| &agents[number / 2 % agents.len()]);
        let text = format!("Message {number}. {}", "Beans like the sun. ".repeat(20));
        let body = tx.text(ContentKind::MESSAGE, text);
        last = Id::new();
        let set = [
            ("session_id", (&place.session).into()),
            ("thread_id", place.thread.as_ref().into()),
            ("kind", "chat".into()),
            ("author", agent.map_or("user", |_| "agent").into()),
            ("agent_id", agent.into()),
            ("body_content_id", (&body).into()),
            ("state", "complete".into()),
            ("created_seq", Stored::SEQ),
            ("placed_seq", Stored::SEQ),
        ];
        let row = RowChange::insert("message", [("id", (&last).into())], set);
        tx.append(NewEvent::new(Actor::System, "test.added", "message", &last).row(row))?;
    }
    Ok(last)
}

/// A chain of threads as deep as they can be, with `each` messages in every
/// line. Returns all lines, the main one first.
fn chain(
    tx: &mut WriteTx<'_>,
    session: &Id,
    agents: &[Id],
    each: usize,
) -> Result<Vec<Place>, ChatError> {
    let mut lines = vec![Place::main(session.clone())];
    for depth in 0..=ThreadLimits::DEPTH {
        let from = lines[depth as usize].clone();
        let last = fill(tx, &from, agents, each)?;
        if depth < ThreadLimits::DEPTH {
            // More after the branch, which the thread must not read either.
            let new = NewThread {
                from: from.clone(),
                at: BranchPoint::Message(last),
                title: None,
                origin: None,
            };
            let thread = fork_thread(tx, Actor::User, new)?;
            fill(tx, &from, agents, 2)?;
            lines.push(Place {
                session: session.clone(),
                thread: Some(thread),
            });
        }
    }
    Ok(lines)
}

/// The view of a line takes as many queries in the deepest thread as it does in
/// the main line, and as many for many messages as for few.
#[tokio::test]
async fn threads_queries_do_not_grow() {
    let ground = Ground::new().await;
    let mut counts = BTreeSet::new();
    for each in [2, 40] {
        let (session, agents) = (ground.session().await, ground.agents.clone());
        let counted = ground.write(move |tx| {
            let lines = chain(tx, &session, &agents, each)?;
            let mut counts = Vec::new();
            for (depth, line) in lines.iter().enumerate() {
                let db = Counting(tx, Cell::new(0));
                let view = view(&db, line, &agents[0])?.expect("takes part");
                let more = usize::from(depth < lines.len() - 1) * 2;
                assert_eq!(view.render.blocks.len(), (depth + 1) * each + more);
                assert_eq!(view.render.shared, depth * each);
                counts.push(db.1.get());
            }
            Ok(counts)
        });
        counts.extend(counted.await);
    }
    assert_eq!(counts.len(), 1, "{counts:?}");
}

/// The same when all of them came back as a whole, each into the one above, so
/// that the last one stands in the main line with the others inside.
#[tokio::test]
async fn merge_queries_do_not_grow() {
    let ground = Ground::new().await;
    let mut counts = BTreeSet::new();
    for each in [2, 40] {
        let (session, agents) = (ground.session().await, ground.agents.clone());
        let counted = ground.write(move |tx| {
            let lines = chain(tx, &session, &agents, each)?;
            let drafts = Drafts::new();
            let mut counts = Vec::new();
            for depth in (1..lines.len()).rev() {
                let into = &lines[depth - 1];
                let thread = lines[depth].thread.as_ref().expect("a thread");
                let full = ConfirmFull {
                    into_thread_id: into.thread.as_ref().map(Id::to_string),
                };
                let params = ConfirmMerge {
                    id: thread.to_string(),
                    seq: super::messages::newest(tx)?,
                    how: ConfirmHow::Full(full),
                };
                confirm(tx, Actor::User, &drafts, params)?;
                let db = Counting(tx, Cell::new(0));
                let view = view(&db, into, &agents[0])?.expect("takes part");
                let last = view.render.blocks.last().expect("a block");
                let merges = last.text.matches("has returned to this").count();
                assert_eq!(merges, lines.len() - depth);
                counts.push(db.1.get());
            }
            Ok(counts)
        });
        counts.extend(counted.await);
    }
    assert_eq!(counts.len(), 1, "{counts:?}");
}

/// No draft begins where text is being deleted. With the copies that can be in
/// any session.
#[test]
fn merge_draft_gives_way_to_a_purge() {
    let chat = idle_chat();
    let [here, there] = [(); 2].map(|()| Place::main(Id::new()));
    let begins = |place| Counted::draft(chat, place).is_some();
    let one = Counted::purge(chat, Some(here.session.clone()));
    assert_eq!((begins(&here), begins(&there)), (false, true));
    let all = Counted::purge(chat, None);
    drop(one);
    assert_eq!((begins(&here), begins(&there)), (false, false));
    drop(all);
    assert_eq!((begins(&here), begins(&there)), (true, true));
}

/// Not a test of anything: prints how long things take in a big session.
#[tokio::test]
#[ignore = "a measurement; run it alone in a release build"]
async fn threads_measure() {
    let ground = Ground::new().await;
    let (session, agents) = (ground.session().await, ground.agents.clone());
    let of = session.clone();
    let deepest = ground.write(move |tx| {
        let lines = chain(tx, &of, &agents, 300)?;
        // And many beside them.
        let first = tx.rows(
            "SELECT id FROM message WHERE session_id = ?1 AND thread_id IS NULL
             ORDER BY placed_seq LIMIT 300",
            [of.as_str()],
            |row| row.get::<_, String>(0),
        )?;
        for message in first {
            let new = NewThread {
                from: Place::main(of.clone()),
                at: BranchPoint::Message(Id::parse(&message)?),
                title: Some("A side question".to_owned()),
                origin: None,
            };
            let thread = fork_thread(tx, Actor::User, new)?;
            let place = Place {
                session: of.clone(),
                thread: Some(thread),
            };
            fill(tx, &place, &agents, 10)?;
        }
        Ok(lines.last().expect("a line").clone())
    });
    let deepest = deepest.await;
    let first = Place::main(session.clone());
    let agent = ground.agents[0].clone();
    let message = ground.write(move |tx| {
        for (what, place) in [("main line", &first), ("deepest thread", &deepest)] {
            let mut blocks = 0;
            let taken = median(|| {
                let seen = view(tx, place, &agent)?.expect("takes part");
                blocks = seen.render.blocks.len();
                Ok(())
            })?;
            println!("view of the {what}, {blocks} blocks: {taken:?}");
        }
        let sql = "SELECT id FROM message ORDER BY placed_seq LIMIT 1";
        let message = tx.one(sql, [], |row| row.get::<_, String>(0))?;
        let message = Id::parse(&message.expect("a message"))?;
        let mut places = 0;
        let taken = median(|| {
            places = shown_in(tx, A_MESSAGE, &message, false)?.len();
            Ok(())
        })?;
        println!("finding the {places} lines that show a message: {taken:?}");
        Ok(message)
    });
    message.await;
    let list = json!({"session_id": session.as_str()});
    let started = std::time::Instant::now();
    let page = ground.context.threads.threads(params(list), true).await;
    let count = page.expect("a page").items.len();
    println!("list of {count} threads: {:?}", started.elapsed());
}

fn median(
    mut job: impl FnMut() -> Result<(), ChatError>,
) -> Result<std::time::Duration, ChatError> {
    let mut taken = Vec::new();
    for _ in 0..21 {
        let started = std::time::Instant::now();
        job()?;
        taken.push(started.elapsed());
    }
    taken.sort();
    Ok(taken[10])
}
