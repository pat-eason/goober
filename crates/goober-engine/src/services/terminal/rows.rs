//! Terminals in the database: which there are, where they started and how they
//! ended. Never what they showed, and never what they ran.

use goober_protocol::terminal::{ListTerminals, Terminal};
use goober_protocol::workspace::{Limits, Page, StoredText, Versioned};
use goober_pty::ExitStatus;
use goober_store::{Actor, ContentKind, Id, NewEvent, Row, RowChange, StoreError, Value, WriteTx};

use super::{names, numbers};
use crate::services::workspace::{Rows, WorkspaceError, text};

/// The number of the event that made it comes last.
const TERMINAL: &str = "
    SELECT t.id, t.project_id, t.coding_run_id, t.owner, c.body, t.state, t.exit_code, e.ts,
      t.name_content_id, n.body, t.number, t.created_seq
    FROM terminal AS t
      JOIN events AS e ON e.seq = t.created_seq
      LEFT JOIN content AS c ON c.id = t.cwd_content_id
      LEFT JOIN content AS n ON n.id = t.name_content_id";

fn terminal(row: &Row<'_>) -> rusqlite::Result<Terminal> {
    Ok(Terminal {
        id: row.get(0)?,
        project_id: row.get(1)?,
        coding_run_id: row.get(2)?,
        owner: row.get(3)?,
        name: text(row, 8, 9)?,
        number: row.get(10)?,
        cwd: row
            .get::<_, Option<String>>(4)?
            .map_or(StoredText::Purged, StoredText::Text),
        state: row.get(5)?,
        exit_code: row.get(6)?,
        created_at: row.get(7)?,
        screen: None,
    })
}

fn newest(db: &impl Rows) -> Result<u64, StoreError> {
    let seq = db.one("SELECT coalesce(max(seq), 0) FROM events", [], |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(seq.unwrap_or(0).unsigned_abs())
}

pub(super) fn not_found() -> WorkspaceError {
    WorkspaceError::refused(
        "terminal_not_found",
        "there is no such terminal, or it was closed",
    )
}

pub(super) fn find(db: &impl Rows, id: &str) -> Result<Versioned<Terminal>, WorkspaceError> {
    let found = db.one(&format!("{TERMINAL} WHERE t.id = ?1"), [id], terminal)?;
    Ok(Versioned {
        seq: newest(db)?,
        value: found.ok_or_else(not_found)?,
    })
}

/// Newest first.
pub(super) fn list(
    db: &impl Rows,
    params: &ListTerminals,
) -> Result<Page<Terminal>, WorkspaceError> {
    let limit = params.limit.unwrap_or(Limits::PAGE).clamp(1, Limits::PAGE) as usize;
    let before = params
        .after
        .map_or(i64::MAX, |after| i64::try_from(after).unwrap_or(i64::MAX));
    let sql = format!(
        "{TERMINAL} WHERE t.created_seq < ?1 AND (?3 IS NULL OR t.project_id = ?3)
         ORDER BY t.created_seq DESC LIMIT ?2"
    );
    // One more than go into the page, to know whether there is another.
    let found = db.rows(
        &sql,
        (before, limit as i64 + 1, params.project_id.as_deref()),
        |row| Ok((row.get::<_, i64>(11)?, terminal(row)?)),
    )?;
    let more = found.len() > limit;
    let last = found.get(limit - 1).map(|(seq, _)| seq.unsigned_abs());
    Ok(Page {
        seq: newest(db)?,
        next: last.filter(|_| more),
        items: found.into_iter().take(limit).map(|(_, it)| it).collect(),
    })
}

/// Who a terminal is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    Shell {
        /// One that has ended and that this one comes in the place of.
        in_place_of: Option<String>,
    },
    /// The coding run with this id, which has to be in the database already.
    CodingRun(Id),
}

impl Owner {
    pub(super) fn as_str(&self) -> &'static str {
        match self {
            Self::Shell { .. } => "shell",
            Self::CodingRun(_) => "coding_run",
        }
    }
}

/// Enter a terminal that is about to start in `cwd`.
pub(super) fn enter(
    tx: &mut WriteTx<'_>,
    id: &Id,
    owner: &Owner,
    project: Option<&Id>,
    cwd: &str,
) -> Result<(), StoreError> {
    let (run, name, number) = match owner {
        Owner::Shell { in_place_of } => {
            let called = numbers::next(tx, project, in_place_of.as_deref())?;
            (None, called.name, Some(i64::from(called.number)))
        }
        // It goes by the name of its tool.
        Owner::CodingRun(run) => (Some(run), names::of_run(tx, run)?, None),
    };
    let cwd = tx.text(ContentKind::PATH, cwd);
    tx.append(
        NewEvent::new(Actor::User, "terminal.started", "terminal", id)
            .data("owner", owner.as_str())
            .data("project_id", project)
            .data("coding_run_id", run)
            .data("number", number)
            .row(RowChange::insert(
                "terminal",
                [("id", id.into())],
                [
                    ("project_id", project.into()),
                    ("coding_run_id", run.into()),
                    ("owner", owner.as_str().into()),
                    ("cwd_content_id", (&cwd).into()),
                    ("name_content_id", name.as_ref().into()),
                    ("number", number.into()),
                    ("state", "running".into()),
                    ("created_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}

/// Undo [`enter`] for a program that could not be started.
pub(super) fn take_back(tx: &mut WriteTx<'_>, id: &Id) -> Result<(), StoreError> {
    let cwd = tx.query(
        "SELECT cwd_content_id FROM terminal WHERE id = ?1",
        [id.as_str()],
        |row| row.get::<_, String>(0),
    )?;
    let cwd: Vec<_> = cwd
        .iter()
        .map(|cwd| goober_store::ContentId::parse(cwd))
        .collect::<Result<_, _>>()?;
    tx.append(
        NewEvent::new(Actor::System, "terminal.not_started", "terminal", id)
            .row(RowChange::delete("terminal", [("id", id.into())])),
    )?;
    // With the row gone, nothing would find the path when its project is
    // purged.
    tx.purge(Actor::System, &cwd)?;
    Ok(())
}

pub(super) fn exit_code(status: &ExitStatus) -> Option<u32> {
    match status {
        ExitStatus::Code(code) => Some(*code),
        ExitStatus::Signal(_) | ExitStatus::Unknown => None,
    }
}

pub(super) fn leave(tx: &mut WriteTx<'_>, id: &Id, status: &ExitStatus) -> Result<(), StoreError> {
    let code = Value::from(exit_code(status).map(i64::from));
    // Such as SIGKILL. The system's word, not the program's.
    let signal = match status {
        ExitStatus::Signal(name) => Value::token(name)?,
        _ => Value::NULL,
    };
    tx.append(
        NewEvent::new(Actor::System, "terminal.exited", "terminal", id)
            .data("exit_code", code.clone())
            .data("signal", signal)
            .row(RowChange::update(
                "terminal",
                [("id", id.into())],
                [
                    ("state", "exited".into()),
                    ("exit_code", code),
                    ("ended_seq", Value::SEQ),
                ],
            )),
    )?;
    Ok(())
}
