//! A small invented history that fills every projection table and puts a
//! different canary in every place where text can go.
// Each test file uses a part of this.
#![allow(dead_code, unused_imports)]

#[path = "../../src/testing.rs"]
pub mod testing;
pub mod watch;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, Store, StoreError, Value, WriteTx,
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
    let canaries = (0..80).map(|_| Canary::new()).collect();
    store
        .write(move |tx| {
            let mut scene = Scene {
                tx,
                canaries,
                world: World {
                    ids: BTreeMap::new(),
                    texts: BTreeMap::new(),
                },
            };
            people(&mut scene);
            projects(&mut scene);
            conversation(&mut scene);
            coding(&mut scene);
            review(&mut scene);
            settings(&mut scene);
            assistant(&mut scene);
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
