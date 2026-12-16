//! What is stored about a worktree that is to be removed or recovered. It is the
//! workspace of a project, or the separate worktree of one build.

use goober_protocol::workspace::{WorkspaceKind, WorkspaceState};
use goober_store::{Actor, ContentKind, Id, NewEvent, RowChange, StoreError, Value, WriteTx};
use goober_worktree::Head;
use serde::{Deserialize, Serialize};

use crate::services::workspace::{Rows, WorkspaceError};

use super::refused;

/// Whether something was started in a folder or anywhere inside of it.
const INSIDE: &str = "(cwd = ?1 OR substr(cwd, 1, length(?1) + 1) = ?1 || '/')";

/// The table that a worktree is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Table {
    Workspace,
    BuildWorktree,
}

/// What an event says has happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Did {
    Removing,
    /// It stays after all, and nothing was moved.
    Kept,
    Trashed,
    Recovering,
    Recovered,
    Forgotten,
    Missing,
    BranchDeleted,
}

impl Table {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::BuildWorktree => "build_worktree",
        }
    }

    pub(super) fn event(self, actor: Actor, did: Did, id: &Id) -> NewEvent {
        let is_workspace = self == Self::Workspace;
        let kind = match did {
            Did::Removing if is_workspace => "workspace.removing",
            Did::Removing => "worktree.removing",
            Did::Kept if is_workspace => "workspace.kept",
            Did::Kept => "worktree.kept",
            Did::Trashed if is_workspace => "workspace.trashed",
            Did::Trashed => "worktree.trashed",
            Did::Recovering => "workspace.recovering",
            Did::Recovered => "workspace.recovered",
            Did::Forgotten => "workspace.forgotten",
            Did::Missing if is_workspace => "workspace.missing",
            Did::Missing => "worktree.missing",
            Did::BranchDeleted if is_workspace => "workspace.branch_deleted",
            Did::BranchDeleted => "worktree.branch_deleted",
        };
        NewEvent::new(actor, kind, self.as_str(), id)
    }

    const fn columns(self) -> &'static str {
        match self {
            Self::Workspace => {
                "SELECT t.id, t.project_id, t.state, t.created_by_goober, t.kind, t.path,
                   t.repository_id, t.branch, t.base_ref, t.base_commit, c.body
                 FROM workspace AS t LEFT JOIN content AS c ON c.id = t.trash_content_id"
            }
            Self::BuildWorktree => {
                "SELECT t.id, t.project_id, t.state, t.created_by_goober, 'worktree', t.path,
                   t.repository_id, t.branch, t.base_ref, t.base_commit, c.body
                 FROM build_worktree AS t LEFT JOIN content AS c ON c.id = t.trash_content_id"
            }
        }
    }
}

/// What is known about a folder in the Trash. It is stored as one text, because
/// it has a path and a branch in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct InTrash {
    /// None when the system did not say.
    pub(super) path: Option<String>,
    /// The number the drive knows the folder by. Something else can be in the
    /// Trash under the same name later.
    pub(super) inode: u64,
    /// What was checked out.
    pub(super) branch: Option<String>,
    pub(super) commit: Option<String>,
}

impl InTrash {
    pub(super) const KIND: ContentKind = ContentKind("in_trash");

    pub(super) fn head(&self) -> Head {
        Head {
            branch: self.branch.clone(),
            commit: self.commit.clone(),
        }
    }
}

/// A worktree, whatever became of it.
#[derive(Debug, Clone)]
pub(super) struct Tree {
    pub(super) table: Table,
    pub(super) id: Id,
    pub(super) project: Id,
    pub(super) state: WorkspaceState,
    pub(super) is_goobers: bool,
    pub(super) is_worktree: bool,
    /// None once it was purged, as the next ones.
    pub(super) path: Option<String>,
    pub(super) repository: Option<Id>,
    pub(super) branch: Option<String>,
    pub(super) base_ref: Option<String>,
    pub(super) base_commit: Option<String>,
    pub(super) in_trash: Option<InTrash>,
}

fn trees(db: &impl Rows, table: Table, which: &str, value: &str) -> Result<Vec<Tree>, StoreError> {
    type Columns = (
        (String, String, String, bool, String, Option<String>),
        (
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    );
    let sql = format!("{} WHERE {which} ORDER BY t.created_seq", table.columns());
    let rows: Vec<Columns> = db.rows(&sql, [value], |row| {
        let first = (
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        );
        let second = (
            row.get(6)?,
            row.get(7)?,
            row.get(8)?,
            row.get(9)?,
            row.get(10)?,
        );
        Ok((first, second))
    })?;
    let tree = |(first, second): Columns| {
        let (id, project, state, is_goobers, kind, path) = first;
        let (repository, branch, base_ref, base_commit, in_trash) = second;
        Ok(Tree {
            table,
            id: Id::parse(&id)?,
            project: Id::parse(&project)?,
            // The table has a CHECK for these.
            state: WorkspaceState::from_name(&state).unwrap_or(WorkspaceState::Missing),
            is_goobers,
            is_worktree: kind == WorkspaceKind::Worktree.as_str(),
            path,
            repository: repository.map(|id| Id::parse(&id)).transpose()?,
            branch,
            base_ref,
            base_commit,
            in_trash: in_trash.and_then(|text| serde_json::from_str(&text).ok()),
        })
    };
    rows.into_iter().map(tree).collect()
}

pub(super) fn find(db: &impl Rows, table: Table, text_id: &str) -> Result<Tree, WorkspaceError> {
    let found = match Id::parse(text_id) {
        Ok(id) => trees(db, table, "t.id = ?1", id.as_str())?.pop(),
        Err(_) => None,
    };
    found.ok_or_else(|| refused("workspace_not_found", "there is no such workspace"))
}

/// All in this state, of both tables.
pub(super) fn in_state(db: &impl Rows, state: WorkspaceState) -> Result<Vec<Tree>, StoreError> {
    let mut all = trees(db, Table::Workspace, "t.state = ?1", state.as_str())?;
    all.extend(trees(
        db,
        Table::BuildWorktree,
        "t.state = ?1",
        state.as_str(),
    )?);
    Ok(all)
}

impl Tree {
    /// Bring it from one of these states to another and change these columns
    /// with it. Returns false, and changes nothing, when it is in none of them
    /// any more: somebody may have purged it meanwhile.
    pub(super) fn step(
        &self,
        tx: &mut WriteTx<'_>,
        from: &[WorkspaceState],
        to: WorkspaceState,
        more: Vec<(&'static str, Value)>,
        event: NewEvent,
    ) -> Result<bool, WorkspaceError> {
        let now = find(tx, self.table, self.id.as_str())?;
        if !from.contains(&now.state) {
            return Ok(false);
        }
        let mut set = vec![("state", to.as_str().into()), ("updated_seq", Value::SEQ)];
        set.extend(more);
        let row = RowChange::update(self.table.as_str(), [("id", (&self.id).into())], set);
        tx.append(event.row(row))?;
        Ok(true)
    }

    /// The state it was in before it was removed or went missing.
    pub(super) fn before(&self, db: &impl Rows) -> Result<WorkspaceState, StoreError> {
        let was = db.one(
            "SELECT json_extract(payload, '$.data.was') FROM events
             WHERE entity_type = ?1 AND entity_id = ?2
               AND kind IN ('workspace.removing', 'workspace.missing', 'worktree.removing',
                 'worktree.missing')
             ORDER BY seq DESC LIMIT 1",
            [self.table.as_str(), self.id.as_str()],
            |row| row.get::<_, Option<String>>(0),
        )?;
        let was = was.flatten().and_then(|it| WorkspaceState::from_name(&it));
        // Nothing but these can be gone back to.
        let was = was.filter(|it| *it == WorkspaceState::SetupFailed);
        Ok(was.unwrap_or(WorkspaceState::Ready))
    }

    /// Refuse it while something works in it, as far as the engine started it.
    /// In the transaction that says it is being removed: what starts a program
    /// looks at that state in a transaction of its own, so one of the two sees
    /// the other.
    pub(super) fn check_unused(&self, db: &impl Rows) -> Result<(), WorkspaceError> {
        let in_use = |message| Err(refused("workspace_in_use", message));
        if self.state == WorkspaceState::SetupRunning {
            return in_use("the setup of this workspace is running; wait for it or cancel it");
        }
        let path = self.path.as_deref().unwrap_or_default();
        let is_any = |from: &str| {
            let sql = format!("SELECT 1 FROM {from} LIMIT 1");
            let found = db.one(&sql, [path, self.project.as_str()], |_| Ok(()));
            found.map(|it| it.is_some())
        };
        // Where a purge has deleted the folder, the project has to do.
        let here = format!("({INSIDE} OR (cwd IS NULL AND project_id = ?2))");
        if is_any(&format!("terminal WHERE state = 'running' AND {here}"))? {
            return in_use("a terminal is open in this workspace; close it first");
        }
        let running = "state NOT IN ('parked', 'ended', 'lost')";
        if is_any(&format!("coding_run WHERE {running} AND {here}"))? {
            return in_use("a coding agent is running in this workspace; end it first");
        }
        if self.table == Table::Workspace
            && is_any(
                "burst AS b JOIN session AS s ON s.id = b.session_id
                 WHERE b.state = 'running' AND s.project_id = ?2",
            )?
        {
            return in_use("an agent is writing a reply in this project; stop it first");
        }
        Ok(())
    }

    /// Refuse it when something that Goober knows is inside of it and does not
    /// belong to it: the folder of another project, or the main checkout of a
    /// repository.
    pub(super) fn check_alone(&self, db: &impl Rows) -> Result<(), WorkspaceError> {
        let path = self.path.as_deref().unwrap_or_default();
        let inside = db.one(
            "SELECT 1 FROM (
               SELECT path, owner_id FROM path_claim
               UNION ALL SELECT main_path, id FROM repository WHERE main_path IS NOT NULL
             ) WHERE owner_id <> ?2 AND (path = ?1 OR substr(path, 1, length(?1) + 1) = ?1 || '/')
             LIMIT 1",
            [path, self.id.as_str()],
            |_| Ok(()),
        )?;
        match inside {
            None => Ok(()),
            Some(()) => Err(refused(
                "workspace_has_other_project",
                "the folder of another project, or a repository that is in Goober's list, is \
                 inside of this workspace; move that away first",
            )),
        }
    }

    /// The ids of coding agents' runs that are parked here.
    pub(super) fn parked(&self, db: &impl Rows) -> Result<Vec<String>, StoreError> {
        let parked = "SELECT id FROM coding_run WHERE state = 'parked'";
        let sql = format!("{parked} AND {INSIDE} ORDER BY created_seq");
        let path = self.path.as_deref().unwrap_or_default();
        db.rows(&sql, [path], |row| row.get(0))
    }
}
