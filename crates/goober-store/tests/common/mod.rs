//! A small invented history that fills every projection table and puts a
//! different canary in every place where text can go.
// Each test file uses a part of this.
#![allow(dead_code, unused_imports)]

#[path = "../../src/testing.rs"]
pub mod testing;
pub mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use goober_store::{
    Actor, ContentId, ContentKind, Id, InboxKey, InboxVersion, LayoutPlace, LayoutProgram,
    NewEvent, RowChange, Store, StoreError, Unsent, Value, WriteTx,
};
use rusqlite::Connection;
pub use testing::{Canary, crash_copy, data_dir, read_raw};

pub const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";
/// What git would call a file's content. Never allowed in an event.
pub const BLOB: &str = "feedfacefeedfacefeedfacefeedfacefeedface";

type Set = (&'static str, Value);

pub struct World {
    pub ids: BTreeMap<&'static str, Id>,
    texts: BTreeMap<&'static str, (ContentId, Canary)>,
}

impl World {
    pub fn id(&self, name: &str) -> &Id {
        self.ids.get(name).expect("a known row")
    }

    pub fn content(&self, name: &str) -> &ContentId {
        &self.texts.get(name).expect("a known text").0
    }

    pub fn canary(&self, name: &str) -> &Canary {
        &self.texts.get(name).expect("a known text").1
    }

    pub fn contents(&self, names: &[&str]) -> Vec<ContentId> {
        names
            .iter()
            .map(|name| self.content(name).clone())
            .collect()
    }

    pub fn texts(&self) -> impl Iterator<Item = (&'static str, &ContentId, &Canary)> {
        self.texts
            .iter()
            .map(|(name, (id, canary))| (*name, id, canary))
    }
}

pub fn database(dir: &Path) -> PathBuf {
    dir.join("goober.db")
}

/// A connection that knows nothing of the store, as another program's would.
pub fn raw(dir: &Path) -> Connection {
    let db = Connection::open(database(dir)).expect("opens");
    db.execute_batch("PRAGMA foreign_keys = ON").expect("sets");
    db
}

/// Every row of every table that can be rebuilt, in a fixed order.
pub fn projections(dir: &Path) -> BTreeMap<String, Vec<String>> {
    let db = raw(dir);
    let tables: Vec<String> = db
        .prepare(
            "SELECT name FROM sqlite_schema WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'search_%'
             AND name NOT IN ('events', 'content', 'content_copy', 'schema_version',
                              'purge_pending')",
        )
        .expect("prepares")
        .query_map([], |row| row.get(0))
        .expect("runs")
        .collect::<Result<_, _>>()
        .expect("reads");
    tables
        .into_iter()
        .map(|table| {
            let mut query = db
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .expect("prepares");
            let width = query.column_count();
            let mut rows: Vec<String> = query
                .query_map([], |row| {
                    (0..width)
                        .map(|i| Ok(format!("{:?}", row.get_ref(i)?)))
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .expect("runs")
                .map(|row| row.expect("reads").join("|"))
                .collect();
            rows.sort();
            (table, rows)
        })
        .collect()
}

/// Collects ids and canaries while a command runs.
struct Scene<'a, 'b> {
    tx: &'a mut WriteTx<'b>,
    /// Made on the test's thread; see [`Canary`].
    canaries: Vec<Canary>,
    world: World,
}

impl Scene<'_, '_> {
    fn new_id(&mut self, name: &'static str) -> Id {
        let id = Id::new();
        self.world.ids.insert(name, id.clone());
        id
    }

    fn id(&self, name: &str) -> Value {
        self.world.id(name).into()
    }

    /// New text holding a canary.
    fn text(&mut self, name: &'static str, kind: ContentKind) -> Value {
        self.text_in(name, kind, |canary| canary.to_owned())
    }

    fn text_in(
        &mut self,
        name: &'static str,
        kind: ContentKind,
        wrap: impl Fn(&str) -> String,
    ) -> Value {
        let canary = self.canaries.pop().expect("enough canaries");
        let id = self.tx.text(kind, wrap(&canary.text));
        let value = Value::from(&id);
        self.world.texts.insert(name, (id, canary));
        value
    }

    /// One event that adds one row.
    fn add(&mut self, name: &'static str, table: &'static str, set: Vec<Set>) {
        let id = self.new_id(name);
        let event = NewEvent::new(Actor::User, "test.added", table, &id).row(RowChange::insert(
            table,
            [("id", (&id).into())],
            set,
        ));
        self.tx.append(event).expect("appends");
    }

    fn update(&mut self, name: &str, table: &'static str, set: Vec<Set>) {
        let id = self.world.id(name).clone();
        let event = NewEvent::new(Actor::User, "test.updated", table, &id).row(RowChange::update(
            table,
            [("id", (&id).into())],
            set,
        ));
        self.tx.append(event).expect("appends");
    }

    /// One event that adds a row without an id of its own.
    fn link(&mut self, table: &'static str, key: Vec<Set>) {
        let event = NewEvent::new(Actor::User, "test.linked", table, table).row(RowChange::insert(
            table,
            key,
            [],
        ));
        self.tx.append(event).expect("appends");
    }
}

/// Append the history and return where everything is.
pub fn seed(store: &Store) -> World {
    let world = seed_first(store);
    let world = seed_chat(store, world);
    let world = seed_tasks(store, world);
    let world = seed_viewed(store, world);
    let world = seed_plans(store, world);
    let world = seed_layout(store, world);
    let world = seed_inbox(store, world);
    let world = seed_unsent(store, world);
    let world = seed_decisions(store, world);
    let world = seed_documents(store, world);
    let world = seed_plan_use(store, world);
    let world = seed_reading(store, world);
    let world = seed_document_replies(store, world);
    let world = seed_handed_documents(store, world);
    seed_sent_plans(store, world)
}

/// The part that a database of version 1 can hold.
pub fn seed_first(store: &Store) -> World {
    let world = World {
        ids: BTreeMap::new(),
        texts: BTreeMap::new(),
    };
    play(store, 80, world, |scene| {
        people(scene);
        projects(scene);
        conversation(scene);
        coding(scene);
        review(scene);
        settings(scene);
        assistant(scene);
    })
}

/// What came with version 2.
pub fn seed_chat(store: &Store, world: World) -> World {
    play(store, 4, world, chat)
}

/// What came with version 4.
pub fn seed_tasks(store: &Store, world: World) -> World {
    play(store, 7, world, tasks)
}

/// What came with version 8. It is not in the log.
pub fn seed_viewed(store: &Store, world: World) -> World {
    play(store, 0, world, |scene| {
        let workspace = scene.world.id("workspace").to_string();
        let marked = scene
            .tx
            .mark_viewed(&workspace, "src/main.rs", "contents", 9);
        marked.expect("marks");
    })
}

/// What came when every session got a plan of its own.
pub fn seed_plans(store: &Store, world: World) -> World {
    play(store, 0, world, plans)
}

/// A name for a terminal, a file in a tab, and the layout that has both. Only
/// the first two are in the log.
pub fn seed_layout(store: &Store, world: World) -> World {
    play(store, 2, world, |scene| {
        let name = scene.text("terminal name", ContentKind::NAME);
        scene.update("terminal", "terminal", vec![("name_content_id", name)]);
        let path = scene.text("opened file", ContentKind::PATH);
        let (session, folder) = (scene.id("session"), scene.id("workspace"));
        scene.add(
            "opened file",
            "work_layout_file",
            vec![
                ("session_id", session),
                ("folder_id", folder),
                ("path_content_id", path),
                CREATED,
            ],
        );
        let place = LayoutPlace::Session(scene.world.id("session").clone());
        let run = scene.world.id("run").clone();
        let layout = format!(
            r#"{{"stack":{{"id":"{run}","tabs":[{{"kind":"coding_run","ref":"{run}"}}]}}}}"#
        );
        let programs = BTreeSet::from([LayoutProgram::CodingRun(run)]);
        let kept = scene
            .tx
            .set_work_layout(&place, &layout, Some("{}"), &programs);
        kept.expect("keeps");
    })
}

/// What was put off in the inbox. It is not in the log.
pub fn seed_inbox(store: &Store, world: World) -> World {
    play(store, 0, world, |scene| {
        let run = scene.world.id("run").clone();
        let version = InboxVersion::default().id(&run).number(7);
        let key = InboxKey {
            kind: "run_asks",
            about: Some(run),
        };
        let put_off = scene.tx.put_off(&key, &version, 1_000, Some(2_000));
        put_off.expect("puts off");
    })
}

/// A message that nobody has sent yet. It is not in the log either.
pub fn seed_unsent(store: &Store, world: World) -> World {
    play(store, 0, world, |scene| {
        let text = Unsent {
            name: format!("goober.draft/{}", scene.world.id("session")),
            text: "What about".to_owned(),
        };
        let kept = scene.tx.keep_unsent(&text, 12, 100);
        assert!(kept.expect("keeps"));
    })
}

/// A decision that was edited, answered, told to the agents and given to a run,
/// and one that is open in a thread.
pub fn seed_decisions(store: &Store, world: World) -> World {
    play(store, 13, world, decisions)
}

/// One more in each state that there is: dropped, decided and set aside with its
/// thread, open and dropped with that thread, and one whose texts were deleted.
pub fn seed_every_decision(store: &Store, world: World) -> World {
    play(store, 16, world, every_decision)
}

/// A document that an agent wrote and the user edited, with a change that waited
/// and was taken and one that still waits.
pub fn seed_documents(store: &Store, world: World) -> World {
    play(store, 7, world, documents)
}

/// A reply that a plan of the user's paid for, and a question before the next.
pub fn seed_plan_use(store: &Store, world: World) -> World {
    play(store, 0, world, plan_use)
}

/// A project whose agents may read its files, a reply that did, what was written
/// after it, and a model that can't.
pub fn seed_reading(store: &Store, world: World) -> World {
    play(store, 1, world, |s| {
        let on = vec![("agent_reading", "on".into()), UPDATED];
        s.update("project", "project", on);
        let which = s.text("what was read", ContentKind::PATH);
        let of = vec![
            ("message_id", s.id("reply")),
            CREATED,
            ("burst_id", s.id("burst")),
            ("files", 2i64.into()),
            ("folders", 1i64.into()),
            ("what_content_id", which),
        ];
        let read = NewEvent::new(Actor::Agent, "agent.read", "message", s.world.id("reply"));
        let read = read.row(RowChange::insert("message_read", of, []));
        s.tx.append(read).expect("appends");
        for (it, table) in [("open decision", "decision"), ("task", "task")] {
            let marked = vec![("after_reading", true.into()), UPDATED];
            s.update(it, table, marked);
        }
        let asks = vec![
            ("question_message_id", s.id("broken reply")),
            ("question_files", 2i64.into()),
            ("question_answer", 1i64.into()),
        ];
        s.update("asking burst", "burst", asks);
        let model = RowChange::upsert(
            "model_tools",
            [
                ("place", s.id("reply")),
                ("model", Value::token("claude-x").expect("a token")),
            ],
            [("takes", false.into()), UPDATED],
        );
        let event = NewEvent::new(Actor::System, "test.added", "model_tools", "model_tools");
        s.tx.append(event.row(model)).expect("appends");
    })
}

/// An agent that may work on plan documents, and a reply for which it has read
/// one with a mark.
pub fn seed_document_replies(store: &Store, world: World) -> World {
    play(store, 0, world, |s| {
        let on = vec![("plan_documents", true.into()), UPDATED];
        s.update("sage", "agent", on);
        let key = [
            ("message_id", s.id("reply")),
            ("document_id", s.id("document")),
            ("version", 2i64.into()),
        ];
        let of = vec![
            ("burst_id", s.id("burst")),
            ("mark_read_files", false.into()),
            ("mark_read_web", true.into()),
            ("mark_outside", false.into()),
            CREATED,
        ];
        let read = NewEvent::new(Actor::Agent, "agent.read", "message", s.world.id("reply"));
        let read = read.row(RowChange::insert("message_read_document", key, of));
        s.tx.append(read).expect("appends");
    })
}

/// A run that was started with a version of a document, and with a decision whose
/// place in the text is known.
pub fn seed_handed_documents(store: &Store, world: World) -> World {
    play(store, 1, world, |s| {
        let run = vec![
            ("project_id", s.id("project")),
            ("session_id", s.id("session")),
            ("tool", "claude".into()),
            ("cwd_content_id", s.text("handed folder", ContentKind::PATH)),
            ("state", "ended".into()),
            CREATED,
            UPDATED,
        ];
        s.add("handed run", "coding_run", run);
        let kickoff = vec![
            ("coding_run_id", s.id("handed run")),
            ("skipped", true.into()),
            ("template", 5i64.into()),
            ("mentions_written_out", true.into()),
            ("decisions", 1i64.into()),
            ("document_id", s.id("document")),
            ("document_version", 2i64.into()),
            CREATED,
        ];
        s.link("task_kickoff", kickoff);
        let asked = vec![
            ("coding_run_id", s.id("handed run")),
            ("decision_id", s.id("decision")),
            ("revision", 2i64.into()),
            ("position", 1i64.into()),
            ("state_then", "decided".into()),
            ("place", 1i64.into()),
            CREATED,
        ];
        s.link("decision_asked", asked);
    })
}

/// A run that no session has, and that was given the plan of one later. Another plan was
/// taken back before the run had it.
pub fn seed_sent_plans(store: &Store, world: World) -> World {
    play(store, 4, world, |s| {
        let folder = s.text("open folder", ContentKind::PATH);
        let run = vec![
            ("project_id", s.id("project")),
            ("tool", "claude".into()),
            ("cwd_content_id", folder),
            ("state", "ended".into()),
            CREATED,
            UPDATED,
        ];
        s.add("open run", "coding_run", run);
        let send = |s: &Scene<'_, '_>, state: &'static str, sent, text| {
            vec![
                ("source", "handoff".into()),
                ("target_kind", "coding".into()),
                ("sent_via", "argv".into()),
                ("run_id", s.id("open run")),
                ("state", state.into()),
                ("sent_seq", sent),
                ("rendered_content_id", text),
                ("plan_session_id", s.id("session")),
                ("plan_thread_id", s.id("thread")),
                CREATED,
                UPDATED,
            ]
        };
        let text = s.text("rendered plan", ContentKind::RENDERED_SEND);
        let brief = s.text("brief of a plan", ContentKind::BRIEF);
        let mut sent = send(s, "sent", Value::SEQ, text);
        sent.push(("brief_content_id", brief));
        s.add("sent plan", "review_send", sent);
        let text = s.text("plan taken back", ContentKind::RENDERED_SEND);
        let back = send(s, "cancelled", Value::NULL, text);
        s.add("returned plan", "review_send", back);

        let kickoff = vec![
            ("coding_run_id", s.id("open run")),
            ("skipped", true.into()),
            ("template", 5i64.into()),
            ("mentions_written_out", true.into()),
            ("decisions", 1i64.into()),
            ("started_seq", Value::SEQ),
            ("send_id", s.id("sent plan")),
            CREATED,
        ];
        s.link("task_kickoff", kickoff);
        let task = vec![
            ("coding_run_id", s.id("open run")),
            ("task_id", s.id("task")),
            ("send_id", s.id("sent plan")),
            ("revision", 1i64.into()),
            CREATED,
        ];
        s.link("task_asked", task);
        let decision = vec![
            ("coding_run_id", s.id("open run")),
            ("decision_id", s.id("decision")),
            ("send_id", s.id("sent plan")),
            ("revision", 1i64.into()),
            ("state_then", "open".into()),
            ("place", 1i64.into()),
            CREATED,
        ];
        s.link("decision_asked", decision);
    })
}

fn play(
    store: &Store,
    canaries: usize,
    world: World,
    scenes: impl FnOnce(&mut Scene<'_, '_>) + Send + 'static,
) -> World {
    let canaries = (0..canaries).map(|_| Canary::new()).collect();
    store
        .write(move |tx| {
            let mut scene = Scene {
                tx,
                canaries,
                world,
            };
            scenes(&mut scene);
            Ok::<_, StoreError>(scene.world)
        })
        .expect("the history is valid")
        .value
}

const CREATED: Set = ("created_seq", Value::SEQ);
const UPDATED: Set = ("updated_seq", Value::SEQ);
const PLACED: Set = ("placed_seq", Value::SEQ);

fn people(s: &mut Scene<'_, '_>) {
    let name = s.text("profile name", ContentKind::PROFILE);
    let about = s.text("profile about", ContentKind::PROFILE);
    s.add(
        "profile",
        "profile",
        vec![
            ("name_content_id", name),
            ("about_content_id", about),
            UPDATED,
        ],
    );
    for (agent, handle, name, persona) in [
        ("sage", "sage handle", "sage name", "sage persona"),
        ("moss", "moss handle", "moss name", "moss persona"),
    ] {
        let handle = s.text(handle, ContentKind::HANDLE);
        let name = s.text(name, ContentKind::NAME);
        let persona = s.text(persona, ContentKind::PERSONA);
        s.add(
            agent,
            "agent",
            vec![
                ("handle_content_id", handle),
                ("name_content_id", name),
                ("persona_content_id", persona),
                ("provider", "anthropic".into()),
                ("model", Value::token("claude-opus-5").expect("a token")),
                CREATED,
                UPDATED,
            ],
        );
    }
    let name = s.text("channel name", ContentKind::NAME);
    let purpose = s.text("channel purpose", ContentKind::PURPOSE);
    let lead = s.id("sage");
    s.add(
        "channel",
        "channel",
        vec![
            ("name_content_id", name),
            ("purpose_content_id", purpose),
            ("color", "rose".into()),
            ("icon", "leaf".into()),
            ("lead_agent_id", lead),
            CREATED,
            UPDATED,
        ],
    );
    for agent in ["sage", "moss"] {
        let key = vec![("channel_id", s.id("channel")), ("agent_id", s.id(agent))];
        s.link("channel_member", key);
    }
    // Rows can go away again.
    let gone = RowChange::delete(
        "channel_member",
        [("channel_id", s.id("channel")), ("agent_id", s.id("moss"))],
    );
    let event = NewEvent::new(
        Actor::User,
        "test.unlinked",
        "channel_member",
        "channel_member",
    );
    s.tx.append(event.row(gone)).expect("appends");
}

fn projects(s: &mut Scene<'_, '_>) {
    let git_dir = s.text("repository git dir", ContentKind::PATH);
    let main_path = s.text("repository path", ContentKind::PATH);
    let base = s.text("repository base ref", ContentKind::BRANCH);
    let name = s.text("repository name", ContentKind::NAME);
    let setup = s.text("repository setup command", ContentKind::SETUP_COMMAND);
    let copy = s.text("repository copy list", ContentKind::COPY_LIST);
    s.add(
        "repository",
        "repository",
        vec![
            ("git_common_dir_content_id", git_dir),
            ("main_path_content_id", main_path),
            ("default_base_ref_content_id", base),
            ("name_content_id", name),
            ("setup_content_id", setup),
            ("copy_content_id", copy),
            CREATED,
            UPDATED,
        ],
    );
    for (project, name) in [
        ("project", "project first name"),
        ("folder project", "folder project name"),
    ] {
        let name = s.text(name, ContentKind::NAME);
        let channel = s.id("channel");
        s.add(
            project,
            "project",
            vec![
                ("channel_id", channel),
                ("name_content_id", name),
                ("color", "mint".into()),
                ("icon", "rocket".into()),
                CREATED,
                UPDATED,
            ],
        );
    }
    let key = vec![("project_id", s.id("project")), ("agent_id", s.id("sage"))];
    s.link("project_agent", key);

    let base = s.text("workspace base ref", ContentKind::BRANCH);
    let name = s.text("workspace name", ContentKind::NAME);
    let path = s.text("workspace path", ContentKind::PATH);
    let branch = s.text("workspace branch", ContentKind::BRANCH);
    let (project, repository) = (s.id("project"), s.id("repository"));
    s.add(
        "workspace",
        "workspace",
        vec![
            ("project_id", project),
            ("kind", "worktree".into()),
            ("repository_id", repository),
            ("base_ref_content_id", base),
            ("base_commit", Value::commit(COMMIT).expect("a commit")),
            ("created_by_goober", true.into()),
            ("state", "creating".into()),
            ("name_content_id", name),
            ("path_content_id", path),
            ("branch_content_id", branch),
            CREATED,
            UPDATED,
        ],
    );
    s.update(
        "workspace",
        "workspace",
        vec![("state", "ready".into()), UPDATED],
    );

    let name = s.text("folder name", ContentKind::NAME);
    let path = s.text("folder path", ContentKind::PATH);
    let project = s.id("folder project");
    s.add(
        "folder",
        "workspace",
        vec![
            ("project_id", project),
            ("kind", "folder".into()),
            ("created_by_goober", false.into()),
            ("state", "ready".into()),
            ("name_content_id", name),
            ("path_content_id", path),
            CREATED,
            UPDATED,
        ],
    );
    // A rename: the first name stays in `content` until it is purged.
    let name = s.text("project name", ContentKind::NAME);
    s.update(
        "project",
        "project",
        vec![("name_content_id", name), UPDATED],
    );
    let closed = vec![("state", "closed".into()), UPDATED];
    s.update("folder project", "project", closed);
}

fn message(s: &mut Scene<'_, '_>, name: &'static str, kind: &'static str, extra: Vec<Set>) {
    let body = s.text(name, ContentKind::MESSAGE);
    let mut set = vec![
        ("session_id", s.id("session")),
        ("kind", kind.into()),
        ("author", "user".into()),
        ("body_content_id", body),
        ("state", "complete".into()),
        CREATED,
        PLACED,
    ];
    set.extend(extra);
    s.add(name, "message", set);
}

/// A message typed while a burst runs: it has no place yet.
fn queued_message(s: &mut Scene<'_, '_>, name: &'static str) {
    let body = s.text(name, ContentKind::MESSAGE);
    let session = s.id("session");
    s.add(
        name,
        "message",
        vec![
            ("session_id", session),
            ("kind", "chat".into()),
            ("author", "user".into()),
            ("body_content_id", body),
            ("state", "queued".into()),
            CREATED,
        ],
    );
}

fn conversation(s: &mut Scene<'_, '_>) {
    let title = s.text("session title", ContentKind::TITLE);
    let (project, lead) = (s.id("project"), s.id("sage"));
    let profile = Value::from(s.world.content("profile about"));
    s.add(
        "session",
        "session",
        vec![
            ("project_id", project),
            ("kind", "chat".into()),
            ("title_content_id", title),
            ("lead_agent_id", lead),
            ("profile_content_id", profile),
            CREATED,
            UPDATED,
        ],
    );
    let key = vec![("session_id", s.id("session")), ("agent_id", s.id("sage"))];
    s.link("session_agent", key);
    message(s, "message", "chat", vec![]);
    let (session, human) = (s.id("session"), s.id("message"));
    s.add(
        "burst",
        "burst",
        vec![
            ("session_id", session),
            ("message_id", human),
            ("state", "running".into()),
            CREATED,
        ],
    );
    // Typed before the agent answers, and placed after the answer.
    queued_message(s, "follow-up");
    // An agent's message starts without a body and gets one when it is done.
    let (session, agent, burst) = (s.id("session"), s.id("sage"), s.id("burst"));
    s.add(
        "reply",
        "message",
        vec![
            ("session_id", session),
            ("burst_id", burst),
            ("kind", "chat".into()),
            ("author", "agent".into()),
            ("agent_id", agent),
            ("state", "streaming".into()),
            CREATED,
            PLACED,
        ],
    );
    let body = s.text("reply", ContentKind::MESSAGE);
    let done = vec![("body_content_id", body), ("state", "complete".into())];
    s.update("reply", "message", done);
    s.update(
        "burst",
        "burst",
        vec![
            ("state", "finished".into()),
            ("hops", 1i64.into()),
            ("ended_seq", Value::SEQ),
        ],
    );
    let placed = vec![("state", "complete".into()), PLACED];
    s.update("follow-up", "message", placed);
    queued_message(s, "waiting message");

    let title = s.text("thread title", ContentKind::TITLE);
    let (session, fork) = (s.id("session"), s.id("reply"));
    s.add(
        "thread",
        "thread",
        vec![
            ("session_id", session),
            ("fork_message_id", fork),
            ("title_content_id", title),
            ("status", "open".into()),
            CREATED,
            UPDATED,
        ],
    );
    let thread = s.id("thread");
    message(
        s,
        "thread message",
        "chat",
        vec![("thread_id", thread.clone())],
    );
    let title = s.text("child thread title", ContentKind::TITLE);
    let (session, fork) = (s.id("session"), s.id("thread message"));
    s.add(
        "child thread",
        "thread",
        vec![
            ("session_id", session),
            ("parent_thread_id", thread.clone()),
            ("fork_message_id", fork),
            ("title_content_id", title),
            ("status", "parked".into()),
            CREATED,
            UPDATED,
        ],
    );
    message(
        s,
        "recap",
        "recap",
        vec![("source_thread_id", thread.clone())],
    );
    message(
        s,
        "handoff note",
        "handoff",
        vec![("source_thread_id", thread)],
    );
    s.update(
        "thread",
        "thread",
        vec![
            ("status", "merged".into()),
            ("merge_mode", "recap".into()),
            UPDATED,
        ],
    );
    let (session, burst, agent) = (s.id("session"), s.id("burst"), s.id("sage"));
    let answer = s.id("reply");
    s.add(
        "usage",
        "usage_event",
        vec![
            ("ts", Value::NOW),
            ("source", "chat".into()),
            ("kind", "response".into()),
            ("purpose", "reply".into()),
            ("session_id", session),
            ("burst_id", burst),
            ("message_id", answer),
            ("agent_id", agent),
            ("provider", "anthropic".into()),
            ("model", Value::token("claude-opus-5").expect("a token")),
            ("input_tokens", 1_200i64.into()),
            ("output_tokens", 90i64.into()),
            ("cost_micro_usd", 8_250i64.into()),
            ("cost_basis", "estimated".into()),
            ("seq", Value::SEQ),
        ],
    );
}

fn plan_use(s: &mut Scene<'_, '_>) {
    let (session, human) = (s.id("session"), s.id("chosen message"));
    s.add(
        "plan burst",
        "burst",
        vec![
            ("session_id", session),
            ("message_id", human),
            ("state", "running".into()),
            CREATED,
        ],
    );
    let (session, burst, agent) = (s.id("session"), s.id("plan burst"), s.id("sage"));
    s.add(
        "plan usage",
        "usage_event",
        vec![
            ("ts", Value::NOW),
            ("source", "chat".into()),
            ("kind", "response".into()),
            ("purpose", "reply".into()),
            ("session_id", session),
            ("burst_id", burst),
            ("agent_id", agent),
            ("provider", "a_plan".into()),
            ("model", Value::token("a-model").expect("a token")),
            ("input_tokens", 700i64.into()),
            ("output_tokens", 40i64.into()),
            ("cost_basis", "plan".into()),
            ("seq", Value::SEQ),
        ],
    );
    let agent = s.id("sage");
    s.update(
        "plan burst",
        "burst",
        vec![
            ("state", "waiting".into()),
            ("question_seq", Value::SEQ),
            ("question_code", "plan_ask_to_continue".into()),
            ("question_reason", "limit".into()),
            ("question_agent_id", agent),
            ("question_requests", 20i64.into()),
            ("question_requests_limit", 20i64.into()),
            ("question_requests_more", 20i64.into()),
            ("question_resets_at", 1_800_000_000_000i64.into()),
        ],
    );
}

/// A question that was asked and answered, a reply that broke off, a price the
/// user entered and a day to count in.
fn chat(s: &mut Scene<'_, '_>) {
    let day = NewEvent::new(Actor::System, "test.added", "spend_day", "spend_day").row(
        RowChange::insert(
            "spend_day",
            [("start_seq", Value::SEQ)],
            [("day", 20_000i64.into())],
        ),
    );
    s.tx.append(day).expect("appends");
    let price = NewEvent::new(Actor::User, "test.added", "model_price", "model_price").row(
        RowChange::upsert(
            "model_price",
            [
                ("provider", "anthropic".into()),
                ("model", Value::token("claude-x").expect("a token")),
            ],
            [
                ("input", 1i64.into()),
                ("cache_read", 2i64.into()),
                ("cache_write", 3i64.into()),
                ("output", 4i64.into()),
                UPDATED,
            ],
        ),
    );
    s.tx.append(price).expect("appends");

    queued_message(s, "chosen message");
    let key = vec![
        ("message_id", s.id("chosen message")),
        ("agent_id", s.id("sage")),
        ("position", 0i64.into()),
    ];
    s.link("message_recipient", key);
    let (session, human) = (s.id("session"), s.id("chosen message"));
    s.add(
        "asking burst",
        "burst",
        vec![
            ("session_id", session),
            ("message_id", human),
            ("state", "running".into()),
            CREATED,
        ],
    );
    let burst = s.id("asking burst");
    s.update(
        "chosen message",
        "message",
        vec![("state", "complete".into()), ("burst_id", burst), PLACED],
    );
    let agent = s.id("sage");
    s.update(
        "asking burst",
        "burst",
        vec![
            ("state", "waiting".into()),
            ("question_seq", Value::SEQ),
            ("question_code", "ask_to_continue".into()),
            ("question_reason", "limit".into()),
            ("question_agent_id", agent),
            ("question_reserve", 3i64.into()),
            ("question_spent", 2i64.into()),
            ("question_limit", 4i64.into()),
        ],
    );
    let (session, agent, burst) = (s.id("session"), s.id("sage"), s.id("asking burst"));
    s.add(
        "broken reply",
        "message",
        vec![
            ("session_id", session),
            ("burst_id", burst),
            ("kind", "chat".into()),
            ("author", "agent".into()),
            ("agent_id", agent),
            ("state", "streaming".into()),
            ("context_tokens", 10i64.into()),
            ("context_window", 1_000i64.into()),
            CREATED,
            PLACED,
        ],
    );
    let body = s.text("broken reply", ContentKind::MESSAGE);
    s.update(
        "broken reply",
        "message",
        vec![
            ("body_content_id", body),
            ("state", "interrupted".into()),
            ("end_code", "rate_limited".into()),
            ("end_status", 429i64.into()),
            ("retry_at", Value::NOW),
        ],
    );
    let (session, body) = (s.id("session"), s.text("notice", ContentKind::MESSAGE));
    s.add(
        "notice",
        "message",
        vec![
            ("session_id", session),
            ("kind", "system".into()),
            ("author", "system".into()),
            ("body_content_id", body),
            ("state", "complete".into()),
            ("note", "halted".into()),
            CREATED,
            PLACED,
        ],
    );
}

/// A task and what it says first, in one event.
fn task(s: &mut Scene<'_, '_>, name: &'static str, version: &'static str, set: Vec<Set>) {
    let (id, first) = (s.new_id(name), s.new_id(version));
    let title = s.text(version, ContentKind("task"));
    let is_users = set.contains(&("added_by", "user".into()));
    let mut says = vec![
        ("task_id", (&id).into()),
        ("revision", 1i64.into()),
        ("title_content_id", title),
        CREATED,
    ];
    says.extend(if is_users {
        vec![("source_kind", "user".into())]
    } else {
        vec![
            ("source_kind", "message".into()),
            ("source_message_id", s.id("reply")),
            ("agent_id", s.id("sage")),
            ("session_id", s.id("session")),
        ]
    });
    let mut row = vec![
        ("project_id", s.id("project")),
        ("current_revision", 1i64.into()),
        CREATED,
        UPDATED,
    ];
    row.extend(set);
    let event = NewEvent::new(Actor::User, "test.added", "task", &id)
        .row(RowChange::insert("task", [("id", (&id).into())], row))
        .row(RowChange::insert(
            "task_version",
            [("id", (&first).into())],
            says,
        ));
    s.tx.append(event).expect("appends");
}

/// One that the user wrote, changed and gave to a run, and two suggestions.
fn tasks(s: &mut Scene<'_, '_>) {
    let listed = |number: i64| {
        vec![
            ("number", number.into()),
            ("position", number.into()),
            ("state", "open".into()),
            ("added_by", "user".into()),
            ("accepted_seq", Value::SEQ),
        ]
    };
    task(s, "task", "task first title", listed(1));
    task(s, "later task", "later task title", listed(2));
    let title = s.text("task title", ContentKind("task"));
    let details = s.text("task details", ContentKind("task"));
    let done_when = s.text("task done when", ContentKind("task"));
    let task_id = s.id("task");
    s.add(
        "second version",
        "task_version",
        vec![
            ("task_id", task_id),
            ("revision", 2i64.into()),
            ("title_content_id", title),
            ("details_content_id", details),
            ("acceptance_content_id", done_when),
            ("source_kind", "user".into()),
            CREATED,
        ],
    );
    let edited = vec![("current_revision", 2i64.into()), UPDATED];
    s.update("task", "task", edited);
    let key = vec![
        ("task_id", s.id("later task")),
        ("depends_on_task_id", s.id("task")),
    ];
    s.link("task_dep", key);
    let asked = vec![
        ("coding_run_id", s.id("run")),
        ("task_id", s.id("task")),
        ("revision", 2i64.into()),
        CREATED,
    ];
    s.link("task_asked", asked);
    s.update("task", "task", vec![("state", "asked".into()), UPDATED]);

    let suggested = |s: &Scene<'_, '_>, number: i64, kind: &'static str| {
        vec![
            ("session_id", s.id("session")),
            ("agent_id", s.id("sage")),
            ("number", number.into()),
            ("position", number.into()),
            ("state", "suggested".into()),
            ("suggestion_kind", kind.into()),
        ]
    };
    let mut set = suggested(s, 3, "add");
    set.push(("added_by", "agent".into()));
    task(s, "suggestion", "suggestion title", set);
    let mut set = suggested(s, 4, "replace");
    set.extend([
        ("added_by", "draft".into()),
        ("replaces_task_id", s.id("later task")),
        ("replaces_revision", 1i64.into()),
    ]);
    task(s, "replacement", "replacement title", set);
    s.update(
        "replacement",
        "task",
        vec![("state", "dropped".into()), UPDATED],
    );
    let block = vec![
        ("message_id", s.id("reply")),
        ("suggested", 2i64.into()),
        ("repeated", 0i64.into()),
        ("skipped", 1i64.into()),
        ("over", 0i64.into()),
        CREATED,
    ];
    s.link("task_block", block);
    confirmation(s);
}

/// Two tasks that were confirmed and one that was left out, and the run that they
/// were confirmed for.
fn confirmation(s: &mut Scene<'_, '_>) {
    let project = s.id("project");
    let set = vec![
        ("project_id", project),
        ("state", "confirmed".into()),
        CREATED,
        UPDATED,
    ];
    s.add("confirmation", "task_confirmation", set);
    let of = |s: &Scene<'_, '_>, task: &str, more: Vec<Set>| {
        let mut key = vec![
            ("confirmation_id", s.id("confirmation")),
            ("task_id", s.id(task)),
        ];
        key.extend(more);
        key
    };
    for (task, revision, place) in [("task", 2i64, 1i64), ("later task", 1, 2)] {
        let more = vec![("revision", revision.into()), ("place", place.into())];
        let item = of(s, task, more);
        s.link("task_confirmation_item", item);
    }
    let after = of(s, "later task", vec![("after_task_id", s.id("task"))]);
    s.link("task_confirmation_after", after);
    let out = of(s, "suggestion", vec![("revision", 1i64.into())]);
    s.link("task_confirmation_left_out", out);
    let used = vec![("state", "used".into()), UPDATED];
    s.update("confirmation", "task_confirmation", used);
    let kickoff = vec![
        ("coding_run_id", s.id("run")),
        ("confirmation_id", s.id("confirmation")),
        ("skipped", false.into()),
        ("template", 1i64.into()),
        ("mentions_written_out", false.into()),
        ("decisions", 0i64.into()),
        ("started_seq", Value::SEQ),
        CREATED,
    ];
    s.link("task_kickoff", kickoff);
}

/// Two tasks in the plan of the session, one of them moved out of it again, and
/// a confirmation of that plan.
fn plans(s: &mut Scene<'_, '_>) {
    for (task, plan) in [
        ("task", s.id("session")),
        ("later task", s.id("session")),
        ("later task", Value::NULL),
    ] {
        s.update(task, "task", vec![("plan_session_id", plan)]);
    }
    let set = vec![
        ("project_id", s.id("project")),
        ("session_id", s.id("session")),
        ("state", "confirmed".into()),
        CREATED,
        UPDATED,
    ];
    s.add("plan confirmation", "task_confirmation", set);
    let item = vec![
        ("confirmation_id", s.id("plan confirmation")),
        ("task_id", s.id("task")),
        ("revision", 2i64.into()),
        ("place", 1i64.into()),
    ];
    s.link("task_confirmation_item", item);
    let over = vec![
        ("state", "void".into()),
        ("void_code", "replaced".into()),
        UPDATED,
    ];
    s.update("plan confirmation", "task_confirmation", over);
}

/// What a decision says in one of its versions: the question, a reason for the
/// first answer, and two answers.
fn decision_says(
    s: &mut Scene<'_, '_>,
    event: NewEvent,
    decision: &Id,
    revision: i64,
    texts: [&'static str; 4],
) -> NewEvent {
    let from = |s: &Scene<'_, '_>| {
        let by_agent = vec![
            ("written_by", "agent".into()),
            ("agent_id", s.id("sage")),
            ("source_message_id", s.id("reply")),
        ];
        match revision {
            1 => by_agent,
            _ => vec![("written_by", "user".into())],
        }
    };
    let of = [
        ("decision_id", Value::from(decision)),
        ("revision", revision.into()),
        CREATED,
    ];
    let [question, why, answers @ ..] = texts;
    let mut says = vec![
        (
            "question_content_id",
            s.text(question, ContentKind("decision")),
        ),
        ("why_content_id", s.text(why, ContentKind("decision"))),
        ("recommended_position", 1i64.into()),
    ];
    says.extend(of.clone());
    says.extend(from(s));
    let row = RowChange::insert("decision_version", [("id", (&Id::new()).into())], says);
    let mut event = event.row(row);
    for (at, answer) in (1i64..).zip(answers) {
        let mut says = vec![
            ("position", at.into()),
            ("text_content_id", s.text(answer, ContentKind("decision"))),
        ];
        says.extend(of.clone());
        says.extend(from(s));
        if (revision, at) == (1, 2) {
            says.push(("named_agent_id", s.id("moss")));
        }
        let row = RowChange::insert("decision_option", [("id", (&Id::new()).into())], says);
        event = event.row(row);
    }
    event
}

fn decision(s: &mut Scene<'_, '_>, name: &'static str, texts: [&'static str; 4], set: Vec<Set>) {
    let id = s.new_id(name);
    let mut row = vec![
        ("project_id", s.id("project")),
        ("session_id", s.id("session")),
        ("plan_session_id", s.id("session")),
        ("state", "open".into()),
        ("raised_by", "agent".into()),
        ("agent_id", s.id("sage")),
        ("source_message_id", s.id("reply")),
        ("current_revision", 1i64.into()),
        CREATED,
        UPDATED,
    ];
    row.extend(set);
    let row = RowChange::insert("decision", [("id", (&id).into())], row);
    let event = NewEvent::new(Actor::System, "test.added", "decision", &id).row(row);
    let event = decision_says(s, event, &id, 1, texts);
    s.tx.append(event).expect("appends");
}

fn every_decision(s: &mut Scene<'_, '_>) {
    let dropped = [
        "dropped question",
        "dropped reason",
        "dropped first answer",
        "dropped second answer",
    ];
    decision(
        s,
        "dropped decision",
        dropped,
        vec![("number", 3i64.into())],
    );
    let end = vec![("state", "dropped".into()), UPDATED];
    s.update("dropped decision", "decision", end);

    let thread = |s: &Scene<'_, '_>, number: i64| {
        vec![("number", number.into()), ("thread_id", s.id("thread"))]
    };
    let aside = ("set_aside_seq", Value::SEQ);
    let decided = [
        "aside question",
        "aside reason",
        "aside first answer",
        "aside second answer",
    ];
    let row = thread(s, 4);
    decision(s, "aside decision", decided, row);
    let end = vec![
        ("state", "decided".into()),
        ("decided_position", 2i64.into()),
        ("decided_seq", Value::SEQ),
        aside.clone(),
        UPDATED,
    ];
    s.update("aside decision", "decision", end);
    let let_go = [
        "let go question",
        "let go reason",
        "let go first answer",
        "let go second answer",
    ];
    let row = thread(s, 5);
    decision(s, "let go decision", let_go, row);
    let end = vec![("state", "dropped".into()), aside, UPDATED];
    s.update("let go decision", "decision", end);

    let purged = [
        "purged question",
        "purged reason",
        "purged first answer",
        "purged second answer",
    ];
    decision(s, "purged decision", purged, vec![("number", 6i64.into())]);
    let end = vec![("state", "dropped".into()), UPDATED];
    s.update("purged decision", "decision", end);
    let texts = s.world.contents(&purged);
    s.tx.purge(Actor::User, &texts).expect("purges");
}

fn decisions(s: &mut Scene<'_, '_>) {
    let first = [
        "decision first question",
        "decision first reason",
        "decision first answer",
        "decision second answer",
    ];
    decision(s, "decision", first, vec![("number", 1i64.into())]);
    let open = [
        "open question",
        "open reason",
        "open first answer",
        "open second answer",
    ];
    let in_thread = vec![("number", 2i64.into()), ("thread_id", s.id("thread"))];
    decision(s, "open decision", open, in_thread);
    let block = vec![
        ("message_id", s.id("reply")),
        ("outcome", "raised".into()),
        ("decision_id", s.id("decision")),
        CREATED,
    ];
    s.link("decision_block", block);

    // The user has other words for it, and chooses.
    let id = s.world.id("decision").clone();
    let now = RowChange::update(
        "decision",
        [("id", (&id).into())],
        [("current_revision", 2i64.into()), UPDATED],
    );
    let event = NewEvent::new(Actor::User, "test.edited", "decision", &id).row(now);
    let other = [
        "decision question",
        "decision reason",
        "decision chosen answer",
        "decision other answer",
    ];
    let event = decision_says(s, event, &id, 2, other);
    s.tx.append(event).expect("appends");
    let decided = vec![
        ("state", "decided".into()),
        ("decided_position", 1i64.into()),
        ("decided_seq", Value::SEQ),
        UPDATED,
    ];
    s.update("decision", "decision", decided);

    // The engine leaves the message itself empty. Here it has something to find.
    let body = s.text("told", ContentKind::MESSAGE);
    let told = vec![
        ("session_id", s.id("session")),
        ("kind", "decision".into()),
        ("author", "system".into()),
        ("body_content_id", body),
        ("state", "complete".into()),
        CREATED,
        PLACED,
    ];
    s.add("told", "message", told);
    let of = |s: &Scene<'_, '_>| {
        vec![
            ("decision_id", s.id("decision")),
            ("revision", 2i64.into()),
            ("position", 1i64.into()),
            CREATED,
        ]
    };
    let mut told = of(s);
    told.extend([
        ("message_id", s.id("told")),
        ("said", "decided".into()),
        ("template", 1i64.into()),
    ]);
    s.link("decision_told", told);
    let mut asked = of(s);
    asked.extend([
        ("coding_run_id", s.id("run")),
        ("state_then", "decided".into()),
    ]);
    s.link("decision_asked", asked);
}

const DOCUMENT: ContentKind = ContentKind("plan_document");

/// A version of the document: its two texts, whatever else is in its row, and its
/// runs as (from line, lines, written in).
fn document_says(
    s: &mut Scene<'_, '_>,
    event: NewEvent,
    version: i64,
    (title, body): (Value, Value),
    set: Vec<Set>,
    runs: &[(i64, i64, i64)],
) -> NewEvent {
    let document = s.world.id("document").clone();
    let mut row = vec![
        ("document_id", (&document).into()),
        ("version", version.into()),
        ("title_content_id", title),
        ("body_content_id", body),
        CREATED,
    ];
    row.extend(set);
    let row = RowChange::insert("plan_document_version", [("id", (&Id::new()).into())], row);
    runs.iter()
        .fold(event.row(row), |event, &(from, lines, written_in)| {
            let key = [
                ("document_id", (&document).into()),
                ("version", version.into()),
                ("from_line", from.into()),
            ];
            let set = [("lines", lines.into()), ("written_in", written_in.into())];
            event.row(RowChange::insert("plan_document_run", key, set))
        })
}

fn documents(s: &mut Scene<'_, '_>) {
    let by_agent = |s: &Scene<'_, '_>| {
        vec![
            ("written_by", "agent".into()),
            ("agent_id", s.id("sage")),
            ("source_message_id", s.id("reply")),
            ("mark_read_web", true.into()),
        ]
    };
    let on = |s: &Scene<'_, '_>, version: i64| {
        RowChange::update(
            "plan_document",
            [("id", s.id("document"))],
            [("current_version", version.into()), UPDATED],
        )
    };
    let id = s.new_id("document");
    let event = |kind| NewEvent::new(Actor::Agent, kind, "plan_document", &id);
    let row = vec![
        ("project_id", s.id("project")),
        ("plan_session_id", s.id("session")),
        ("state", "active".into()),
        ("current_version", 1i64.into()),
        CREATED,
        UPDATED,
    ];
    let row = RowChange::insert("plan_document", [("id", (&id).into())], row);
    let title = s.text("document first title", ContentKind("plan_document_title"));
    let body = s.text("document first text", DOCUMENT);
    let texts = (title.clone(), body);
    let made = event("test.added").row(row);
    let made = document_says(s, made, 1, texts, by_agent(s), &[(1, 3, 1)]);
    s.tx.append(made).expect("appends");

    let body = s.text("document text", DOCUMENT);
    let saved = event("test.edited").row(on(s, 2));
    let user = vec![("written_by", "user".into())];
    let saved = document_says(s, saved, 2, (title, body), user, &[(1, 2, 1), (3, 1, 2)]);
    s.tx.append(saved).expect("appends");

    let proposed = |s: &mut Scene<'_, '_>, name, text, base: i64| {
        let mut set = vec![
            ("document_id", s.id("document")),
            ("base_version", base.into()),
            (
                "edits_content_id",
                s.text(text, ContentKind("plan_document_edits")),
            ),
            ("state", "waiting".into()),
            CREATED,
        ];
        set.extend(by_agent(s));
        s.add(name, "plan_document_proposal", set);
    };
    proposed(s, "taken proposal", "taken edits", 2);
    let title = s.text("document title", ContentKind("plan_document_title"));
    let body = s.text("document newest text", DOCUMENT);
    let mut set = by_agent(s);
    set.push(("proposal_id", s.id("taken proposal")));
    let taken = event("test.taken").row(on(s, 3));
    let taken = document_says(s, taken, 3, (title, body), set, &[(1, 2, 1), (3, 2, 3)]);
    let ended = RowChange::update(
        "plan_document_proposal",
        [("id", s.id("taken proposal"))],
        [
            ("state", "taken".into()),
            ("taken_as", 3i64.into()),
            ("ended_seq", Value::SEQ),
        ],
    );
    s.tx.append(taken.row(ended)).expect("appends");
    proposed(s, "waiting proposal", "waiting edits", 3);

    let seen = RowChange::upsert(
        "plan_document_seen",
        [("document_id", (&id).into())],
        [("seen_version", 3i64.into()), ("read_version", 2i64.into())],
    );
    s.tx.append(event("test.seen").row(seen)).expect("appends");
}

fn coding(s: &mut Scene<'_, '_>) {
    let cwd = s.text("run folder", ContentKind::PATH);
    let brief = s.text("brief", ContentKind::BRIEF);
    let (project, session) = (s.id("project"), s.id("session"));
    let tool_session = Value::token("0b8f3c1e-7a52-4c1d-9d5b-1f0e6a7b8c9d").expect("a token");
    s.add(
        "run",
        "coding_run",
        vec![
            ("project_id", project),
            ("session_id", session),
            ("tool", "claude".into()),
            ("tool_session_id", tool_session),
            ("cwd_content_id", cwd),
            ("brief_content_id", brief),
            ("state", "working".into()),
            CREATED,
            UPDATED,
        ],
    );
    let cwd = s.text("terminal folder", ContentKind::PATH);
    let (project, run) = (s.id("project"), s.id("run"));
    s.add(
        "terminal",
        "terminal",
        vec![
            ("project_id", project),
            ("coding_run_id", run),
            ("owner", "coding_run".into()),
            ("cwd_content_id", cwd),
            ("state", "running".into()),
            CREATED,
        ],
    );
    let base = s.text("build base ref", ContentKind::BRANCH);
    let name = s.text("build name", ContentKind::NAME);
    let path = s.text("build path", ContentKind::PATH);
    let branch = s.text("build branch", ContentKind::BRANCH);
    let (project, repository, run) = (s.id("project"), s.id("repository"), s.id("run"));
    s.add(
        "build worktree",
        "build_worktree",
        vec![
            ("project_id", project),
            ("coding_run_id", run),
            ("repository_id", repository),
            ("base_ref_content_id", base),
            ("base_commit", Value::commit(COMMIT).expect("a commit")),
            ("created_by_goober", true.into()),
            ("state", "ready".into()),
            ("name_content_id", name),
            ("path_content_id", path),
            ("branch_content_id", branch),
            CREATED,
            UPDATED,
        ],
    );
    let run = s.id("run");
    s.add(
        "attention",
        "attention",
        vec![
            ("kind", "needs_you".into()),
            ("entity_type", "coding_run".into()),
            ("entity_id", run),
            ("priority", 1i64.into()),
            CREATED,
        ],
    );
}

fn review(s: &mut Scene<'_, '_>) {
    let anchor = s.text_in("comment anchor", ContentKind::COMMENT_ANCHOR, |path| {
        format!(r#"{{"v":1,"path":"{path}","side":"new","start":3,"end":4,"blob":"{BLOB}"}}"#)
    });
    let quote = s.text("quoted line", ContentKind::COMMENT_QUOTE);
    let body = s.text("comment body", ContentKind::COMMENT_BODY);
    let workspace = s.id("workspace");
    s.add(
        "comment",
        "review_comment",
        vec![
            ("workspace_id", workspace),
            ("state", "draft".into()),
            ("anchor_status", "current".into()),
            ("anchor_content_id", anchor),
            ("quote_content_id", quote),
            ("body_content_id", body),
            CREATED,
        ],
    );
    let rendered = s.text("rendered send", ContentKind::RENDERED_SEND);
    let (session, thread) = (s.id("session"), s.id("thread"));
    s.add(
        "send",
        "review_send",
        vec![
            ("target_kind", "chat".into()),
            ("sent_via", "chat".into()),
            ("session_id", session),
            ("thread_id", thread),
            ("state", "sent".into()),
            ("rendered_content_id", rendered),
            CREATED,
            ("sent_seq", Value::SEQ),
        ],
    );
    let key = vec![("send_id", s.id("send")), ("comment_id", s.id("comment"))];
    s.link("review_send_comment", key);
}

fn settings(s: &mut Scene<'_, '_>) {
    let mut put = |key: &'static str, set: Vec<Set>| {
        let event = NewEvent::new(Actor::User, "setting.changed", "setting", key)
            .row(RowChange::upsert("setting", [("key", key.into())], set));
        s.tx.append(event).expect("appends");
    };
    put("look.size", vec![("value", 14i64.into()), UPDATED]);
    put(
        "look.size",
        vec![("value", Value::real(14.1).expect("finite")), UPDATED],
    );
    put("look.palette", vec![("value", "charcoal".into()), UPDATED]);
    let root = s.text("setting text", ContentKind::SETTING);
    let event = NewEvent::new(Actor::User, "setting.changed", "setting", "workspaces_root").row(
        RowChange::upsert(
            "setting",
            [("key", "workspaces_root".into())],
            [("value_content_id", root.clone()), UPDATED],
        ),
    );
    s.tx.append(event).expect("appends");
    s.add(
        "setting change",
        "setting_change",
        vec![
            ("key", "workspaces_root".into()),
            ("new_content_id", root),
            ("actor", "user".into()),
            ("seq", Value::SEQ),
        ],
    );
}

fn assistant(s: &mut Scene<'_, '_>) {
    s.add(
        "assistant session",
        "session",
        vec![("kind", "assistant".into()), CREATED, UPDATED],
    );
    let args = s.text("assistant arguments", ContentKind::ASSISTANT_ARGS);
    let result = s.text("assistant result", ContentKind::ASSISTANT_RESULT);
    let session = s.id("assistant session");
    s.add(
        "card action",
        "assistant_action",
        vec![
            ("session_id", session),
            ("principal", "assistant".into()),
            ("tool", "rename".into()),
            ("group_id", "tidy".into()),
            ("tier", "card".into()),
            ("args_content_id", args.clone()),
            ("state", "executed".into()),
            ("result_content_id", result),
            CREATED,
            ("resolved_seq", Value::SEQ),
        ],
    );
    let card = s.text("assistant card", ContentKind::ASSISTANT_CARD);
    let action = s.id("card action");
    s.add(
        "approval",
        "assistant_approval",
        vec![
            ("action_id", action),
            ("args_content_id", args),
            ("card_content_id", card),
            ("state", "used".into()),
            ("expires_at", Value::NOW),
            ("used_seq", Value::SEQ),
        ],
    );
    let name = s.text("tool name", ContentKind::NAME);
    s.add(
        "pairing",
        "mcp_pairing",
        vec![
            ("team_id", Value::token("AB12CD34EF").expect("a token")),
            (
                "signing_identifier",
                Value::token("com.example.tool").expect("a token"),
            ),
            ("name_content_id", name),
            ("tier", "look".into()),
            ("project_scope", "some".into()),
            ("state", "active".into()),
            CREATED,
        ],
    );
    let key = vec![
        ("pairing_id", s.id("pairing")),
        ("project_id", s.id("project")),
    ];
    s.link("mcp_pairing_project", key);
    let name = s.text("refused tool name", ContentKind::NAME);
    s.add(
        "attempt",
        "mcp_attempt",
        vec![
            ("seq", Value::SEQ),
            ("name_content_id", name),
            ("reason", "off".into()),
        ],
    );
    let args = s.text("read arguments", ContentKind::ASSISTANT_ARGS);
    let pairing = s.id("pairing");
    s.add(
        "read action",
        "assistant_action",
        vec![
            ("principal", "mcp".into()),
            ("pairing_id", pairing),
            ("tool", "get_session".into()),
            ("group_id", "find".into()),
            ("tier", "read".into()),
            ("args_content_id", args),
            ("state", "executed".into()),
            ("result_count", 1i64.into()),
            CREATED,
        ],
    );
    let key = vec![
        ("action_id", s.id("read action")),
        ("kind", "message".into()),
        ("ref_id", s.id("message")),
    ];
    s.link("assistant_action_ref", key);
}
