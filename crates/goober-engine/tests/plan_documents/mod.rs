//! What the tests of the plan documents share: the user in the app, and those who
//! are not the user.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::process::Command;

use goober_engine::plan_documents::{Caller, HasRead, Outcome, Written, WroteIn};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::ErrorBody;
use goober_protocol::plan_documents::{
    CreatePlanDocument, EditPlanDocument, GetPlanDocument, ListPlanDocuments, MovePlanDocument,
    PlanDocumentEdit, PlanDocumentHistory,
};
use goober_protocol::workspace::ById;
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value as V};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::chat::{self, Room, Talk};
use crate::common::{Engine, play_the_engine, temp_dir};
use crate::delivery::Follower;
use crate::workspace::{App, folders, id};

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        chat::add_methods(context, registry);
        add_methods(context, registry);
    });
}

pub fn start() -> Engine {
    start_with_log(temp_dir(), "debug")
}

/// One that writes down as much as `log` says.
pub fn start_with_log(dir: TempDir, log: &str) -> Engine {
    let mut command = Command::new(std::env::current_exe().expect("this binary"));
    command.env("GOOBER_LOG", log);
    Engine::played_by("plan_documents::engine_process", dir, command)
}

/// End the engine like a crash does, and start another on the same data.
pub fn crash_and_restart(engine: Engine) -> Engine {
    engine.signal(nix::sys::signal::Signal::SIGKILL);
    let (_, dir) = engine.wait();
    start_with_log(dir, "debug")
}

/// Whoever is not the user, as a test names them. See [`agent`], [`assistant`]
/// and [`outside`].
#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
enum By {
    Agent {
        agent: String,
        session: String,
        message: Option<String>,
        burst: Option<String>,
        files: bool,
        web: bool,
    },
    Assistant {
        message: Option<String>,
        files: bool,
        web: bool,
    },
    Outside {
        pairing: String,
        from_own_terminal: bool,
    },
}

fn has_read(files: bool, web: bool) -> HasRead {
    HasRead {
        files,
        web,
        ..HasRead::default()
    }
}

impl By {
    fn caller(self) -> Caller {
        let parse = |id: String| Id::parse(&id).expect("an id");
        match self {
            Self::Agent {
                agent,
                session,
                message,
                burst,
                files,
                web,
            } => Caller::Agent {
                agent: parse(agent),
                session: parse(session),
                wrote_in: match (message, burst) {
                    (Some(message), _) => WroteIn::Message(parse(message)),
                    (None, burst) => WroteIn::Burst(parse(burst.expect("one of the two"))),
                },
                has_read: has_read(files, web),
            },
            Self::Assistant {
                message,
                files,
                web,
            } => Caller::Assistant {
                wrote_in: message.map(|it| WroteIn::Message(parse(it))),
                has_read: has_read(files, web),
            },
            Self::Outside {
                pairing,
                from_own_terminal,
            } => Caller::Outside {
                pairing: parse(pairing),
                from_own_terminal,
            },
        }
    }
}

/// An agent of this room that writes in this message.
pub fn agent(agent: &str, session: &str, message: &str) -> Value {
    json!({"agent": {
        "agent": agent, "session": session, "message": message, "files": false, "web": false,
    }})
}

pub fn assistant() -> Value {
    json!({"assistant": {"files": false, "web": false}})
}

pub fn outside(pairing: &str) -> Value {
    json!({"outside": {"pairing": pairing, "from_own_terminal": false}})
}

/// The same after they have read a file of the project or a page of the web.
pub fn having_read(who: &Value, what: &str) -> Value {
    let mut who = who.clone();
    let fields = who.as_object_mut().expect("somebody").values_mut();
    for it in fields {
        it[what] = json!(true);
    }
    who
}

#[derive(Deserialize)]
struct Create {
    by: By,
    session: String,
    title: String,
    text: String,
}

#[derive(Deserialize)]
struct Put {
    by: By,
    id: String,
}

#[derive(Deserialize)]
struct Edit {
    by: By,
    id: String,
    base_version: u32,
    edits: Vec<PlanDocumentEdit>,
}

#[derive(Deserialize)]
struct Get {
    by: By,
    id: String,
    version: Option<u32>,
}

#[derive(Deserialize)]
struct ListFor {
    by: By,
    list: ListPlanDocuments,
}

#[derive(Deserialize)]
struct Move {
    by: By,
    to: MovePlanDocument,
}

/// What whoever wrote something is told.
fn told(written: Written) -> Value {
    let (outcome, proposal, instead) = match written.outcome {
        Outcome::Applied => ("applied", None, false),
        Outcome::Unchanged => ("unchanged", None, false),
        Outcome::Waits {
            proposal_id,
            instead_of_another,
        } => ("waits", Some(proposal_id), instead_of_another),
    };
    json!({
        "value": written.document.value, "outcome": outcome, "proposal": proposal,
        "instead": instead, "keys_left_out": written.keys_left_out,
    })
}

#[derive(Deserialize)]
struct Pair {
    tier: String,
    /// None for all of them.
    projects: Option<Vec<String>>,
}

fn add_methods(context: &Context, registry: &mut Registry) {
    let documents = context.plan_documents.clone();
    registry.method("test.docs_create", move |_: AppOrigin, it: Create| {
        let documents = documents.clone();
        async move {
            let new = CreatePlanDocument {
                session_id: it.session,
                title: it.title,
                text: it.text,
            };
            let made = documents.create_for(it.by.caller(), new).await;
            made.map(told).map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_edit", move |_: AppOrigin, it: Edit| {
        let documents = documents.clone();
        async move {
            let edit = EditPlanDocument {
                id: it.id,
                base_version: it.base_version,
                edits: it.edits,
            };
            let done = documents.edit_for(it.by.caller(), edit).await;
            done.map(told).map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_get", move |_: AppOrigin, it: Get| {
        let documents = documents.clone();
        async move {
            let (id, version) = (it.id, it.version);
            let of = GetPlanDocument { id, version };
            let got = documents.get_for(it.by.caller(), of).await;
            got.map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_history", move |_: AppOrigin, it: Put| {
        let documents = documents.clone();
        async move {
            let (after, limit) = (None, None);
            let of = PlanDocumentHistory {
                id: it.id,
                after,
                limit,
            };
            let page = documents.history_for(it.by.caller(), of).await;
            page.map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_list", move |_: AppOrigin, it: ListFor| {
        let documents = documents.clone();
        async move {
            let page = documents.list_for(it.by.caller(), it.list).await;
            page.map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_archive", move |_: AppOrigin, it: Put| {
        let documents = documents.clone();
        async move {
            let put = documents.archive_for(it.by.caller(), it.id).await;
            put.map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_unarchive", move |_: AppOrigin, it: Put| {
        let documents = documents.clone();
        async move {
            let put = documents.unarchive_for(it.by.caller(), it.id).await;
            put.map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_changes", move |_: AppOrigin, it: Put| {
        let documents = documents.clone();
        async move {
            let changes = documents.changes_for(it.by.caller(), ById { id: it.id });
            changes.await.map_err(ErrorBody::from)
        }
    });
    let documents = context.plan_documents.clone();
    registry.method("test.docs_move", move |_: AppOrigin, it: Move| {
        let documents = documents.clone();
        async move {
            let moved = documents.move_for(it.by.caller(), it.to).await;
            moved.map_err(ErrorBody::from)
        }
    });
    chat::on_store(context, registry, "test.pair", pair);
}

/// A tool that the user has connected.
fn pair(store: &Store, it: Pair) -> Result<Value, StoreError> {
    let made = store.write(move |tx| {
        let id = Id::new();
        let name = tx.text(ContentKind::NAME, "Some editor");
        let scope = if it.projects.is_none() { "all" } else { "some" };
        let row = [
            ("team_id", "TEAM".into()),
            ("signing_identifier", (&id).into()),
            ("name_content_id", (&name).into()),
            ("tier", V::token(&it.tier)?),
            ("project_scope", scope.into()),
            ("state", "active".into()),
            ("created_seq", V::SEQ),
        ];
        let event = NewEvent::new(Actor::User, "test.paired", "mcp_pairing", &id);
        let row = RowChange::insert("mcp_pairing", [("id", (&id).into())], row);
        let mut event = event.row(row);
        for project in it.projects.iter().flatten() {
            let project = Id::parse(project)?;
            let key = [
                ("pairing_id", (&id).into()),
                ("project_id", (&project).into()),
            ];
            event = event.row(RowChange::insert("mcp_pairing_project", key, []));
        }
        tx.append(event)?;
        Ok::<_, StoreError>(id.to_string())
    })?;
    Ok(json!(made.value))
}

/// A room with limits off, in which this agent has said something, and that
/// message.
pub fn room(app: &mut Follower) -> (Room, Value) {
    let (room, said) = app.started(&["ana"]);
    let ana = agent(&room.agents[0], &room.session, &said[1]);
    (room, ana)
}

/// Another project beside that of the room, with a session.
pub fn another_project(app: &mut Follower) -> (TempDir, String, String) {
    let channel = app
        .query("SELECT channel_id FROM project LIMIT 1")
        .remove(0);
    let (dir, path) = folders();
    let project = id(&app.folder(&channel[0], "Other", &path));
    let session = app.session(&project);
    (dir, project, session)
}

/// What the tests do all the time.
pub trait Write: Talk {
    /// The user begins a document.
    fn begin(&mut self, session: &str, title: &str, text: &str) -> Value {
        let params = json!({"session_id": session, "title": title, "text": text});
        self.value("docs.create", params)
    }

    /// Somebody else does.
    fn begin_by(&mut self, by: &Value, session: &str, text: &str) -> Value {
        let params = json!({"by": by, "session": session, "title": "The plan", "text": text});
        self.value("test.docs_create", params)
    }

    /// The user has typed this over the newest version.
    fn save(&mut self, document: &Value, text: &str) -> Value {
        let params = json!({
            "id": document["id"], "base_version": self.document(document)["version"], "text": text,
        });
        self.value("docs.save", params)
    }

    /// What somebody else asks for who has read the newest version.
    fn edit_params(&mut self, by: &Value, document: &Value, edits: Value) -> Value {
        let version = self.document(document)["version"].clone();
        json!({"by": by, "id": document["id"], "base_version": version, "edits": edits})
    }

    /// Somebody else changes something, and this is what they are told.
    fn edit_by(&mut self, by: &Value, document: &Value, edits: Value) -> Value {
        let params = self.edit_params(by, document, edits);
        self.run("test.docs_edit", params)
    }

    /// The id of the change that waits then.
    fn propose(&mut self, by: &Value, document: &Value, edits: Value) -> Value {
        let told = self.edit_by(by, document, edits);
        assert_eq!(told["outcome"], "waits", "{told}");
        json!({"proposal_id": told["proposal"]})
    }

    /// The document with one version as somebody else than the user gets it.
    fn read_by(&mut self, by: &Value, document: &Value) -> Value {
        self.value("test.docs_get", json!({"by": by, "id": document["id"]}))
    }

    /// The user connects a tool.
    fn pair(&mut self, tier: &str, projects: Value) -> Value {
        let id = self.run("test.pair", json!({"tier": tier, "projects": projects}));
        outside(id.as_str().expect("an id"))
    }

    /// The document as it is now, without its text.
    fn document(&mut self, document: &Value) -> Value {
        self.whole(document)["document"].clone()
    }

    fn whole(&mut self, document: &Value) -> Value {
        self.value("docs.get", json!({"id": document["id"]}))
    }

    fn version(&mut self, document: &Value, version: u64) -> Value {
        let params = json!({"id": document["id"], "version": version});
        self.value("docs.get", params)
    }

    /// The text of the newest version, as somebody reads it.
    fn text(&mut self, document: &Value) -> String {
        text_of(&self.whole(document))
    }

    /// The user says that they have read it up to this version.
    fn read(&mut self, document: &Value, version: u64) -> Value {
        let params = json!({"id": document["id"], "version": version, "read_it": true});
        self.value("docs.seen", params)
    }

    /// What to ask for to go back to a version.
    fn back(&mut self, document: &Value, version: u64) -> Value {
        let base = self.document(document)["version"].clone();
        json!({"id": document["id"], "base_version": base, "version": version})
    }

    /// The user goes back to it.
    fn restore(&mut self, document: &Value, version: u64) -> Value {
        let params = self.back(document, version);
        self.value("docs.restore", params)
    }

    /// Who wrote each line of the newest version, as `user 2` for the user in
    /// version 2, or `agent 3 taken`.
    fn writers(&mut self, document: &Value) -> Vec<String> {
        writers_of(&self.whole(document))
    }

    /// The titles in a list.
    fn titles(&mut self, project: &str, scope: &Value, state: &str) -> Vec<String> {
        let params = json!({"project_id": project, "scope": scope, "state": state});
        let page = self.run("docs.list", params);
        let items = page["items"].as_array().expect("a list").iter();
        items
            .map(|it| it["title"]["text"].as_str().expect("a title").to_owned())
            .collect()
    }

    /// All versions, the newest first.
    fn history(&mut self, document: &Value) -> Vec<Value> {
        let page = self.run("docs.history", json!({"id": document["id"]}));
        page["items"].as_array().expect("a list").clone()
    }
}

impl Write for Follower {}

/// The marks that are set, on a document, a version or a change that waits.
pub fn marks(of: &Value) -> Vec<&'static str> {
    let all = ["read_files", "read_web", "outside"];
    all.into_iter()
        .filter(|it| of["marks"][*it] == true)
        .collect()
}

pub fn text_of(whole: &Value) -> String {
    whole["text"]["text"].as_str().expect("a text").to_owned()
}

pub fn writers_of(whole: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    for passage in whole["passages"].as_array().expect("a list") {
        let number = |name: &str| passage[name].as_u64().expect("a number");
        assert_eq!(number("from_line"), lines.len() as u64 + 1, "{whole}");
        let writer = passage["written_by"]["kind"].as_str().expect("somebody");
        let taken = if passage["taken"] == true {
            " taken"
        } else {
            ""
        };
        for _ in 0..number("lines") {
            lines.push(format!("{writer} {}{taken}", number("written_in")));
        }
    }
    assert_eq!(lines.len(), text_of(whole).split_inclusive('\n').count());
    lines
}
