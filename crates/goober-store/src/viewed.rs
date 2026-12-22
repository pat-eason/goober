//! Which files of a workspace the user has marked as viewed.
//!
//! The table has digests of paths and of contents, and they are made here, so
//! that no path can get into it. They are made with the id of the workspace, so
//! that the same file in two of them has nothing in common. Whoever has the
//! database can still try whether a path that they think of is in it.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use crate::error::Result;
use crate::readers::Reader;
use crate::write::WriteTx;

/// The marks of one workspace.
#[derive(Debug)]
pub struct Viewed {
    workspace: String,
    /// The digest of the contents by that of the path.
    marks: HashMap<String, String>,
}

/// A mark of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewedMark<'a>(&'a str);

impl Viewed {
    pub fn of(&self, path: &str) -> Option<ViewedMark<'_>> {
        let digest = self.marks.get(&digest("path", &self.workspace, path, ""));
        digest.map(|digest| ViewedMark(digest))
    }

    /// Whether this is what was seen when the file was marked.
    pub fn is_for(&self, mark: ViewedMark<'_>, path: &str, content_id: &str) -> bool {
        mark.0 == digest("content", &self.workspace, path, content_id)
    }
}

impl Reader<'_> {
    /// The marks of a workspace, which can be a build worktree.
    pub fn viewed(&self, workspace: &str) -> Result<Viewed> {
        let marks = self.query(
            "SELECT path_digest, content_digest FROM file_viewed WHERE workspace_id = ?1",
            [workspace],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(Viewed {
            workspace: workspace.to_owned(),
            marks: marks.into_iter().collect(),
        })
    }
}

impl WriteTx<'_> {
    /// Remember that the user has seen this file with these contents. This is no
    /// event, so nobody hears of it from the log and a rebuild does not touch it.
    ///
    /// A workspace has no more than `most` marks. The oldest ones go for a new
    /// one. Nobody can say which marks are for files that are not there any more,
    /// because no path is stored.
    ///
    /// Call it only for a workspace that is not forgotten: nothing would ever
    /// take the mark away.
    pub fn mark_viewed(
        &mut self,
        workspace: &str,
        path: &str,
        content_id: &str,
        most: usize,
    ) -> Result<()> {
        let seq = self.newest_event()?.unwrap_or(0);
        // Between two events many files can be marked. So this always makes a new
        // row, and the oldest mark is the one with the oldest row.
        self.db
            .prepare_cached(
                "INSERT OR REPLACE INTO file_viewed
                   (workspace_id, path_digest, content_digest, seq)
                 VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute((
                workspace,
                digest("path", workspace, path, ""),
                digest("content", workspace, path, content_id),
                seq,
            ))?;
        self.db
            .prepare_cached(
                "DELETE FROM file_viewed WHERE rowid IN (
                   SELECT rowid FROM file_viewed WHERE workspace_id = ?1
                   ORDER BY seq DESC, rowid DESC LIMIT -1 OFFSET ?2)",
            )?
            .execute((workspace, i64::try_from(most).unwrap_or(i64::MAX)))?;
        Ok(())
    }

    /// Take the mark away. Returns whether there was one.
    pub fn unmark_viewed(&mut self, workspace: &str, path: &str) -> Result<bool> {
        let gone = self
            .db
            .prepare_cached("DELETE FROM file_viewed WHERE workspace_id = ?1 AND path_digest = ?2")?
            .execute([workspace, &digest("path", workspace, path, "")])?;
        Ok(gone > 0)
    }
}

/// None of these can have a zero byte in it, so no two lists of them are made
/// into the same bytes.
fn digest(of: &str, workspace: &str, path: &str, content_id: &str) -> String {
    let mut digest = Sha256::new();
    for part in [of, workspace, path, content_id] {
        digest.update(part);
        digest.update([0]);
    }
    let digest = digest.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
