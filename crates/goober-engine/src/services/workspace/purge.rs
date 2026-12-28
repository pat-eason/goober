//! Deleting text for good.
//!
//! The persona of an agent and the text about the user go with every version
//! there was of them. A session that started with such a text has the id of
//! that text and not a copy, so it goes there too, and the conversation goes on
//! without it.
//!
//! Of a project it is every text that says what the project is called and where it is:
//! its names, its purpose, and the names, paths and branches of its workspace
//! and build worktrees, the folders its runs and terminals worked in, what its
//! terminals are called, the paths of the files that were open in tabs, the
//! comments on its files with the messages in which agents got them, and the
//! titles of the threads that reviews opened, which are made from a branch name.
//! Texts that were replaced by newer ones
//! count as well. Its list of tasks goes too, with everything that was ever on
//! it, and so do its decisions with the messages that told agents of them, and its
//! plan documents with every version.
//!
//! What people and agents wrote in its sessions stays. Somebody who wants to
//! forget where a project was has not asked for that, it cannot be undone, and
//! any of it can repeat the project's name. So the answer says how much there
//! is.

use std::collections::BTreeSet;

use goober_protocol::workspace::{
    Kept, Project, ProjectPurge, ProjectState, TextPurge, Versioned, WorkspaceState,
};
use goober_store::{
    Actor, ContentId, ContentKind, Id, LayoutPlace, NewEvent, PurgeOutcome, RowChange, SearchDoc,
    StoreError, Value, WriteTx,
};
use serde_json::json;

use super::rows::versioned;
use super::{Rows, Workspace, WorkspaceError, projects, run_titles};
use crate::services::chat::{Chat, purge_told};
use crate::services::decisions::{self, Origin};
use crate::services::{plan_documents, review};

impl Workspace {
    /// Only for a closed project. Doing it again is fine, and tells whether an
    /// earlier purge has finished by now.
    ///
    /// The conversations of its sessions show what was decided, and `chat` knows
    /// whether somebody is writing in one of them.
    pub async fn purge_project(
        &self,
        actor: Actor,
        chat: &Chat,
        id: String,
    ) -> Result<Versioned<ProjectPurge>, WorkspaceError> {
        if let Some(provisioner) = self.inner.worktrees.get() {
            let text = id.clone();
            let workspace = self.read(move |r| {
                let (_, now) = projects::find(r, &text)?;
                check_closed(&now)?;
                Ok(Id::parse(&now.workspace.id)?)
            });
            provisioner.let_go(workspace.await?).await?;
        }
        let _no_drafts = chat.hold_drafts();
        let chat = chat.clone();
        let done = self.write(move |tx| purge(tx, &chat, actor, &id)).await?;
        let TextPurge {
            finished,
            blocked_by,
        } = outcome(done.purge);
        let Versioned { seq, value: kept } = done.value;
        Ok(Versioned {
            seq,
            value: ProjectPurge {
                finished,
                blocked_by,
                kept,
            },
        })
    }

    /// Run a command that purges, and say whether the purge is done.
    pub(super) async fn purge_texts(
        &self,
        job: impl FnOnce(&mut WriteTx<'_>) -> Result<(), WorkspaceError> + Send + 'static,
    ) -> Result<Versioned<TextPurge>, WorkspaceError> {
        let done = self.write(move |tx| {
            job(tx)?;
            versioned(tx, ())
        });
        let done = done.await?;
        Ok(Versioned {
            seq: done.value.seq,
            value: outcome(done.purge),
        })
    }
}

/// What the client is told about a purge.
pub(in crate::services) fn outcome(purge: Option<PurgeOutcome>) -> TextPurge {
    report(purge);
    // A purge that the store says nothing about is not a finished one.
    let blocked_by = match purge {
        Some(PurgeOutcome::Finished) => None,
        Some(PurgeOutcome::NotFinished(why)) => Some(why.code().to_owned()),
        None => Some("unknown".to_owned()),
    };
    TextPurge {
        finished: blocked_by.is_none(),
        blocked_by,
    }
}

/// Leave a trace of a purge that has not reached every file yet.
pub(in crate::services) fn report(outcome: Option<PurgeOutcome>) {
    if let Some(PurgeOutcome::NotFinished(why)) = outcome {
        tracing::warn!(why = why.code(), "a purge is not finished; trying again");
    }
}

fn check_closed(project: &Project) -> Result<(), WorkspaceError> {
    if project.state != ProjectState::Closed.as_str() {
        return Err(WorkspaceError::refused(
            "project_open",
            "only a closed project can be purged",
        ));
    }
    Ok(())
}

fn purge(
    tx: &mut WriteTx<'_>,
    chat: &Chat,
    actor: Actor,
    text_id: &str,
) -> Result<Versioned<Kept>, WorkspaceError> {
    let (project, now) = projects::find(tx, text_id)?;
    check_closed(&now)?;
    let asked = decisions::concerned(tx, &Origin::Project(&project))?.all();
    chat.check_quiet(tx, &decisions::told_of(tx, &asked, None)?)?;
    // Comments that agents have got are a message, and one text with it.
    let sent = review::messages_of(tx, &project)?;
    chat.check_quiet(tx, &sent)?;
    let mut texts = BTreeSet::new();
    purge_told(tx, actor, &sent, &mut texts)?;
    texts.extend(own_texts(tx, &project)?);
    texts.extend(run_titles::forget(tx, actor, &project)?);
    decisions::forget(tx, actor, &asked, &mut texts)?;
    let documents = plan_documents::purge::of_project(tx, &project)?;
    plan_documents::purge::forget(tx, actor, &documents, &mut texts)?;
    let trees = ids(
        tx,
        "SELECT id FROM build_worktree WHERE project_id = ?1",
        project.as_str(),
    )?;
    let workspace = Id::parse(&now.workspace.id)?;
    for scope in trees.iter().chain([&workspace]) {
        // The paths of files, which have no content row.
        tx.unindex_scope(SearchDoc::FILE, scope.as_str())?;
    }

    let forgotten = WorkspaceState::Forgotten.as_str();
    if !texts.is_empty() || now.workspace.state != forgotten || run_titles::can_come(tx, &project)?
    {
        let gone = || [("state", forgotten.into()), ("updated_seq", Value::SEQ)];
        let mut event = NewEvent::new(actor, "project.purged", "project", &project)
            .row(RowChange::update(
                "project",
                [("id", (&project).into())],
                [("updated_seq", Value::SEQ)],
            ))
            .row(RowChange::update(
                "workspace",
                [("id", (&workspace).into())],
                gone(),
            ));
        for tree in &trees {
            event = event.row(RowChange::update(
                "build_worktree",
                [("id", tree.into())],
                gone(),
            ));
        }
        tx.append(event)?;
    }
    // What was arranged for the session that it does not have yet. The sessions
    // that there are stay, and so do their tabs.
    tx.forget_work_layout(&LayoutPlace::New(project.clone()))?;
    tx.purge(actor, &texts)?;
    let kept = kept(tx, &project)?;
    versioned(tx, kept)
}

pub(super) fn ids(db: &impl Rows, sql: &str, of: &str) -> Result<Vec<Id>, StoreError> {
    let ids = db.rows(sql, [of], |row| row.get::<_, String>(0))?;
    ids.iter().map(|id| Id::parse(id)).collect()
}

/// A kind of row that can belong to a project: how to find those of project
/// `?1`, and the columns with text that goes when the project is purged.
struct Source {
    table: &'static str,
    of_project: &'static str,
    columns: &'static [&'static str],
}

/// A terminal or run that belongs to nobody here, but worked in a folder of the
/// project, knows its path too.
const SOURCES: [Source; 10] = [
    Source {
        // What the tasks say and ever said, with the suggestions.
        table: "task_version",
        of_project: "
            SELECT v.id FROM task_version AS v JOIN task AS t ON t.id = v.task_id
            WHERE t.project_id = ?1",
        columns: &[
            "title_content_id",
            "details_content_id",
            "acceptance_content_id",
        ],
    },
    Source {
        table: "project",
        of_project: "SELECT ?1",
        columns: &["name_content_id", "purpose_content_id"],
    },
    Source {
        table: "workspace",
        of_project: "SELECT id FROM workspace WHERE project_id = ?1",
        columns: &[
            "name_content_id",
            "path_content_id",
            "branch_content_id",
            "base_ref_content_id",
            "trash_content_id",
        ],
    },
    Source {
        table: "build_worktree",
        of_project: "SELECT id FROM build_worktree WHERE project_id = ?1",
        columns: &[
            "name_content_id",
            "path_content_id",
            "branch_content_id",
            "base_ref_content_id",
            "trash_content_id",
        ],
    },
    Source {
        table: "coding_run",
        of_project: "
            SELECT r.id FROM coding_run AS r WHERE r.project_id = ?1 OR EXISTS (
              SELECT 1 FROM (
                SELECT path FROM workspace WHERE project_id = ?1
                UNION ALL SELECT path FROM build_worktree WHERE project_id = ?1
              ) AS t WHERE r.cwd = t.path OR substr(r.cwd, 1, length(t.path) + 1) = t.path || '/')",
        columns: &["cwd_content_id", "title_content_id"],
    },
    Source {
        table: "terminal",
        of_project: "
            SELECT r.id FROM terminal AS r WHERE r.project_id = ?1
              OR r.coding_run_id IN (SELECT id FROM coding_run WHERE project_id = ?1)
              OR EXISTS (
              SELECT 1 FROM (
                SELECT path FROM workspace WHERE project_id = ?1
                UNION ALL SELECT path FROM build_worktree WHERE project_id = ?1
              ) AS t WHERE r.cwd = t.path OR substr(r.cwd, 1, length(t.path) + 1) = t.path || '/')",
        columns: &["cwd_content_id", "name_content_id"],
    },
    Source {
        // The files that were open in tabs.
        table: "work_layout_file",
        of_project: "
            SELECT f.id FROM work_layout_file AS f JOIN session AS s ON s.id = f.session_id
            WHERE s.project_id = ?1",
        columns: &["path_content_id"],
    },
    Source {
        table: "thread",
        of_project: "
            SELECT t.id FROM thread AS t JOIN session AS s ON s.id = t.session_id
            WHERE s.project_id = ?1 AND t.origin = 'review'",
        columns: &["title_content_id"],
    },
    Source {
        table: "review_comment",
        of_project: COMMENTS,
        columns: &["anchor_content_id", "quote_content_id", "body_content_id"],
    },
    Source {
        table: "review_send",
        // A note was sent without any comment.
        of_project: "
            SELECT id FROM review_send
            WHERE workspace_id IN (SELECT id FROM workspace WHERE project_id = ?1)
              OR build_worktree_id IN (SELECT id FROM build_worktree WHERE project_id = ?1)
            UNION
            SELECT send_id FROM review_send_comment WHERE comment_id IN (
              SELECT id FROM review_comment
              WHERE workspace_id IN (SELECT id FROM workspace WHERE project_id = ?1)
                OR build_worktree_id IN (SELECT id FROM build_worktree WHERE project_id = ?1))",
        columns: &["rendered_content_id", "brief_content_id"],
    },
];

const COMMENTS: &str = "
    SELECT id FROM review_comment
    WHERE workspace_id IN (SELECT id FROM workspace WHERE project_id = ?1)
      OR build_worktree_id IN (SELECT id FROM build_worktree WHERE project_id = ?1)";

/// The ids of every text that says what a project is called and where it is, as
/// far as there still is any.
pub(super) fn own_texts(
    db: &impl Rows,
    project: &Id,
) -> Result<BTreeSet<ContentId>, WorkspaceError> {
    let mut owners = BTreeSet::new();
    for source in &SOURCES {
        let ids = ids(db, source.of_project, project.as_str())?;
        for column in source.columns {
            owners.extend(ids.iter().map(|id| (source.table, *column, id.to_string())));
        }
    }
    let since = "SELECT created_seq FROM project WHERE id = ?1";
    let since = db.one(since, [project.as_str()], |row| row.get(0))?;
    texts_of(db, &owners, since.unwrap_or(0))
}

/// The ids of what one column of one row says and ever said, as far as there
/// still is any.
pub(in crate::services) fn every_text(
    db: &impl Rows,
    table: &'static str,
    id: &str,
    column: &'static str,
) -> Result<BTreeSet<ContentId>, WorkspaceError> {
    texts_of(db, &BTreeSet::from([(table, column, id.to_owned())]), 0)
}

/// A column with the id of a text, in the row with this id.
type Owner = (&'static str, &'static str, String);

/// The same for many columns. None of their rows was there before the event
/// `since`, or it says now what it said then.
fn texts_of(
    db: &impl Rows,
    owners: &BTreeSet<Owner>,
    since: i64,
) -> Result<BTreeSet<ContentId>, WorkspaceError> {
    let mut texts = BTreeSet::new();
    let columns = owners.iter().map(|(table, column, _)| (*table, *column));
    for (table, column) in columns.collect::<BTreeSet<_>>() {
        // What a row says now.
        let rows = owners.iter().filter(|it| (it.0, it.1) == (table, column));
        let rows: Vec<_> = rows.map(|(_, _, id)| id).collect();
        let sql = format!(
            "SELECT {column} FROM {table}
             WHERE id IN (SELECT value FROM json_each(?1))
               AND {column} IN (SELECT id FROM content)"
        );
        for id in db.rows(&sql, [json!(rows).to_string()], |row| {
            row.get::<_, String>(0)
        })? {
            texts.insert(ContentId::parse(&id)?);
        }
    }

    // What it said before. No row points at that text any more, but the event
    // that brought it still names the row and the column it was for. Messages
    // are left out because they are most of the table and never replaced.
    let list: BTreeSet<_> = owners.iter().map(|(_, _, id)| id).collect();
    let replaced = db.rows(
        "SELECT c.id, json_extract(r.value, '$.table'), s.key, json_extract(r.value, '$.key.id')
         FROM content AS c
           JOIN events AS e ON e.seq = c.created_seq
           JOIN json_each(e.payload, '$.rows') AS r
           JOIN json_each(r.value, '$.set') AS s
         WHERE c.created_seq >= ?1
           AND c.kind <> ?2
           AND s.value = c.id
           AND json_extract(r.value, '$.key.id') IN (SELECT value FROM json_each(?3))",
        (since, ContentKind::MESSAGE.0, json!(list).to_string()),
        |row| {
            let owner: (String, String, String) = (row.get(1)?, row.get(2)?, row.get(3)?);
            Ok((row.get::<_, String>(0)?, owner))
        },
    )?;
    for (id, (table, column, owner)) in replaced {
        if owners.contains(&(table.as_str(), column.as_str(), owner)) {
            texts.insert(ContentId::parse(&id)?);
        }
    }
    Ok(texts)
}

/// What is left of the project's sessions.
pub(super) fn kept(db: &impl Rows, project: &Id) -> Result<Kept, StoreError> {
    let count = |sql| {
        let count = db.one(sql, [project.as_str()], |row| row.get::<_, i64>(0))?;
        Ok::<_, StoreError>(count.unwrap_or(0).unsigned_abs())
    };
    Ok(Kept {
        titles: count(
            "SELECT count(*) FROM content WHERE id IN (
               SELECT title_content_id FROM session WHERE project_id = ?1
               UNION SELECT t.title_content_id FROM thread AS t
                 JOIN session AS s ON s.id = t.session_id WHERE s.project_id = ?1)",
        )?,
        messages: count(
            "SELECT count(*) FROM message AS m
               JOIN session AS s ON s.id = m.session_id
               JOIN content AS c ON c.id = m.body_content_id
             WHERE s.project_id = ?1",
        )?,
        briefs: count(
            "SELECT count(*) FROM coding_run AS r
               JOIN content AS c ON c.id = r.brief_content_id
             WHERE r.project_id = ?1",
        )?,
    })
}
