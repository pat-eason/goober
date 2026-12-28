//! Whether somebody has begun anything in a project, so that it has to stay when
//! its folder could not be made.
//!
//! Talking needs no folder, so nobody has to wait for that. A session by itself is
//! only a place to begin in: a project that starts with a coding tool has one
//! before anything runs.

use goober_store::{Id, StoreError};

use super::Rows;

/// Every column that refers to a project, to its workspace or to a session of it,
/// but for those of the rows that [`super::projects`] can take back with it.
const WORK: [(&str, &[&str]); 3] = [
    (
        "SELECT ?1",
        &[
            "build_worktree.project_id",
            "coding_run.project_id",
            "decision.project_id",
            "mcp_pairing_project.project_id",
            "plan_document.project_id",
            "task.project_id",
            "task_confirmation.project_id",
            "terminal.project_id",
        ],
    ),
    (
        "SELECT id FROM workspace WHERE project_id = ?1",
        &["review_comment.workspace_id", "review_send.workspace_id"],
    ),
    (
        "SELECT id FROM session WHERE project_id = ?1",
        &[
            "assistant_action.session_id",
            "burst.session_id",
            "coding_run.session_id",
            "decision.plan_session_id",
            "decision.session_id",
            "message.session_id",
            "plan_document.plan_session_id",
            "review_comment.session_id",
            "review_send.plan_session_id",
            "review_send.session_id",
            "task.plan_session_id",
            "task.session_id",
            "task_confirmation.session_id",
            "task_version.session_id",
            "thread.session_id",
            "usage_event.session_id",
            "work_layout_file.session_id",
        ],
    ),
];

pub(super) fn is_begun(db: &impl Rows, project: &Id) -> Result<bool, StoreError> {
    for (its, columns) in WORK {
        for column in columns {
            let (table, column) = column.split_once('.').expect("a table and a column");
            let sql = format!("SELECT 1 FROM {table} WHERE {column} IN ({its}) LIMIT 1");
            if db.one(&sql, [project.as_str()], |_| Ok(()))?.is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use goober_store::Store;
    use rusqlite::{Connection, OpenFlags};

    use super::*;

    /// Go with the project when it is taken back.
    const TAKEN_BACK: [&str; 4] = [
        "project_agent.project_id",
        "session.project_id",
        "session_agent.session_id",
        "workspace.project_id",
    ];

    /// Whoever adds a table that refers to a project or a session says here whether
    /// it is work. Without that, a project could go in which somebody has begun.
    #[test]
    fn everything_that_refers_to_a_project_is_known() {
        let dir = tempfile::Builder::new().prefix("gb-").tempdir_in("/tmp");
        let dir = dir.expect("temporary directory");
        drop(Store::open(dir.path()).expect("opens"));
        let file = dir.path().join("goober.db");
        let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY);
        let db = db.expect("opens");
        let sql = "SELECT t.name || '.' || f.\"from\"
             FROM sqlite_schema AS t, pragma_foreign_key_list(t.name) AS f
             WHERE t.type = 'table' AND f.\"table\" IN ('project', 'workspace', 'session')";
        let mut there = db.prepare(sql).expect("prepares");
        let there = there.query_map([], |row| row.get::<_, String>(0));
        let there: BTreeSet<String> = there
            .expect("asks")
            .collect::<Result<_, _>>()
            .expect("reads");
        let known = WORK.iter().flat_map(|(_, columns)| *columns);
        let known: BTreeSet<String> = known
            .chain(&TAKEN_BACK)
            .map(|it| (*it).to_owned())
            .collect();
        assert_eq!(there, known);
    }
}
