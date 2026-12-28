//! Conversations in a project. What is said in them is another service's
//! business.

use std::collections::{BTreeMap, BTreeSet};

use goober_protocol::workspace::{
    CreateSession, Limits, ListSessions, Page, RenameSession, Session, SessionState, Versioned,
};
use goober_store::{Actor, ContentKind, Id, NewEvent, Row, RowChange, Value, WriteTx};
use serde_json::json;

use super::agents::{check_list, choose_lead, member_rows};
use super::error::not_found;
use super::rows::{Window, content_id, id, ids, same, text, versioned};
use super::{Rows, Workspace, WorkspaceError, profile, projects, words};
use crate::connection::AppOrigin;
use crate::services::decisions;

/// Whether an answer says how the user began a session or a thread that has no
/// title. That is something they said, so whoever is given titles is not given
/// this. Only the app is, which proves itself with an [`AppOrigin`].
#[derive(Clone, Copy)]
pub(in crate::services) struct FirstWords(bool);

impl FirstWords {
    pub(in crate::services) const UNTOLD: Self = Self(false);
    /// So that a test of what is not told can show that it would see it.
    #[cfg(test)]
    pub(in crate::services) const TOLD: Self = Self(true);

    pub(in crate::services) fn for_app(_: &AppOrigin) -> Self {
        Self(true)
    }

    pub(in crate::services) fn is_told(self) -> bool {
        self.0
    }
}

/// A column with the first text of the user in a line that is still there: one
/// that was purged has no content row. Null when the line has a title. The three
/// are columns: that title, the session, and the thread, or `NULL` for the main
/// line.
///
/// A message that waits for its turn has no place yet, so it only counts when no
/// other does. The index on the places finds the first one without a look at the
/// rest, however long the conversation is. 400 characters are enough for the
/// first words, whatever is in front of them.
pub(in crate::services) fn said(title: &str, session: &str, thread: &str) -> String {
    let first = |place: &str, order: &str| {
        format!(
            "(SELECT substr(c.body, 1, 400) FROM message AS m
                JOIN content AS c ON c.id = m.body_content_id
              WHERE m.session_id = {session} AND m.thread_id IS {thread}
                AND m.placed_seq {place} AND m.kind = 'chat' AND m.author = 'user'
              ORDER BY m.{order} LIMIT 1)"
        )
    };
    format!(
        "CASE WHEN {title} IS NULL THEN coalesce({}, {}) END",
        first("IS NOT NULL", "placed_seq"),
        first("IS NULL", "created_seq")
    )
}

fn said_in_main_line() -> String {
    said("s.title_content_id", "s.id", "NULL")
}

/// What all agents are mentioned by, with which people begin to write.
const HANDLES: &str = "(SELECT json_group_array(handle) FROM agent WHERE handle IS NOT NULL)";

/// The event that made it comes before what was said. The assistant's own
/// conversation is not one of these.
fn select(first_words: FirstWords) -> String {
    let said = if first_words.is_told() {
        said_in_main_line()
    } else {
        "NULL".to_owned()
    };
    format!(
        "SELECT s.id, s.project_id, s.title_content_id, t.body, s.state,
           (SELECT json_group_array(m.agent_id ORDER BY m.position) FROM session_agent AS m
            WHERE m.session_id = s.id),
           s.lead_agent_id, e.ts, s.created_seq, {said}, {HANDLES}
         FROM session AS s
           JOIN events AS e ON e.seq = s.created_seq
           LEFT JOIN content AS t ON t.id = s.title_content_id
         WHERE s.kind = 'chat'"
    )
}

/// How the user began, without the agents that it is for. The two are columns.
fn begun(row: &Row<'_>, said: usize, handles: usize) -> rusqlite::Result<Option<String>> {
    let said: Option<String> = row.get(said)?;
    said.map_or(Ok(None), |said| {
        Ok(words::first_words(&said, &ids(row, handles)?))
    })
}

fn session(row: &Row<'_>) -> rusqlite::Result<Session> {
    Ok(Session {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: text(row, 2, 3)?,
        first_words: begun(row, 9, 10)?,
        state: row.get(4)?,
        agents: ids(row, 5)?,
        lead: row.get(6)?,
        created_at: row.get(7)?,
    })
}

impl Workspace {
    pub async fn session(&self, id: String) -> Result<Versioned<Session>, WorkspaceError> {
        let told = self.first_words;
        self.read(move |r| versioned(r, look_up(r, &id, told)?.1))
            .await
    }

    /// Closed and archived ones too, newest first.
    pub async fn sessions(&self, params: ListSessions) -> Result<Page<Session>, WorkspaceError> {
        let window = Window::new(params.after, params.limit);
        let select = select(self.first_words);
        self.read(move |r| {
            let sql = format!(
                "{select} AND s.created_seq < ?1 AND (?3 IS NULL OR s.project_id = ?3)
                 ORDER BY s.created_seq DESC LIMIT ?2"
            );
            let project = params.project_id;
            let found = r.rows(&sql, (window.before(), window.rows(), project), |row| {
                Ok((row.get(8)?, session(row)?))
            })?;
            window.page(r, found)
        })
        .await
    }

    /// How these sessions began, those that have no title. Nothing, for whoever
    /// is not told that.
    pub(in crate::services) async fn first_words(
        &self,
        sessions: BTreeSet<String>,
    ) -> Result<BTreeMap<String, String>, WorkspaceError> {
        if !self.first_words.is_told() || sessions.is_empty() {
            return Ok(BTreeMap::new());
        }
        self.read(move |r| {
            let sql = format!(
                "SELECT s.id, {}, {HANDLES} FROM session AS s
                 WHERE s.kind = 'chat' AND s.id IN (SELECT value FROM json_each(?1))",
                said_in_main_line()
            );
            let known = r.rows(&sql, [json!(sessions).to_string()], |row| {
                Ok((row.get::<_, String>(0)?, begun(row, 1, 2)?))
            })?;
            let known = known.into_iter().filter_map(|(id, said)| Some((id, said?)));
            Ok(known.collect())
        })
        .await
    }

    pub async fn create_session(
        &self,
        actor: Actor,
        params: CreateSession,
    ) -> Result<Versioned<Session>, WorkspaceError> {
        let done = self.write(move |tx| create(tx, actor, &params)).await?;
        Ok(done.value)
    }

    pub async fn rename_session(
        &self,
        actor: Actor,
        params: RenameSession,
    ) -> Result<Versioned<Session>, WorkspaceError> {
        let told = self.first_words;
        let done = self
            .write(move |tx| {
                let id = rename(tx, actor, &params)?;
                answer(tx, &id, told)
            })
            .await?;
        Ok(done.value)
    }

    pub async fn close_session(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<Session>, WorkspaceError> {
        let told = self.first_words;
        let done = self
            .write(move |tx| {
                let (id, now) = find(tx, &id)?;
                if now.state == SessionState::Open.as_str() {
                    close(tx, actor, &id, &now)?;
                }
                answer(tx, &id, told)
            })
            .await?;
        Ok(done.value)
    }

    /// Closes it first if it is open, so that the log has an end for every
    /// session.
    pub async fn archive_session(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<Session>, WorkspaceError> {
        let told = self.first_words;
        let done = self
            .write(move |tx| {
                let (id, now) = find(tx, &id)?;
                if now.state == SessionState::Open.as_str() {
                    close(tx, actor, &id, &now)?;
                }
                if now.state != SessionState::Archived.as_str() {
                    let archived = [
                        ("state", SessionState::Archived.as_str().into()),
                        ("updated_seq", Value::SEQ),
                    ];
                    let row = RowChange::update("session", [("id", (&id).into())], archived);
                    tx.append(NewEvent::new(actor, "session.archived", "session", &id).row(row))?;
                }
                answer(tx, &id, told)
            })
            .await?;
        Ok(done.value)
    }

    /// Go on with a closed or archived session. It keeps its agents and the
    /// text about the user that it started with.
    pub async fn reopen_session(
        &self,
        actor: Actor,
        id: String,
    ) -> Result<Versioned<Session>, WorkspaceError> {
        let told = self.first_words;
        let done = self
            .write(move |tx| {
                let (id, now) = find(tx, &id)?;
                if now.state != SessionState::Open.as_str() {
                    let (project, its) = projects::find(tx, &now.project_id)?;
                    projects::check_open(&its)?;
                    let open = [
                        ("state", SessionState::Open.as_str().into()),
                        ("closed_seq", Value::NULL),
                        ("updated_seq", Value::SEQ),
                    ];
                    let row = RowChange::update("session", [("id", (&id).into())], open);
                    let event = NewEvent::new(actor, "session.reopened", "session", &id);
                    tx.append(event.data("project_id", &project).row(row))?;
                    // Its agents hear what was decided while it was closed.
                    decisions::deliver(tx, &id)?;
                }
                answer(tx, &id, told)
            })
            .await?;
        Ok(done.value)
    }
}

/// For a command that decides something. No decision needs the first words.
pub(in crate::services) fn find(
    db: &impl Rows,
    text_id: &str,
) -> Result<(Id, Session), WorkspaceError> {
    look_up(db, text_id, FirstWords::UNTOLD)
}

fn look_up(
    db: &impl Rows,
    text_id: &str,
    told: FirstWords,
) -> Result<(Id, Session), WorkspaceError> {
    let id = id(text_id).ok_or_else(|| not_found("session"))?;
    let sql = format!("{} AND s.id = ?1", select(told));
    let found = db.one(&sql, [id.as_str()], session)?;
    let found = found.ok_or_else(|| not_found("session"))?;
    Ok((id, found))
}

pub(super) fn answer(
    tx: &WriteTx<'_>,
    id: &Id,
    told: FirstWords,
) -> Result<Versioned<Session>, WorkspaceError> {
    versioned(tx, look_up(tx, id.as_str(), told)?.1)
}

/// Also as part of another command, such as one that puts a note in it.
pub(in crate::services) fn create(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: &CreateSession,
) -> Result<Versioned<Session>, WorkspaceError> {
    let title = params.title.as_deref().unwrap_or_default();
    let title = words::short("title", title, Limits::TITLE)?;
    let (project, now) = projects::find(tx, &params.project_id)?;
    projects::check_open(&now)?;

    let agents = match &params.agents {
        // An empty list is a choice: work with a coding tool needs nobody, and
        // somebody can join later.
        Some(agents) => check_list(tx, agents, &[])?,
        None => {
            let usual = usual_agents(tx, &project)?;
            if usual.is_empty() {
                return Err(WorkspaceError::refused(
                    "agents_required",
                    "agents: the channel and the project have none, so say who takes part, or \
                     give an empty list for a session without any",
                ));
            }
            usual
        }
    };
    let lead = match &params.lead {
        Some(lead) => choose_lead(&agents, Some(lead))?,
        None => {
            let usual = tx.one(
                "SELECT c.lead_agent_id FROM project AS p JOIN channel AS c ON c.id = p.channel_id
                 WHERE p.id = ?1",
                [project.as_str()],
                |row| row.get::<_, Option<String>>(0),
            )?;
            let usual = usual.flatten();
            let usual = usual.filter(|lead| agents.iter().any(|agent| agent.as_str() == lead));
            choose_lead(&agents, usual.as_deref())?
        }
    };
    // The id of the text and not a copy of it. Content never changes, so this
    // is the text as it is now, whatever the user writes later.
    let profile = profile::about(tx)?;

    let id = Id::new();
    let title = title.map(|title| tx.text(ContentKind::TITLE, title));
    let mut event = NewEvent::new(actor, "session.created", "session", &id)
        .data("project_id", &project)
        .data("agent_ids", Value::ids(&agents))
        .data("lead_agent_id", lead.as_ref())
        .row(RowChange::insert(
            "session",
            [("id", (&id).into())],
            [
                ("project_id", (&project).into()),
                ("kind", "chat".into()),
                ("title_content_id", title.as_ref().into()),
                ("lead_agent_id", lead.as_ref().into()),
                ("profile_content_id", profile.as_ref().into()),
                ("state", SessionState::Open.as_str().into()),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ],
        ));
    for row in member_rows("session_agent", "session_id", &id, &agents) {
        event = event.row(row);
    }
    tx.append(event)?;
    // Nothing was said in it yet.
    answer(tx, &id, FirstWords::UNTOLD)
}

/// The agents of the channel, and then those that are only in this project,
/// without the archived ones.
fn usual_agents(tx: &WriteTx<'_>, project: &Id) -> Result<Vec<Id>, WorkspaceError> {
    let agents = tx.rows(
        "SELECT a.id FROM agent AS a JOIN (
           SELECT m.agent_id, 0 AS part, m.position FROM project AS p
             JOIN channel_member AS m ON m.channel_id = p.channel_id WHERE p.id = ?1
           UNION ALL SELECT agent_id, 1, rowid FROM project_agent WHERE project_id = ?1
         ) AS u ON u.agent_id = a.id
         WHERE a.archived = 0
         GROUP BY a.id ORDER BY min(u.part), min(u.position) LIMIT ?2",
        (project.as_str(), Limits::AGENTS as i64),
        |row| row.get::<_, String>(0),
    )?;
    Ok(agents
        .iter()
        .map(|agent| Id::parse(agent))
        .collect::<Result<_, _>>()?)
}

fn close(tx: &mut WriteTx<'_>, actor: Actor, id: &Id, now: &Session) -> Result<(), WorkspaceError> {
    let project = Id::parse(&now.project_id)?;
    tx.append(
        NewEvent::new(actor, "session.closed", "session", id)
            .data("project_id", &project)
            .row(RowChange::update(
                "session",
                [("id", id.into())],
                [
                    ("state", SessionState::Closed.as_str().into()),
                    ("closed_seq", Value::SEQ),
                    ("updated_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}

fn rename(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    params: &RenameSession,
) -> Result<Id, WorkspaceError> {
    let new = words::short("title", &params.title, Limits::TITLE)?;
    let (id, now) = find(tx, &params.id)?;
    if !same(now.title.as_ref(), new.as_deref()) {
        let old = content_id(
            tx,
            "SELECT title_content_id FROM session WHERE id = ?1",
            [id.as_str()],
        )?;
        let new = new.map(|new| tx.text(ContentKind::TITLE, new));
        tx.append(
            NewEvent::new(actor, "session.renamed", "session", &id)
                .data("title_content_id", new.as_ref())
                .data("previous_title_content_id", old.as_ref())
                .row(RowChange::update(
                    "session",
                    [("id", (&id).into())],
                    [
                        ("title_content_id", new.as_ref().into()),
                        ("updated_seq", Value::SEQ),
                    ],
                )),
        )?;
    }
    Ok(id)
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
