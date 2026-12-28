//! What is stored about a workspace, and how it gets from one state to the
//! next.

use goober_protocol::project_workspace::SetupFailure;
use goober_protocol::workspace::{ProjectState, WorkspaceKind, WorkspaceState};
use goober_store::{Actor, Id, NewEvent, RowChange, StoreError, Value, WriteTx};

use crate::services::workspace::{Rows, WorkspaceError};

use super::refused;

/// A workspace, whatever became of it.
#[derive(Debug, Clone)]
pub(super) struct Found {
    pub(super) id: Id,
    pub(super) state: String,
    pub(super) is_worktree: bool,
    pub(super) is_open: bool,
    /// None once it was purged.
    pub(super) path: Option<String>,
    pub(super) repository: Option<Id>,
}

impl Found {
    pub(super) fn is(&self, state: WorkspaceState) -> bool {
        self.state == state.as_str()
    }
}

const WORKSPACE: &str = "
    SELECT w.id, w.state, w.kind, p.state, w.path, w.repository_id
    FROM workspace AS w JOIN project AS p ON p.id = w.project_id";

pub(super) fn find(db: &impl Rows, text_id: &str) -> Result<Found, WorkspaceError> {
    let found = match Id::parse(text_id) {
        Ok(id) => some(db, "w.id = ?1", id.as_str())?.pop(),
        Err(_) => None,
    };
    found.ok_or_else(|| refused("workspace_not_found", "there is no such workspace"))
}

/// All in this state, oldest first.
pub(super) fn in_state(db: &impl Rows, state: WorkspaceState) -> Result<Vec<Found>, StoreError> {
    some(db, "w.state = ?1", state.as_str())
}

fn some(db: &impl Rows, which: &str, value: &str) -> Result<Vec<Found>, StoreError> {
    let sql = format!("{WORKSPACE} WHERE {which} ORDER BY w.created_seq");
    type Columns = (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let rows = db.rows(&sql, [value], |row| Columns::try_from(row))?;
    rows.into_iter()
        .map(|(id, state, kind, project, path, repository)| {
            Ok(Found {
                id: Id::parse(&id)?,
                state,
                is_worktree: kind == WorkspaceKind::Worktree.as_str(),
                is_open: project == ProjectState::Open.as_str(),
                path,
                repository: repository.map(|id| Id::parse(&id)).transpose()?,
            })
        })
        .collect()
}

/// Why something did not work, as far as an event may say it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Why {
    pub(super) code: &'static str,
    pub(super) exit_code: Option<i32>,
    /// Counted from 1.
    pub(super) file: Option<usize>,
}

impl From<&'static str> for Why {
    fn from(code: &'static str) -> Self {
        Self {
            code,
            exit_code: None,
            file: None,
        }
    }
}

impl Why {
    pub(super) fn add_to(self, event: NewEvent) -> NewEvent {
        let file = self.file.and_then(|it| i64::try_from(it).ok());
        event
            .data("code", self.code)
            .data("exit_code", self.exit_code.map(i64::from))
            .data("file", file)
    }
}

/// Bring a workspace from one of these states to another. Returns whether it
/// still was in one of them: the user may have purged it in the meantime, and
/// what somebody started before that must not bring it back.
pub(super) fn step(
    tx: &mut WriteTx<'_>,
    workspace: &Id,
    from: &[WorkspaceState],
    to: WorkspaceState,
    event: NewEvent,
) -> Result<bool, WorkspaceError> {
    let now = find(tx, workspace.as_str())?;
    if !from.iter().any(|state| now.is(*state)) {
        return Ok(false);
    }
    let row = RowChange::update(
        "workspace",
        [("id", workspace.into())],
        [("state", to.as_str().into()), ("updated_seq", Value::SEQ)],
    );
    tx.append(event.row(row))?;
    Ok(true)
}

pub(super) fn event(actor: Actor, kind: &'static str, workspace: &Id) -> NewEvent {
    NewEvent::new(actor, kind, "workspace", workspace)
}

pub(super) const SETUP_FAILED: &str = "workspace.setup_failed";
pub(super) const CREATE_FAILED: &str = "workspace.create_failed";
pub(super) const MISSING: &str = "workspace.missing";

/// What the last event of one of these kinds says about a workspace.
fn last<T>(
    db: &impl Rows,
    workspace: &Id,
    (kind, or): (&str, &str),
    fields: &str,
    map: impl FnMut(&goober_store::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Option<T>, StoreError> {
    let sql = format!(
        "SELECT {fields} FROM events
         WHERE entity_type = 'workspace' AND entity_id = ?1 AND kind IN (?2, ?3)
         ORDER BY seq DESC LIMIT 1"
    );
    db.one(&sql, [workspace.as_str(), kind, or], map)
}

pub(in crate::services) fn last_failure(
    db: &impl Rows,
    workspace: &Id,
) -> Result<Option<SetupFailure>, StoreError> {
    let fields = "json_extract(payload, '$.data.code'), json_extract(payload, '$.data.exit_code'),
                  json_extract(payload, '$.data.file')";
    last(
        db,
        workspace,
        (SETUP_FAILED, CREATE_FAILED),
        fields,
        |row| {
            Ok(SetupFailure {
                code: row.get(0)?,
                exit_code: row.get(1)?,
                file: row.get(2)?,
            })
        },
    )
}

/// What is known about a workspace whose folder never was there as a whole.
#[derive(Debug, Clone, Copy)]
pub(in crate::services) struct Unmade {
    /// A branch with its name can be the one that Goober made for it.
    pub(in crate::services) may_have_branch: bool,
}

/// None when making it has worked at some time, whatever became of it since.
pub(in crate::services) fn unmade(
    db: &impl Rows,
    workspace: &Id,
) -> Result<Option<Unmade>, StoreError> {
    let left = db.one(
        "SELECT json_extract(e.payload, '$.data.branch_left') FROM events AS e
         WHERE e.entity_type = 'workspace' AND e.entity_id = ?1 AND e.kind = ?2
           AND NOT EXISTS (
             SELECT 1 FROM events WHERE entity_type = 'workspace' AND entity_id = ?1
               AND kind IN ('workspace.setup_started', 'workspace.setup_failed',
                 'workspace.ready', 'workspace.recovered', 'workspace.returned'))
         ORDER BY e.seq DESC LIMIT 1",
        [workspace.as_str(), CREATE_FAILED],
        |row| row.get::<_, Option<bool>>(0),
    )?;
    Ok(left.map(|left| Unmade {
        // An engine that was stopped could not say.
        may_have_branch: left.unwrap_or(true),
    }))
}

/// The state a workspace was in before its folder went missing.
pub(super) fn before_missing(db: &impl Rows, workspace: &Id) -> Result<WorkspaceState, StoreError> {
    let field = "json_extract(payload, '$.data.was')";
    let was = last(db, workspace, (MISSING, MISSING), field, |row| {
        row.get::<_, Option<String>>(0)
    })?;
    let was = was
        .flatten()
        .and_then(|was| WorkspaceState::from_name(&was));
    Ok(was.unwrap_or(WorkspaceState::Ready))
}
