//! Rows that other services will write one day: what they know about a project
//! has to go with it when it is purged.

use std::collections::BTreeMap;

use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, RowChange, SearchDoc, Store, StoreError, Value,
    WriteTx,
};
use serde::Deserialize;
use serde_json::{Value as Json, json};

#[derive(Deserialize)]
pub struct Seed {
    /// Without one, only a repository and a terminal are made.
    project: Option<String>,
    #[serde(default)]
    session: Option<String>,
    /// What to write, by the names used below.
    texts: BTreeMap<String, String>,
}

type Set = (&'static str, Value);

const CREATED: Set = ("created_seq", Value::SEQ);
const UPDATED: Set = ("updated_seq", Value::SEQ);

struct Scene<'a, 'b> {
    tx: &'a mut WriteTx<'b>,
    texts: &'a BTreeMap<String, String>,
}

impl Scene<'_, '_> {
    fn text(&mut self, name: &str, kind: ContentKind) -> ContentId {
        let text = self.texts.get(name).map_or("something", String::as_str);
        self.tx.text(kind, text)
    }

    fn add(&mut self, table: &'static str, set: Vec<Set>) -> Result<Id, StoreError> {
        let id = Id::new();
        let row = RowChange::insert(table, [("id", (&id).into())], set);
        self.tx
            .append(NewEvent::new(Actor::System, "test.added", table, &id).row(row))?;
        Ok(id)
    }

    fn change(&mut self, table: &'static str, id: &Id, set: Vec<Set>) -> Result<(), StoreError> {
        let row = RowChange::update(table, [("id", id.into())], set);
        self.tx
            .append(NewEvent::new(Actor::System, "test.changed", table, id).row(row))?;
        Ok(())
    }
}

pub fn seed(store: &Store, params: Seed) -> Result<Json, StoreError> {
    let done = store.write(move |tx| {
        let mut scene = Scene {
            tx,
            texts: &params.texts,
        };
        let repository = repository(&mut scene)?;
        shell(&mut scene)?;
        if let Some(project) = params.project {
            let project = Id::parse(&project)?;
            around(&mut scene, &project, &repository)?;
            if let Some(session) = params.session {
                said(&mut scene, &project, &Id::parse(&session)?)?;
            }
        }
        Ok::<_, StoreError>(repository.to_string())
    })?;
    Ok(json!(done.value))
}

fn repository(s: &mut Scene<'_, '_>) -> Result<Id, StoreError> {
    let name = s.text("repository", ContentKind::NAME);
    let path = s.tx.text(ContentKind::PATH, "/somewhere");
    let common = s.tx.text(ContentKind::PATH, Id::new().to_string());
    s.add(
        "repository",
        vec![
            ("git_common_dir_content_id", (&common).into()),
            ("main_path_content_id", (&path).into()),
            ("name_content_id", (&name).into()),
            CREATED,
            UPDATED,
        ],
    )
}

/// A build worktree that was moved once, and a run with its terminal.
fn around(s: &mut Scene<'_, '_>, project: &Id, repository: &Id) -> Result<(), StoreError> {
    let name = s.text("build name", ContentKind::NAME);
    let path = s.text("earlier build path", ContentKind::PATH);
    let branch = s.text("earlier build branch", ContentKind::BRANCH);
    let base = s.text("build base", ContentKind::BRANCH);
    let build = s.add(
        "build_worktree",
        vec![
            ("project_id", project.into()),
            ("repository_id", repository.into()),
            ("base_ref_content_id", (&base).into()),
            ("base_commit", Value::commit(&"0123456789".repeat(4))?),
            ("created_by_goober", true.into()),
            ("state", "ready".into()),
            ("name_content_id", (&name).into()),
            ("path_content_id", (&path).into()),
            ("branch_content_id", (&branch).into()),
            CREATED,
            UPDATED,
        ],
    )?;
    let path = s.text("build path", ContentKind::PATH);
    let branch = s.text("build branch", ContentKind::BRANCH);
    let moved = vec![
        ("path_content_id", (&path).into()),
        ("branch_content_id", (&branch).into()),
        UPDATED,
    ];
    s.change("build_worktree", &build, moved)?;
    let trash = s.text("trash path", ContentKind::PATH);
    let trashed = vec![
        ("trash_content_id", (&trash).into()),
        ("state", "trashed".into()),
        UPDATED,
    ];
    s.change("build_worktree", &build, trashed)?;

    let cwd = s.text("run folder", ContentKind::PATH);
    let brief = s.text("brief", ContentKind::BRIEF);
    let run = s.add(
        "coding_run",
        vec![
            ("project_id", project.into()),
            ("tool", "claude".into()),
            ("cwd_content_id", (&cwd).into()),
            ("brief_content_id", (&brief).into()),
            ("state", "ended".into()),
            CREATED,
            UPDATED,
        ],
    )?;
    let cwd = s.text("terminal folder", ContentKind::PATH);
    s.add(
        "terminal",
        vec![
            ("coding_run_id", (&run).into()),
            ("owner", "coding_run".into()),
            ("cwd_content_id", (&cwd).into()),
            ("state", "exited".into()),
            CREATED,
        ],
    )?;
    Ok(())
}

/// A terminal that belongs to no project.
fn shell(s: &mut Scene<'_, '_>) -> Result<(), StoreError> {
    let cwd = s.text("shell folder", ContentKind::PATH);
    s.add(
        "terminal",
        vec![
            ("owner", "shell".into()),
            ("cwd_content_id", (&cwd).into()),
            ("state", "exited".into()),
            CREATED,
        ],
    )?;
    Ok(())
}

/// A review of the project's files, with its thread, and an ordinary one.
fn said(s: &mut Scene<'_, '_>, project: &Id, session: &Id) -> Result<(), StoreError> {
    let workspace = s.tx.query(
        "SELECT id FROM workspace WHERE project_id = ?1",
        [project.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let workspace = Id::parse(&workspace[0])?;
    let title = s.text("earlier review title", ContentKind::TITLE);
    let review = s.add(
        "thread",
        vec![
            ("session_id", session.into()),
            ("title_content_id", (&title).into()),
            ("status", "open".into()),
            ("origin", "review".into()),
            CREATED,
            UPDATED,
        ],
    )?;
    let title = s.text("review title", ContentKind::TITLE);
    let renamed = vec![("title_content_id", (&title).into()), UPDATED];
    s.change("thread", &review, renamed)?;
    let title = s.text("thread title", ContentKind::TITLE);
    s.add(
        "thread",
        vec![
            ("session_id", session.into()),
            ("title_content_id", (&title).into()),
            ("status", "open".into()),
            CREATED,
            UPDATED,
        ],
    )?;
    let body = s.text("message", ContentKind::MESSAGE);
    s.add(
        "message",
        vec![
            ("session_id", session.into()),
            ("kind", "chat".into()),
            ("author", "user".into()),
            ("body_content_id", (&body).into()),
            ("state", "complete".into()),
            CREATED,
            ("placed_seq", Value::SEQ),
        ],
    )?;

    // The path of a file is in the search index and nowhere else.
    let file = s.texts.get("file").map_or("file", String::as_str);
    s.tx.index(&SearchDoc {
        kind: SearchDoc::FILE,
        ref_id: &format!("{workspace}/{file}"),
        scope_id: Some(workspace.as_str()),
        title_content_id: None,
        title: file,
        body_content_id: None,
        body: "",
    })?;

    let anchor = s.text("comment anchor", ContentKind::COMMENT_ANCHOR);
    let quote = s.text("comment quote", ContentKind::COMMENT_QUOTE);
    let draft = s.text("comment draft", ContentKind::COMMENT_BODY);
    let comment = s.add(
        "review_comment",
        vec![
            ("workspace_id", (&workspace).into()),
            ("state", "draft".into()),
            ("anchor_status", "current".into()),
            ("anchor_content_id", (&anchor).into()),
            ("quote_content_id", (&quote).into()),
            ("body_content_id", (&draft).into()),
            CREATED,
        ],
    )?;
    let body = s.text("comment", ContentKind::COMMENT_BODY);
    let edited = vec![("body_content_id", (&body).into())];
    s.change("review_comment", &comment, edited)?;
    let rendered = s.text("rendered comments", ContentKind::RENDERED_SEND);
    let send = s.add(
        "review_send",
        vec![
            ("target_kind", "chat".into()),
            ("sent_via", "chat".into()),
            ("state", "sent".into()),
            ("rendered_content_id", (&rendered).into()),
            CREATED,
            ("sent_seq", Value::SEQ),
        ],
    )?;
    let key = [
        ("send_id", (&send).into()),
        ("comment_id", (&comment).into()),
    ];
    s.tx.append(
        NewEvent::new(Actor::System, "test.added", "review_send", &send).row(RowChange::insert(
            "review_send_comment",
            key,
            [],
        )),
    )?;
    Ok(())
}
