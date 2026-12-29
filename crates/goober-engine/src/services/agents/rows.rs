//! Coding runs in the database: which there are, where they work and what state
//! they are in. Never what they ask, say or do.

use goober_protocol::agents::{CodingRun, ListCodingRuns};
use goober_protocol::workspace::{Limits, Page, ProjectState, StoredText, Versioned};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, Row, RowChange, StoreError, Value, WriteTx,
};

use crate::services::workspace::{Rows, WorkspaceError, versioned};

use super::errand::Errand;
use super::going_on::Turns;

/// Those in which no program runs.
pub(super) const OVER: [&str; 3] = ["parked", "ended", "lost"];

/// For a query over runs `r`: those in none of these states.
pub(in crate::services) const GOES_ON: &str = "r.state NOT IN ('parked', 'ended', 'lost')";

/// For a query over runs `r` and events `e`: the events with which a run got
/// from one state to another. Others say that it still is in the same one, and
/// that less or more goes on beside it.
pub(in crate::services) const TURNS: &str = "e.entity_type = 'coding_run' AND e.entity_id = r.id
    AND e.kind IN ('coding_run.starting', 'coding_run.idle', 'coding_run.working',
      'coding_run.needs_you', 'coding_run.done', 'coding_run.working_background',
      'coding_run.errored', 'coding_run.unknown', 'coding_run.parked', 'coding_run.ended',
      'coding_run.lost')
    AND e.kind IS NOT 'coding_run.' || json_extract(e.payload, '$.data.was')";

/// For a query over runs `r`: the number of the event with which the state began
/// that it is in.
pub(in crate::services) fn began() -> String {
    format!(
        "coalesce((SELECT max(e.seq) FROM events AS e
           WHERE {TURNS} AND e.kind = 'coding_run.' || r.state), r.updated_seq)"
    )
}

/// The number of the event that made it comes last.
const RUN: &str = "
    SELECT r.id, r.project_id, r.session_id, r.tool, c.body, r.state,
      (SELECT t.id FROM terminal AS t WHERE t.coding_run_id = r.id
       ORDER BY t.created_seq DESC LIMIT 1),
      r.tool_session_id, made.ts, changed.ts, r.created_seq, r.tool_session_changed, said.body
    FROM coding_run AS r
      JOIN events AS made ON made.seq = r.created_seq
      JOIN events AS changed ON changed.seq = r.updated_seq
      LEFT JOIN content AS c ON c.id = r.cwd_content_id
      LEFT JOIN content AS said ON said.id = r.title_content_id";

/// A run, and the conversation it can go on with.
pub(super) struct Found {
    pub(super) run: CodingRun,
    pub(super) session: Option<String>,
}

fn found(row: &Row<'_>) -> rusqlite::Result<Found> {
    let session: Option<String> = row.get(7)?;
    Ok(Found {
        run: CodingRun {
            id: row.get(0)?,
            project_id: row.get(1)?,
            session_id: row.get(2)?,
            tool: row.get(3)?,
            folder: row
                .get::<_, Option<String>>(4)?
                .map_or(StoredText::Purged, StoredText::Text),
            state: row.get(5)?,
            terminal_id: row.get(6)?,
            can_resume: session.is_some(),
            session_changed: row.get::<_, Option<i64>>(11)?.is_some(),
            created_at: row.get(8)?,
            changed_at: row.get(9)?,
            last_title: row.get(12)?,
            live: None,
        },
        session,
    })
}

fn refused(code: &'static str, message: &'static str) -> WorkspaceError {
    WorkspaceError::refused(code, message)
}

pub(super) fn find(db: &impl Rows, id: &str) -> Result<Found, WorkspaceError> {
    let one = db.one(&format!("{RUN} WHERE r.id = ?1"), [id], found)?;
    one.ok_or_else(|| refused("coding_run_not_found", "there is no such coding run"))
}

pub(super) fn get(db: &impl Rows, id: &str) -> Result<Versioned<CodingRun>, WorkspaceError> {
    versioned(db, find(db, id)?.run)
}

/// The newest run with this tool, in any project.
pub(super) fn last_with(db: &impl Rows, tool: &str) -> Result<Option<Found>, WorkspaceError> {
    let sql = format!("{RUN} WHERE r.tool = ?1 ORDER BY r.created_seq DESC LIMIT 1");
    Ok(db.one(&sql, [tool], found)?)
}

/// Newest first.
pub(super) fn list(
    db: &impl Rows,
    params: &ListCodingRuns,
) -> Result<Page<CodingRun>, WorkspaceError> {
    let limit = params.limit.unwrap_or(Limits::PAGE).clamp(1, Limits::PAGE) as usize;
    let before = params
        .after
        .map_or(i64::MAX, |after| i64::try_from(after).unwrap_or(i64::MAX));
    let sql = format!(
        "{RUN} WHERE r.created_seq < ?1 AND (?3 IS NULL OR r.project_id = ?3)
         ORDER BY r.created_seq DESC LIMIT ?2"
    );
    // One more than go into the page, to know whether there is another.
    let rows = db.rows(
        &sql,
        (before, limit as i64 + 1, params.project_id.as_deref()),
        |row| Ok((row.get::<_, i64>(10)?, found(row)?.run)),
    )?;
    let more = rows.len() > limit;
    let last = rows.get(limit - 1).map(|(seq, _)| seq.unsigned_abs());
    let items = rows.into_iter().take(limit).map(|(_, it)| it).collect();
    let Versioned { seq, value: items } = versioned(db, items)?;
    Ok(Page {
        seq,
        next: last.filter(|_| more),
        items,
    })
}

/// Settle where a run works, and make sure that no other one works there if it
/// `has_text`. Then it changes files at once. Without one it does nothing until the
/// user types something, and how many of these they have in one folder is theirs to
/// say.
///
/// In the transaction that enters the run or says that it goes on. What removes
/// a workspace looks at the rows of runs in a transaction of its own, and so
/// does the next run: one of the two sees the other.
///
/// `folder` is a real path, and `itself` a run that is resumed.
pub(super) fn settle(
    db: &impl Rows,
    project: &str,
    folder: Option<&str>,
    itself: Option<&str>,
    has_text: bool,
) -> Result<(Id, String), WorkspaceError> {
    let at = place(db, project, folder)?;
    if has_text && at_work(db, project, &at.root, itself)?.is_some() {
        return Err(refused(
            "workspace_has_run",
            "a coding run is at work in this workspace already; park or end it first",
        ));
    }
    Ok((at.project, at.folder))
}

/// Where a run works.
pub(super) struct Place {
    pub(super) project: Id,
    /// The whole folder of the workspace or build worktree.
    pub(super) root: String,
    pub(super) folder: String,
}

/// The same, whether or not another run is there.
pub(super) fn place(
    db: &impl Rows,
    project: &str,
    folder: Option<&str>,
) -> Result<Place, WorkspaceError> {
    let state = db.one(
        "SELECT state FROM project WHERE id = ?1",
        [project],
        |row| row.get::<_, String>(0),
    )?;
    let state = state.ok_or_else(|| refused("project_not_found", "there is no such project"))?;
    if state != ProjectState::Open.as_str() {
        return Err(refused("project_closed", "this project is closed"));
    }
    let project = Id::parse(project)?;
    // The workspace first.
    let trees: Vec<(String, Option<String>)> = db.rows(
        "SELECT state, path FROM workspace WHERE project_id = ?1
         UNION ALL SELECT state, path FROM build_worktree WHERE project_id = ?1",
        [project.as_str()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let inside = |path: &str, root: &str| {
        let rest = path.strip_prefix(root);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let tree = match folder {
        None => trees.first().cloned(),
        Some(folder) => {
            let holds = |(_, root): &&(String, Option<String>)| {
                root.as_deref().is_some_and(|root| inside(folder, root))
            };
            let tree = trees.iter().find(holds).cloned();
            Some(tree.ok_or_else(|| {
                refused(
                    "folder_not_in_project",
                    "folder: a coding run works in the workspace of its project, or in one of \
                     its build worktrees",
                )
            })?)
        }
    };
    let Some((state, Some(root))) = tree else {
        return Err(not_ready("forgotten"));
    };
    if state != "ready" {
        return Err(not_ready(&state));
    }
    let folder = folder.map_or_else(|| root.clone(), str::to_owned);
    Ok(Place {
        project,
        root,
        folder,
    })
}

/// The run that is at work in the folder of a workspace or build worktree, of
/// whatever project it is. `itself` is one that does not count.
///
/// One that waits for the user to type changes no file, so it is not at work: they
/// can have a tool open in the folder all day. One that was started with a text, or
/// that goes on with one, is, from the moment that it starts.
pub(super) fn at_work(
    db: &impl Rows,
    project: &str,
    root: &str,
    itself: Option<&str>,
) -> Result<Option<String>, StoreError> {
    // Where a purge has deleted the folder, the project has to do.
    let sql = format!(
        "SELECT r.id FROM coding_run AS r
         WHERE (r.state IN ('working', 'needs_you', 'working_background', 'unknown')
                OR (r.state IN ('starting', 'idle') AND EXISTS (SELECT 1 FROM events AS e
                    WHERE {TURNS} AND e.kind = 'coding_run.starting'
                      AND json_extract(e.payload, '$.data.has_text')
                      AND e.seq > coalesce((SELECT max(e.seq) FROM events AS e
                        WHERE {TURNS} AND e.kind IN ('coding_run.working', 'coding_run.parked',
                          'coding_run.ended', 'coding_run.lost')), 0))))
           AND r.id IS NOT ?2
           AND (r.cwd = ?1 OR substr(r.cwd, 1, length(?1) + 1) = ?1 || '/'
                OR (r.cwd IS NULL AND r.project_id = ?3))
         ORDER BY r.created_seq DESC LIMIT 1"
    );
    db.one(&sql, (root, itself, project), |row| row.get(0))
}

/// The runs of this tool whose programs run in exactly this folder, the one that was
/// used last first.
pub(super) fn open_in(
    db: &impl Rows,
    project: &str,
    folder: &str,
    tool: &str,
) -> Result<Vec<String>, StoreError> {
    let over = OVER.map(|state| format!("'{state}'")).join(", ");
    let sql = format!(
        "SELECT id FROM coding_run
         WHERE project_id = ?1 AND cwd = ?2 AND tool = ?3 AND state NOT IN ({over})
         ORDER BY updated_seq DESC"
    );
    db.rows(&sql, [project, folder, tool], |row| row.get(0))
}

/// Why nothing can start in a folder that is in this state. The same code as for
/// a terminal.
pub(in crate::services) fn not_ready(state: &str) -> WorkspaceError {
    let message = match state {
        "setup_running" => "the setup of this workspace is still running; wait for it or cancel it",
        "setup_failed" => "the setup of this workspace failed; try it again, or go on without it",
        "missing" | "trashed" => {
            "the folder of this workspace is gone or in the Trash; recover the workspace first"
        }
        "forgotten" => "the workspace of this project was given up",
        _ => "this workspace is being made or removed; try again in a moment",
    };
    refused("workspace_not_ready", message)
}

/// A run that is about to start.
pub(super) struct NewRun {
    pub(super) id: Id,
    pub(super) session: Option<Id>,
    pub(super) tool: &'static str,
    pub(super) brief: Option<String>,
    /// It does not wait for the user to type.
    pub(super) has_text: bool,
}

pub(super) fn enter(
    tx: &mut WriteTx<'_>,
    new: NewRun,
    project: &Id,
    folder: &str,
) -> Result<(), WorkspaceError> {
    if let Some(session) = &new.session {
        let here = tx.one(
            "SELECT 1 FROM session WHERE id = ?1 AND project_id = ?2",
            [session.as_str(), project.as_str()],
            |_| Ok(()),
        )?;
        if here.is_none() {
            return Err(refused(
                "session_not_found",
                "there is no such session in this project",
            ));
        }
    }
    let cwd = tx.text(ContentKind::PATH, folder);
    let brief = new.brief.map(|it| tx.text(ContentKind::BRIEF, it));
    tx.append(
        NewEvent::new(Actor::User, "coding_run.starting", "coding_run", &new.id)
            .data("project_id", project)
            .data("session_id", new.session.as_ref())
            .data("tool", new.tool)
            .data("has_brief", brief.is_some())
            .data("has_text", new.has_text)
            .row(RowChange::insert(
                "coding_run",
                [("id", (&new.id).into())],
                [
                    ("project_id", project.into()),
                    ("session_id", new.session.as_ref().into()),
                    ("tool", new.tool.into()),
                    ("cwd_content_id", (&cwd).into()),
                    ("brief_content_id", brief.as_ref().into()),
                    ("state", "starting".into()),
                    ("created_seq", Value::SEQ),
                    ("updated_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}

/// Undo [`enter`] for a program that could not be started.
pub(super) fn take_back(
    tx: &mut WriteTx<'_>,
    id: &Id,
    errand: Option<&dyn Errand>,
) -> Result<(), WorkspaceError> {
    if let Some(errand) = errand {
        errand.not_started(tx, id)?;
    }
    let texts = tx.query(
        "SELECT cwd_content_id, brief_content_id FROM coding_run WHERE id = ?1",
        [id.as_str()],
        |row| Ok([row.get::<_, Option<String>>(0)?, row.get(1)?]),
    )?;
    let texts: Vec<_> = texts
        .iter()
        .flatten()
        .flatten()
        .map(|it| ContentId::parse(it))
        .collect::<Result<_, _>>()?;
    tx.append(
        NewEvent::new(Actor::System, "coding_run.not_started", "coding_run", id)
            .row(RowChange::delete("coding_run", [("id", id.into())])),
    )?;
    tx.purge(Actor::System, &texts)?;
    Ok(())
}

/// End a run that could not be taken back.
pub(super) fn give_up(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), WorkspaceError> {
    let ended = Change {
        state: Some("ended"),
        ..Change::default()
    };
    change(tx, id, Actor::System, ended).map(drop)
}

/// Runs that the last engine has entered, and for which it did not get as far as
/// a terminal.
pub(super) fn unstarted(db: &impl Rows) -> Result<Vec<Id>, WorkspaceError> {
    let ids: Vec<String> = db.rows(
        "SELECT id FROM coding_run AS r WHERE state = 'lost' AND tool_session_id IS NULL
           AND NOT EXISTS (SELECT 1 FROM terminal AS t WHERE t.coding_run_id = r.id)
         ORDER BY created_seq",
        [],
        |row| row.get(0),
    )?;
    Ok(ids
        .iter()
        .map(|id| Id::parse(id))
        .collect::<Result<_, _>>()?)
}

/// Something about a run that has changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) state: Option<&'static str>,
    /// Some(None) when nobody knows any more which conversation it is.
    pub(super) session: Option<Option<String>>,
    /// Nothing was said in that conversation yet. Only with a `session`.
    pub(super) empty: bool,
    /// Another conversation was reported after the one that it is bound to. It
    /// stays so.
    pub(super) session_changed: bool,
    pub(super) reason: Option<&'static str>,
    pub(super) running: usize,
    pub(super) wakeups: usize,
    /// The user has ended its program in Goober.
    pub(super) by_user: bool,
}

/// Store a change. False when there is no such run, or its program was not
/// supposed to run any more.
pub(super) fn change(
    tx: &mut WriteTx<'_>,
    id: &Id,
    actor: Actor,
    change: Change,
) -> Result<bool, WorkspaceError> {
    let now = tx.one(
        "SELECT state FROM coding_run WHERE id = ?1",
        [id.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let Some(now) = now.filter(|it| !OVER.contains(&it.as_str())) else {
        return Ok(false);
    };
    let kind = match change.state {
        Some(state) => kind(state),
        None => "coding_run.session",
    };
    let count = |it: usize| i64::try_from(it).unwrap_or(i64::MAX);
    let mut set = vec![("updated_seq", Value::SEQ)];
    if let Some(state) = change.state {
        set.push(("state", state.into()));
    }
    if let Some(session) = &change.session {
        let session = session.as_deref().map(Value::token).transpose()?;
        set.push(("tool_session_id", session.into()));
    }
    if change.session_changed {
        set.push(("tool_session_changed", 1_i64.into()));
    }
    let was = super::known_state(&now);
    let event = NewEvent::new(actor, kind, "coding_run", id)
        .data("was", was)
        .data("reason", change.reason)
        .data("running", count(change.running))
        .data("wakeups", count(change.wakeups));
    let event = match change.session_changed {
        true => event.data("session_changed", true),
        false => event,
    };
    let event = match change.session {
        Some(_) => event.data("empty", change.empty),
        None => event,
    };
    let event = match change.by_user {
        true => event.data("by_user", true),
        false => event,
    };
    let row = RowChange::update("coding_run", [("id", id.into())], set);
    tx.append(event.row(row))?;
    Ok(true)
}

/// Keep what the tool of a run said last, in the place of what it said before,
/// which is gone then. The state of the run stays, and so does the time of it.
///
/// Not when its session or project was purged after the event `heard`, the last one
/// before the tool said it: then it is something that the user has deleted.
pub(super) fn keep_title(
    tx: &mut WriteTx<'_>,
    id: &Id,
    title: &str,
    heard: i64,
) -> Result<(), WorkspaceError> {
    let before = tx.one(
        "SELECT r.title_content_id, c.body FROM coding_run AS r
           LEFT JOIN content AS c ON c.id = r.title_content_id
         WHERE r.id = ?1 AND NOT EXISTS (
           SELECT 1 FROM events AS e WHERE e.seq > ?2 AND (
             (e.entity_type = 'session' AND e.entity_id = r.session_id
               AND e.kind = 'session.purged')
             OR (e.entity_type = 'project' AND e.entity_id = r.project_id
               AND e.kind = 'project.purged')))",
        (id.as_str(), heard),
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
            ))
        },
    )?;
    let Some((before, said)) = before else {
        return Ok(());
    };
    if said.as_deref() == Some(title) {
        return Ok(());
    }
    let title = tx.text(ContentKind::TITLE, title);
    let row = RowChange::update(
        "coding_run",
        [("id", id.into())],
        [("title_content_id", (&title).into())],
    );
    tx.append(NewEvent::new(Actor::Hook, "coding_run.titled", "coding_run", id).row(row))?;
    if said.is_some() {
        let before = before.as_deref().map(ContentId::parse).transpose()?;
        tx.purge(Actor::System, &before)?;
    }
    Ok(())
}

/// Say that a run begins again. It has to be in this state.
pub(super) fn resume(
    tx: &mut WriteTx<'_>,
    id: &Id,
    from: &str,
    has_text: bool,
) -> Result<(), WorkspaceError> {
    let now = find(tx, id.as_str())?;
    if now.run.state != from {
        return Err(refused(
            "run_busy",
            "this run has changed just now; look at it again",
        ));
    }
    let event = NewEvent::new(Actor::User, "coding_run.starting", "coding_run", id);
    put(tx, id, event.data("has_text", has_text), "starting", from)
}

/// Undo [`resume`] for a program that could not be started.
pub(super) fn not_resumed(tx: &mut WriteTx<'_>, id: &Id, back: &str) -> Result<(), WorkspaceError> {
    let event = NewEvent::new(Actor::User, "coding_run.not_started", "coding_run", id);
    put(tx, id, event, super::known_state(back), "starting")
}

fn put(
    tx: &mut WriteTx<'_>,
    id: &Id,
    event: NewEvent,
    state: &'static str,
    was: &str,
) -> Result<(), WorkspaceError> {
    let row = RowChange::update(
        "coding_run",
        [("id", id.into())],
        [("state", state.into()), ("updated_seq", Value::SEQ)],
    );
    let event = event.data("was", super::known_state(was));
    tx.append(event.row(row))?;
    Ok(())
}

/// What the events say about the program that a run has now, or had last.
pub(super) fn turns(db: &impl Rows, id: &str) -> Result<Turns, StoreError> {
    let sql = format!(
        "SELECT
           (SELECT json_extract(e.payload, '$.data.was') FROM events AS e
            WHERE {TURNS} ORDER BY e.seq DESC LIMIT 1),
           json_extract(began.payload, '$.data.has_text'),
           EXISTS (SELECT 1 FROM events AS e
             WHERE {TURNS} AND e.kind = 'coding_run.working' AND e.seq > began.seq)
         FROM coding_run AS r JOIN events AS began ON began.seq =
           (SELECT max(e.seq) FROM events AS e
            WHERE {TURNS} AND e.kind = 'coding_run.starting')
         WHERE r.id = ?1"
    );
    let turns = db.one(&sql, [id], |row| {
        Ok(Turns {
            was: row.get(0)?,
            has_text: row.get::<_, Option<bool>>(1)? == Some(true),
            has_worked: row.get(2)?,
        })
    })?;
    Ok(turns.unwrap_or_default())
}

/// Whether nothing was said yet in the conversation that a run is in. False when
/// nobody can say, such as for one that an older engine has looked after.
///
/// The report of a turn's beginning can get lost, so its end counts as well, and so does
/// a question of the tool. To take a conversation for an empty one is the worse mistake
/// of the two: the user's own would be left behind, and nothing would say so.
pub(super) fn is_empty(db: &impl Rows, id: &str) -> Result<bool, StoreError> {
    let sql = "
        SELECT json_extract(e.payload, '$.data.empty') AND NOT EXISTS (
          SELECT 1 FROM events AS said WHERE said.entity_type = 'coding_run'
            AND said.entity_id = e.entity_id AND said.seq > e.seq
            AND said.kind IN ('coding_run.working', 'coding_run.working_background',
              'coding_run.needs_you', 'coding_run.done', 'coding_run.errored'))
        FROM events AS e WHERE e.entity_type = 'coding_run' AND e.entity_id = ?1
          AND json_extract(e.payload, '$.data.empty') IS NOT NULL
        ORDER BY e.seq DESC LIMIT 1";
    Ok(db.one(sql, [id], |row| row.get(0))?.unwrap_or(false))
}

/// One kind of event for each state, so that the log reads as what happened.
fn kind(state: &str) -> &'static str {
    match state {
        "starting" => "coding_run.starting",
        "idle" => "coding_run.idle",
        "working" => "coding_run.working",
        "needs_you" => "coding_run.needs_you",
        "done" => "coding_run.done",
        "working_background" => "coding_run.working_background",
        "errored" => "coding_run.errored",
        "parked" => "coding_run.parked",
        "ended" => "coding_run.ended",
        _ => "coding_run.unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_leave_out_the_same_states() {
        let over = OVER.map(|it| format!("'{it}'")).join(", ");
        assert_eq!(GOES_ON, format!("r.state NOT IN ({over})"));
        assert_eq!(GOES_ON, crate::services::workspace::run_titles::GOES_ON);
    }

    #[test]
    fn every_state_has_its_event() {
        let live = goober_agents::status::State::ALL.map(|it| it.as_str());
        for state in live.into_iter().chain(OVER) {
            assert!(TURNS.contains(&format!("'coding_run.{state}'")), "{state}");
            // The store itself finds those that were lost.
            if state != "lost" {
                assert_eq!(kind(state), format!("coding_run.{state}"));
            }
        }
    }
}
