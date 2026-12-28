//! A store with the index beside it, and a short way to write into it.
#![allow(dead_code, unused_imports)] // Each test file uses a part of this.

/// The invented history of the store's own tests. It has a different canary in
/// every place where a text can go.
#[path = "../../../goober-store/tests/common/mod.rs"]
pub mod history;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use goober_protocol::search::{MarkedText, SearchGroup, SearchHit, SearchKind};
use goober_search::{FilePlan, FileStep, Found, IndexSink, Query, Scope, search};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, PurgeOutcome, RowChange, Store, StoreError,
    StoreOptions, Value, WriteTx,
};
pub use history::{Canary, World, crash_copy, data_dir, database, raw, read_raw, seed};
use rusqlite::Connection;
use tempfile::TempDir;

pub type Set = (&'static str, Value);

/// What a column is set to.
pub enum To<'a> {
    Text(ContentKind, &'a str),
    Value(Value),
}

pub struct Desk {
    pub dir: TempDir,
    pub store: Store,
}

pub fn open(dir: &Path) -> Store {
    let options = StoreOptions {
        sinks: vec![Box::new(IndexSink)],
        ..StoreOptions::default()
    };
    Store::open_with(dir, options).expect("opens")
}

impl Desk {
    pub fn new() -> Self {
        let dir = data_dir();
        let store = open(dir.path());
        Self { dir, store }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Close it and open it again.
    pub fn reopen(self) -> Self {
        self.store.close().expect("closes");
        let store = open(self.dir.path());
        Self {
            dir: self.dir,
            store,
        }
    }

    /// One event that adds a row. Texts become content.
    pub fn add(&self, table: &'static str, set: Vec<(&'static str, To<'_>)>) -> Id {
        let id = Id::new();
        self.write(table, &id, set, true);
        id
    }

    pub fn change(&self, table: &'static str, id: &Id, set: Vec<(&'static str, To<'_>)>) {
        self.write(table, id, set, false);
    }

    fn write(&self, table: &'static str, id: &Id, set: Vec<(&'static str, To<'_>)>, new: bool) {
        let id = id.clone();
        let set: Vec<_> = set
            .into_iter()
            .map(|(column, to)| match to {
                To::Text(kind, text) => (column, Err((kind, text.to_owned()))),
                To::Value(value) => (column, Ok(value)),
            })
            .collect();
        let done = self.store.write(move |tx| {
            let mut values: Vec<Set> = set
                .into_iter()
                .map(|(column, to)| match to {
                    Ok(value) => (column, value),
                    Err((kind, text)) => (column, (&tx.text(kind, text)).into()),
                })
                .collect();
            let key = [("id", (&id).into())];
            let row = if new {
                values.push(("created_seq", Value::SEQ));
                if !["message", "burst"].contains(&table) {
                    values.push(("updated_seq", Value::SEQ));
                }
                RowChange::insert(table, key, values)
            } else {
                RowChange::update(table, key, values)
            };
            tx.append(NewEvent::new(Actor::User, "test.wrote", table, &id).row(row))
        });
        done.expect("writes");
    }

    pub fn agent(&self, handle: &str, name: &str) -> Id {
        self.add(
            "agent",
            vec![
                ("handle_content_id", To::Text(ContentKind::HANDLE, handle)),
                ("name_content_id", To::Text(ContentKind::NAME, name)),
                ("provider", To::Value("openai".into())),
                ("model", To::Value("a-model".into())),
            ],
        )
    }

    pub fn channel(&self, name: &str, purpose: &str) -> Id {
        self.add(
            "channel",
            vec![
                ("name_content_id", To::Text(ContentKind::NAME, name)),
                (
                    "purpose_content_id",
                    To::Text(ContentKind::PURPOSE, purpose),
                ),
                ("color", To::Value("rose".into())),
                ("icon", To::Value("leaf".into())),
            ],
        )
    }

    /// With the id of its workspace, a folder.
    pub fn project(&self, channel: &Id, name: &str, purpose: &str) -> (Id, Id) {
        let project = self.add(
            "project",
            vec![
                ("channel_id", To::Value(channel.into())),
                ("name_content_id", To::Text(ContentKind::NAME, name)),
                (
                    "purpose_content_id",
                    To::Text(ContentKind::PURPOSE, purpose),
                ),
                ("color", To::Value("mint".into())),
                ("icon", To::Value("rocket".into())),
            ],
        );
        let path = format!("/somewhere/{project}");
        let workspace = self.add(
            "workspace",
            vec![
                ("project_id", To::Value((&project).into())),
                ("kind", To::Value("folder".into())),
                ("created_by_goober", To::Value(false.into())),
                ("state", To::Value("ready".into())),
                ("name_content_id", To::Text(ContentKind::NAME, "folder")),
                ("path_content_id", To::Text(ContentKind::PATH, &path)),
            ],
        );
        (project, workspace)
    }

    /// Somewhere to talk.
    pub fn place(&self) -> Id {
        let channel = self.channel("Somewhere", "");
        self.project(&channel, "Something", "").0
    }

    pub fn session(&self, project: &Id, title: &str) -> Id {
        self.add(
            "session",
            vec![
                ("project_id", To::Value(project.into())),
                ("kind", To::Value("chat".into())),
                ("title_content_id", To::Text(ContentKind::TITLE, title)),
            ],
        )
    }

    pub fn thread(&self, session: &Id, title: &str) -> Id {
        self.add(
            "thread",
            vec![
                ("session_id", To::Value(session.into())),
                ("status", To::Value("open".into())),
                ("title_content_id", To::Text(ContentKind::TITLE, title)),
            ],
        )
    }

    pub fn message(&self, session: &Id, text: &str) -> Id {
        self.message_of_kind(session, "chat", text)
    }

    pub fn message_of_kind(&self, session: &Id, kind: &'static str, text: &str) -> Id {
        // Only Goober writes what tells of a decision.
        let author = if kind == "decision" { "system" } else { "user" };
        self.add(
            "message",
            vec![
                ("session_id", To::Value(session.into())),
                ("kind", To::Value(kind.into())),
                ("author", To::Value(author.into())),
                ("body_content_id", To::Text(ContentKind::MESSAGE, text)),
                ("state", To::Value("complete".into())),
                ("placed_seq", To::Value(Value::SEQ)),
            ],
        )
    }

    pub fn plan_document(&self, project: &Id, title: &str, text: &str) -> Id {
        let document = Id::new();
        let id = document.clone();
        let project = project.clone();
        self.version_of(document.clone(), 1, title, text, move |event| {
            let set: Vec<Set> = vec![
                ("project_id", (&project).into()),
                ("state", "active".into()),
                ("current_version", 1i64.into()),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ];
            event.row(RowChange::insert(
                "plan_document",
                [("id", (&id).into())],
                set,
            ))
        });
        document
    }

    /// It says something else now.
    pub fn plan_version(&self, document: &Id, title: &str, text: &str) {
        let next: i64 = raw(self.path())
            .query_row(
                "SELECT current_version + 1 FROM plan_document WHERE id = ?1",
                [document.as_str()],
                |row| row.get(0),
            )
            .expect("reads");
        let id = document.clone();
        self.version_of(document.clone(), next, title, text, move |event| {
            let set: Vec<Set> = vec![
                ("current_version", next.into()),
                ("updated_seq", Value::SEQ),
            ];
            event.row(RowChange::update(
                "plan_document",
                [("id", (&id).into())],
                set,
            ))
        });
    }

    fn version_of(
        &self,
        document: Id,
        version: i64,
        title: &str,
        text: &str,
        and: impl FnOnce(NewEvent) -> NewEvent + Send + 'static,
    ) {
        let (title, text) = (title.to_owned(), text.to_owned());
        let done = self.store.write(move |tx| {
            let title = tx.text(ContentKind("plan_document_title"), &title);
            let text = tx.text(ContentKind("plan_document"), &text);
            let set: Vec<Set> = vec![
                ("document_id", (&document).into()),
                ("version", version.into()),
                ("title_content_id", (&title).into()),
                ("body_content_id", (&text).into()),
                ("written_by", "user".into()),
                ("created_seq", Value::SEQ),
            ];
            let row =
                RowChange::insert("plan_document_version", [("id", (&Id::new()).into())], set);
            let event = NewEvent::new(Actor::User, "test.wrote", "plan_document", &document);
            tx.append(and(event).row(row))
        });
        done.expect("writes");
    }

    /// Delete what one column of one row says.
    pub fn purge(&self, table: &str, column: &str, id: &Id) {
        let sql = format!("SELECT {column} FROM {table} WHERE id = ?1");
        let content: String = raw(self.path())
            .query_row(&sql, [id.as_str()], |row| row.get(0))
            .expect("reads");
        let content = ContentId::parse(&content).expect("an id");
        let outcome = self.store.purge(Actor::User, &[content]).expect("purges");
        assert_eq!(outcome, PurgeOutcome::Finished);
    }

    pub fn files(&self, workspace: &Id, paths: &[&str]) -> (usize, usize) {
        let paths = paths.iter().map(|path| (*path).to_owned()).collect();
        let (step, files, left_out) = replace_files(&self.store, workspace, paths);
        assert_ne!(step, FileStep::Gone);
        (files, left_out)
    }

    pub fn find(&self, text: &str) -> Found {
        self.find_in(text, &SearchKind::ALL, Scope::Everything)
    }

    pub fn find_in(&self, text: &str, kinds: &[SearchKind], scope: Scope) -> Found {
        let query = Query {
            text: text.to_owned(),
            kinds: kinds.to_vec(),
            scope,
            limit: 20,
            near: None,
        };
        search(&self.store, &query).expect("searches")
    }

    /// What was found, each with its marks, as `kind: title | excerpt`.
    pub fn lines(&self, text: &str) -> Vec<String> {
        lines(&self.find(text))
    }
}

/// Carry out a whole plan.
pub fn replace_files(
    store: &Store,
    workspace: &Id,
    paths: Vec<String>,
) -> (FileStep, usize, usize) {
    let mut plan = store
        .read(|r| FilePlan::new(r, workspace, paths))
        .expect("plans");
    let counts = (plan.files, plan.left_out);
    loop {
        let done = store.write(move |tx| {
            let step = plan.step(tx)?;
            Ok::<_, StoreError>((step, plan))
        });
        let (step, rest) = done.expect("writes").value;
        plan = rest;
        if step != FileStep::More {
            return (step, counts.0, counts.1);
        }
    }
}

pub fn lines(found: &Found) -> Vec<String> {
    let hits = found.groups.iter().flat_map(|group| {
        let kind = group.kind.as_str();
        group.hits.iter().map(move |hit| {
            let shown = |text: &Option<MarkedText>| text.as_ref().map(marked);
            match (shown(&hit.title), shown(&hit.excerpt)) {
                (Some(title), Some(excerpt)) => format!("{kind}: {title} | {excerpt}"),
                (Some(title), None) => format!("{kind}: {title}"),
                (None, excerpt) => format!("{kind}: | {}", excerpt.unwrap_or_default()),
            }
        })
    });
    hits.collect()
}

/// A text with brackets around its marks, put there the way JavaScript would.
pub fn marked(text: &MarkedText) -> String {
    let units: Vec<u16> = text.text.encode_utf16().collect();
    let cut = |from: u32, to: u32| {
        let part = &units[from as usize..to as usize];
        String::from_utf16(part).expect("no half characters")
    };
    let (mut shown, mut place) = (String::new(), 0);
    for mark in &text.marks {
        assert!(place <= mark.start && mark.start < mark.end, "{text:?}");
        shown += &format!("{}[{}]", cut(place, mark.start), cut(mark.start, mark.end));
        place = mark.end;
    }
    shown + &cut(place, units.len() as u32)
}

pub fn group(found: &Found, kind: SearchKind) -> &[SearchHit] {
    let group = found.groups.iter().find(|group| group.kind == kind);
    group.map_or(&[], |group: &SearchGroup| &group.hits)
}

/// One word in one place of a document: kind, id, scope, column, position, word.
pub type Posting = (String, String, String, String, i64, String);

/// Everything the index knows, without the numbers it gives to documents.
pub fn postings(dir: &Path) -> BTreeSet<Posting> {
    let db = raw(dir);
    db.execute_batch(
        "INSERT INTO search_fts (search_fts) VALUES ('integrity-check');
         CREATE VIRTUAL TABLE temp.word USING fts5vocab (main, search_fts, instance);",
    )
    .expect("the index is sound");
    let alone: i64 = db
        .query_row(
            // Words of documents that are gone may still be waiting to be taken
            // out, and those are listed.
            "WITH known AS (SELECT id FROM search_doc UNION ALL SELECT id FROM search_gone)
             SELECT (SELECT count(*) FROM search_fts_docsize
                     WHERE id NOT IN (SELECT id FROM known))
                  + (SELECT count(*) FROM known
                     WHERE id NOT IN (SELECT id FROM search_fts_docsize))
                  + (SELECT count(*) FROM known WHERE id NOT IN (SELECT id FROM search_text))
                  + (SELECT count(*) FROM temp.word WHERE doc NOT IN (SELECT id FROM known))",
            [],
            |row| row.get(0),
        )
        .expect("counts");
    assert_eq!(alone, 0, "documents and words belong together");
    let mut words = db
        .prepare(
            "SELECT d.kind, d.ref_id, coalesce(d.scope_id, ''), w.col, w.\"offset\", w.term
             FROM temp.word AS w JOIN search_doc AS d ON d.id = w.doc",
        )
        .expect("prepares");
    let rows = words.query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    });
    rows.expect("runs").map(|row| row.expect("reads")).collect()
}

/// What the index has to know, worked out from the projections by other code
/// than the one that is tested. Only for texts that need no spaces put in, and
/// without files.
pub fn expected(dir: &Path) -> BTreeSet<Posting> {
    let db = raw(dir);
    db.execute_batch(
        "ATTACH ':memory:' AS other;
         CREATE TABLE other.doc (
           id INTEGER PRIMARY KEY, kind TEXT, ref_id TEXT, scope TEXT, title TEXT, body TEXT);
         CREATE VIRTUAL TABLE other.words USING fts5 (
           title, body, tokenize = 'unicode61 remove_diacritics 2');
         CREATE VIRTUAL TABLE temp.word USING fts5vocab (other, words, instance);",
    )
    .expect("attaches");
    let body_of = |id: &str| format!("(SELECT body FROM content WHERE id = {id})");
    let title = body_of("title_content_id");
    let name = body_of("name_content_id");
    let purpose = body_of("purpose_content_id");
    let handle = body_of("handle_content_id");
    let text = body_of("body_content_id");
    let project = "(SELECT project_id FROM session WHERE id = session_id)";
    let chats = "SELECT id FROM session WHERE kind = 'chat'";
    for select in [
        format!("SELECT 'agent', id, '', {name}, {handle} FROM agent"),
        format!("SELECT 'channel', id, id, {name}, {purpose} FROM channel"),
        format!("SELECT 'project', id, id, {name}, {purpose} FROM project"),
        format!("SELECT 'session', id, project_id, {title}, NULL FROM session WHERE kind = 'chat'"),
        format!(
            "SELECT 'thread', id, {project}, {title}, NULL FROM thread WHERE session_id IN ({chats})"
        ),
        format!(
            "SELECT 'message', id, {project}, NULL, substr({text}, 1, 4096) FROM message
             WHERE session_id IN ({chats})
               AND kind IN ('chat', 'merge', 'recap', 'handoff', 'review')"
        ),
        format!(
            "SELECT 'plan_document', d.id, d.project_id, {title}, {text} FROM plan_document AS d
               JOIN plan_document_version AS v ON v.document_id = d.id
             WHERE d.state <> 'purged' AND NOT EXISTS (SELECT 1 FROM plan_document_version
               WHERE document_id = d.id AND version > v.version)"
        ),
    ] {
        let sql = format!("INSERT INTO other.doc (kind, ref_id, scope, title, body) {select}");
        db.execute(&sql, []).expect("collects");
    }
    db.execute_batch(
        "INSERT INTO other.words (rowid, title, body) SELECT id, title, body FROM other.doc;",
    )
    .expect("indexes");
    let mut words = db
        .prepare(
            "SELECT d.kind, d.ref_id, d.scope, w.col, w.\"offset\", w.term
             FROM temp.word AS w JOIN other.doc AS d ON d.id = w.doc",
        )
        .expect("prepares");
    let rows = words.query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    });
    rows.expect("runs").map(|row| row.expect("reads")).collect()
}

/// Random enough for tests, and the same every time.
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % most as u64).expect("small")
    }

    pub fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}
