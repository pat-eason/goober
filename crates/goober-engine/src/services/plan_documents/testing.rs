//! What the tests in this service share: chance that can be repeated, a slow
//! rule to compare with, and a database with a session in it.

use std::sync::Arc;

use goober_protocol::plan_documents::{CreatePlanDocument, GetPlanDocument};
use goober_secrets::MemoryStore;
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, WriteTx};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::change::{Change, Done, change, create};
use super::proposals::{leave, take};
use super::seen::seen;
use super::who::{Caller, HasRead, Who, WroteIn};
use super::{DocumentError, PlanDocuments};
use crate::database::Database;
use crate::services::Context;
use crate::services::chat::{NewMessage, Place, store_message};
use crate::services::search::Search;
use crate::services::workspace::Workspace;

/// The seed of a test. Another one each time, unless `GOOBER_TEST_SEED` names
/// one. A test that fails has it in its output.
pub(super) fn seed(test: &str) -> u64 {
    let given = std::env::var("GOOBER_TEST_SEED").ok();
    let seed = match given.as_deref().map(str::parse) {
        Some(seed) => seed.expect("GOOBER_TEST_SEED is a number"),
        None => {
            let mut bytes = [0; 8];
            getrandom::fill(&mut bytes).expect("the operating system provides randomness");
            u64::from_le_bytes(bytes)
        }
    };
    println!("{test}: GOOBER_TEST_SEED={seed}");
    seed
}

/// SplitMix64.
pub(super) struct Chance(pub u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut it = self.0;
        it = (it ^ (it >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        it = (it ^ (it >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        it ^ (it >> 31)
    }

    /// Less than `end`, which is not 0.
    pub(super) fn below(&mut self, end: usize) -> usize {
        usize::try_from(self.next() % end as u64).expect("fits")
    }

    pub(super) fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    pub(super) fn of<'a, T: ?Sized>(&mut self, these: &[&'a T]) -> &'a T {
        these[self.below(these.len())]
    }
}

/// The same rule as `Lines::after_save`, word for word and slow: it looks at all
/// pairs of lines each time.
pub(super) fn slow_save(old: &str, written: &[u32], new: &str, version: u32) -> Vec<u32> {
    fn split(text: &str) -> Vec<&str> {
        let lines = text.split_inclusive('\n');
        lines.map(|it| it.trim_end_matches('\n')).collect()
    }
    let (old, new) = (split(old), split(new));
    let once = |all: &[&str], line: &str| all.iter().filter(|it| **it == line).count() == 1;
    let mut both = Vec::new();
    for (was, a) in old.iter().enumerate() {
        for (is, b) in new.iter().enumerate() {
            if a == b && once(&old, a) && once(&new, a) {
                both.push((was, is));
            }
        }
    }
    // How long a part in order can be that ends here, and where it came from:
    // the last one that it can come from.
    let mut longest: Vec<(usize, Option<usize>)> = Vec::new();
    for at in 0..both.len() {
        let before = (0..at).filter(|it| both[*it].1 < both[at].1);
        let from = before.max_by_key(|it| (longest[*it].0, *it));
        longest.push((from.map_or(1, |it| longest[it].0 + 1), from));
    }
    let mut stays = Vec::new();
    let mut at = (0..both.len()).max_by_key(|it| (longest[*it].0, *it));
    while let Some(pair) = at {
        stays.insert(0, both[pair]);
        at = longest[pair].1;
    }
    let writer = |is: usize| {
        if let Some((was, _)) = stays.iter().find(|it| it.1 == is) {
            return written[*was];
        }
        let above = stays.iter().rfind(|it| it.1 < is);
        let below = stays.iter().find(|it| it.1 > is);
        let (was_from, is_from) = above.map_or((0, 0), |it| (it.0 + 1, it.1 + 1));
        let (was_to, is_to) = below.map_or((old.len(), new.len()), |it| *it);
        match old[was_from..was_to] == new[is_from..is_to] {
            true => written[was_from + is - is_from],
            false => version,
        }
    };
    (0..new.len()).map(writer).collect()
}

fn params<T: DeserializeOwned>(params: Value) -> T {
    serde_json::from_value(params).expect("parameters")
}

/// A database with an agent in a session, and nothing around it that runs.
pub(in crate::services) struct Desk {
    pub documents: PlanDocuments,
    /// As somebody else than the app has it.
    pub search: Search,
    pub database: Database,
    workspace: Workspace,
    pub project: Id,
    pub session: Id,
    pub agent: Id,
    /// Where the agent writes, unless a test says otherwise.
    pub message: Id,
    pairing: Id,
    _dirs: [TempDir; 2],
}

/// A connected tool that may change what is in every project.
fn pair(tx: &mut WriteTx<'_>) -> Result<Id, StoreError> {
    let id = Id::new();
    let name = tx.text(ContentKind::NAME, "Some editor");
    let row = [
        ("team_id", "TEAM".into()),
        ("signing_identifier", (&id).into()),
        ("name_content_id", (&name).into()),
        ("tier", "change".into()),
        ("project_scope", "all".into()),
        ("state", "active".into()),
        ("created_seq", goober_store::Value::SEQ),
    ];
    let row = RowChange::insert("mcp_pairing", [("id", (&id).into())], row);
    tx.append(NewEvent::new(Actor::User, "test.paired", "mcp_pairing", &id).row(row))?;
    Ok(id)
}

async fn begin_session(workspace: &Workspace, project: &Id) -> Id {
    let new = params(json!({ "project_id": project.as_str() }));
    let session = workspace.create_session(Actor::User, new).await;
    Id::parse(&session.expect("made").value.id).expect("an id")
}

impl Desk {
    pub(in crate::services) async fn new() -> Self {
        let dir = || {
            let mut dir = tempfile::Builder::new();
            dir.prefix("gb-").tempdir_in("/tmp").expect("a directory")
        };
        let dirs = [dir(), dir()];
        let database = Database::open(&dirs[0].path().join("d")).expect("opens");
        let trash = Arc::new(goober_trash::FolderTrash::new(dirs[0].path().join("trash")));
        let secrets = Arc::new(MemoryStore::new());
        let context = Context::new(database, secrets, trash, dirs[0].path());
        let (workspace, user) = (&context.workspace, Actor::User);
        let agent = params(json!({
            "handle": "ana", "name": "Ana", "provider": "openai", "model": "m",
        }));
        let agent = workspace.create_agent(user, agent).await.expect("an agent");
        let agent = agent.value.agent.id;
        let channel = params(json!({"name": "Garden", "agents": [agent]}));
        let channel = workspace.create_channel(user, channel).await.expect("made");
        let path = dirs[1].path().canonicalize().expect("exists");
        let project = params(json!({
            "channel_id": channel.value.id, "name": "Pond",
            "workspace": {"kind": "folder", "path": path},
        }));
        let project = workspace.create_project(None, user, project).await;
        let project = project.expect("made");
        let project = Id::parse(&project.value.id).expect("an id");
        let session = begin_session(workspace, &project).await;
        let limits = params(json!({"burst_ask": "off", "daily_stop": "off"}));
        context.chat.set_limits(user, limits).await.expect("set");
        let message = NewMessage {
            place: Place::main(session.clone()),
            kind: "chat",
            text: "Hello.".to_owned(),
            to: None,
        };
        let stored = context.database.run(move |store| {
            store.write(move |tx| store_message(tx, Actor::User, message).map(|it| it.value.id))
        });
        let message = stored.await.expect("stored").value;
        let paired = context.database.run(|store| store.write(pair)).await;
        Self {
            documents: context.plan_documents.clone(),
            search: context.search.clone(),
            database: context.database.clone(),
            workspace: context.workspace.clone(),
            pairing: paired.expect("paired").value,
            project,
            session,
            agent: Id::parse(&agent).expect("an id"),
            message: Id::parse(&message).expect("an id"),
            _dirs: dirs,
        }
    }

    /// An agent that is not in the session, and can be named as if it were.
    pub(in crate::services) async fn another_agent(&self, handle: &str) -> Id {
        let agent = params(json!({
            "handle": handle, "name": handle, "provider": "openai", "model": "m",
        }));
        let agent = self.workspace.create_agent(Actor::User, agent).await;
        Id::parse(&agent.expect("an agent").value.agent.id).expect("an id")
    }

    /// Of the same project.
    pub(in crate::services) async fn another_session(&self) -> Id {
        begin_session(&self.workspace, &self.project).await
    }

    pub(super) fn agent(&self) -> Caller {
        self.agent_in(WroteIn::Message(self.message.clone()))
    }

    pub(super) fn agent_in(&self, wrote_in: WroteIn) -> Caller {
        Caller::Agent {
            agent: self.agent.clone(),
            session: self.session.clone(),
            wrote_in,
            has_read: HasRead::default(),
        }
    }

    /// What this agent said in a burst: the burst, and its message.
    pub(super) async fn reply(&self) -> (Id, Id) {
        let (session, agent) = (self.session.clone(), self.agent.clone());
        self.write(move |tx| {
            let (burst, message) = (Id::new(), Id::new());
            let event = |of: &'static str, id: &Id| NewEvent::new(Actor::User, "test.said", of, id);
            let row = [
                ("session_id", (&session).into()),
                ("state", "finished".into()),
                ("created_seq", goober_store::Value::SEQ),
                ("ended_seq", goober_store::Value::SEQ),
            ];
            let row = RowChange::insert("burst", [("id", (&burst).into())], row);
            tx.append(event("burst", &burst).row(row))?;
            let text = tx.text(ContentKind::MESSAGE, "Done.");
            let row = [
                ("session_id", (&session).into()),
                ("burst_id", (&burst).into()),
                ("kind", "chat".into()),
                ("author", "agent".into()),
                ("agent_id", (&agent).into()),
                ("body_content_id", (&text).into()),
                ("state", "complete".into()),
                ("created_seq", goober_store::Value::SEQ),
                ("placed_seq", goober_store::Value::SEQ),
            ];
            let row = RowChange::insert("message", [("id", (&message).into())], row);
            tx.append(event("message", &message).row(row))?;
            Ok((burst, message))
        })
        .await
        .expect("says it")
    }

    pub(in crate::services) fn assistant() -> Caller {
        Caller::Assistant {
            wrote_in: None,
            has_read: HasRead::default(),
        }
    }

    pub(in crate::services) fn outside(&self) -> Caller {
        Caller::Outside {
            pairing: self.pairing.clone(),
            from_own_terminal: false,
        }
    }

    /// A document that this agent began.
    pub(super) async fn begin(&self, text: &str) -> Id {
        self.begin_as(self.agent(), text).await
    }

    pub(in crate::services) async fn begin_as(&self, who: Caller, text: &str) -> Id {
        let new = CreatePlanDocument {
            session_id: self.session.to_string(),
            title: "The plan".to_owned(),
            text: text.to_owned(),
        };
        let made = self.documents.create_for(who, new).await;
        Id::parse(&made.expect("begins").document.value.id).expect("an id")
    }

    /// The user begins one in the session, with the title to the letter.
    pub(in crate::services) async fn user_creates(&self, title: &str, text: &str) -> Id {
        let (session, title, text) = (self.session.clone(), title.to_owned(), text.to_owned());
        self.write(move |tx| create(tx, &Who::user_in_a_test(), session.as_str(), title, text))
            .await
            .expect("begins")
    }

    /// The user saves the whole text, on top of what there is.
    pub(in crate::services) async fn user_saves(&self, id: &Id, text: &str) {
        let (base, text) = (self.version(id).await, text.to_owned());
        let done = self.as_user(id, Change::Text { base, text }).await;
        assert_eq!(done.expect("saves"), Done::Changed);
    }

    /// The user says that they have read this version.
    pub(in crate::services) async fn user_has_read(&self, id: &Id, version: u32) {
        let id = id.clone();
        self.write(move |tx| seen(tx, &Who::user_in_a_test(), &id, version, true))
            .await
            .expect("says so");
    }

    /// The user takes the one change that waits.
    pub(in crate::services) async fn user_takes(&self, id: &Id) {
        let of = GetPlanDocument {
            id: id.to_string(),
            version: None,
        };
        let is = self.documents.get(of).await.expect("reads").value;
        assert_eq!(is.proposals.len(), 1);
        let done = self.take(&is.proposals[0].id).await;
        assert_eq!(done.expect("takes"), Done::Changed);
    }

    pub(super) async fn version(&self, id: &Id) -> u32 {
        let of = GetPlanDocument {
            id: id.to_string(),
            version: None,
        };
        let is = self.documents.get(of).await.expect("reads");
        is.value.document.version
    }

    /// Change it as the user, with what the app's methods come down to.
    pub(super) async fn as_user(&self, id: &Id, new: Change) -> Result<Done, DocumentError> {
        let id = id.clone();
        self.write(move |tx| change(tx, &Who::user_in_a_test(), &id, new))
            .await
    }

    /// The user takes a proposal.
    pub(super) async fn take(&self, proposal: &str) -> Result<Done, DocumentError> {
        let proposal = proposal.to_owned();
        self.write(move |tx| Ok(take(tx, &Who::user_in_a_test(), &proposal)?.1))
            .await
    }

    pub(super) async fn leave(&self, proposal: &str) -> Result<Id, DocumentError> {
        let proposal = proposal.to_owned();
        self.write(move |tx| leave(tx, &Who::user_in_a_test(), &proposal))
            .await
    }

    pub(super) async fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<T, DocumentError> + Send + 'static,
    ) -> Result<T, DocumentError> {
        self.documents.write(job).await
    }
}
