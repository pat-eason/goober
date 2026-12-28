//! The folders of a project.
//!
//! A project can have none, one or several, and builds can have some for
//! themselves. So nothing here speaks of the folder of a project, and nothing
//! takes one of several because it comes first: whoever needs a folder is told
//! which, by its id.

use goober_protocol::work_layout::{FolderKind, ProjectFolder};
use goober_store::{Row, StoreError};

use crate::services::workspace::{Rows, some_text, text};

/// Those of the project itself, and then those of builds, each in the order in
/// which they were made. One that was given up is not there any more. All others
/// are, whatever state they are in.
pub(in crate::services) fn list(
    db: &impl Rows,
    project: &str,
) -> Result<Vec<ProjectFolder>, StoreError> {
    db.rows(
        "SELECT f.id, f.of_build, f.repository_id, f.coding_run_id, f.state,
           f.name_content_id, n.body, f.path_content_id, p.body, f.branch_content_id, b.body,
           f.base_ref_content_id, s.body
         FROM (
             SELECT id, 0 AS of_build, repository_id, NULL AS coding_run_id, state,
               name_content_id, path_content_id, branch_content_id, base_ref_content_id, created_seq
             FROM workspace WHERE project_id = ?1 AND state <> 'forgotten'
             UNION ALL
             SELECT id, 1, repository_id, coding_run_id, state,
               name_content_id, path_content_id, branch_content_id, base_ref_content_id, created_seq
             FROM build_worktree WHERE project_id = ?1 AND state <> 'forgotten'
           ) AS f
           LEFT JOIN content AS n ON n.id = f.name_content_id
           LEFT JOIN content AS p ON p.id = f.path_content_id
           LEFT JOIN content AS b ON b.id = f.branch_content_id
           LEFT JOIN content AS s ON s.id = f.base_ref_content_id
         ORDER BY f.of_build, f.created_seq",
        [project],
        folder,
    )
}

fn folder(row: &Row<'_>) -> rusqlite::Result<ProjectFolder> {
    Ok(ProjectFolder {
        id: row.get(0)?,
        kind: if row.get(1)? {
            FolderKind::Build
        } else {
            FolderKind::Project
        },
        repository_id: row.get(2)?,
        run_id: row.get(3)?,
        state: row.get(4)?,
        name: some_text(row, 5, 6)?,
        path: some_text(row, 7, 8)?,
        branch: text(row, 9, 10)?,
        base: text(row, 11, 12)?,
    })
}

/// Whether a project has the folder with this id.
pub(super) fn has(db: &impl Rows, project: &str, folder: &str) -> Result<bool, StoreError> {
    let found = db.rows(
        "SELECT 1 FROM workspace WHERE id = ?1 AND project_id = ?2 AND state <> 'forgotten'
         UNION ALL
         SELECT 1 FROM build_worktree WHERE id = ?1 AND project_id = ?2 AND state <> 'forgotten'",
        [folder, project],
        |_| Ok(()),
    )?;
    Ok(!found.is_empty())
}
