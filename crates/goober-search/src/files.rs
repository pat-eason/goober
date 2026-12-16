//! The paths of the files in workspaces.
//!
//! No projection has them, so whoever lists a workspace's files hands them over.
//! They go by themselves when the workspace does: [`IndexSink`](crate::IndexSink)
//! sees to that in the transaction that gives the workspace up, and from then on
//! [`FilePlan::step`] refuses to add any.

use std::collections::BTreeSet;
use std::time::Instant;

use goober_protocol::workspace::Limits;
use goober_store::{Id, Reader, SearchDoc, StoreError, WriteTx};

use crate::Rows;
use crate::rebuild::is_full;
use crate::spread::Spread;

/// The most files of one workspace that can be found.
pub const MAX_FILES: usize = 20_000;

/// The tables of folders that can have files, each with an `id` and a `state`.
pub(crate) const TREES: [&str; 2] = ["workspace", "build_worktree"];

/// The states in which the files are not there any more, or soon will not be.
const GONE: &str = "'removing', 'trashed', 'forgotten'";

/// Whether the files of this folder can be found.
pub(crate) fn is_kept(db: &impl Rows, tree: &str) -> Result<bool, StoreError> {
    let sql = format!(
        "SELECT 1 FROM workspace WHERE id = ?1 AND state NOT IN ({GONE})
         UNION ALL SELECT 1 FROM build_worktree WHERE id = ?1 AND state NOT IN ({GONE})"
    );
    Ok(db.one(&sql, [tree], |_| Ok(()))?.is_some())
}

/// Every folder that has files in the index.
pub(crate) fn all(db: &impl Rows) -> Result<Vec<String>, StoreError> {
    db.rows(
        "SELECT DISTINCT scope_id FROM search_doc WHERE kind = ?1",
        [SearchDoc::FILE],
        |row| row.get(0),
    )
}

/// The path in the `ref_id` of a file's document.
pub(crate) fn path_in<'a>(ref_id: &'a str, tree: &str) -> Option<&'a str> {
    ref_id.strip_prefix(tree)?.strip_prefix('/')
}

pub(crate) fn name_in(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Put one file into the index. It is found by its name, by its path, and by
/// the words that a name is put together from: `step` finds `PaymentStep.tsx`.
pub(crate) fn index(tx: &mut WriteTx<'_>, tree: &str, path: &str) -> Result<(), StoreError> {
    let whole = Spread::letters(path);
    let parts = Spread::words(path);
    let body = match parts.text == whole.text {
        true => whole.text,
        false => format!("{}\n{}", whole.text, parts.text),
    };
    tx.index(&SearchDoc {
        kind: SearchDoc::FILE,
        ref_id: &format!("{tree}/{path}"),
        scope_id: Some(tree),
        title_content_id: None,
        title: &Spread::letters(name_in(path)).text,
        body_content_id: None,
        body: &body,
    })
}

/// Whether this is the path of a file from the folder of a repository, spelled
/// the way git does.
fn is_relative(path: &str) -> bool {
    path.len() <= Limits::PATH_BYTES
        && !path.contains('\0')
        && path
            .split('/')
            .all(|part| !["", ".", "..", ".git"].contains(&part))
}

/// What has to change so that exactly these files of a workspace can be found.
///
/// Make it in a read and carry it out with [`Self::step`], one transaction
/// after the other, so that no other command has to wait for thousands of files.
/// Only one plan at a time may be under way for a workspace.
#[derive(Debug)]
pub struct FilePlan {
    tree: String,
    add: Vec<String>,
    remove: Vec<String>,
    /// How many files can be found once it is done.
    pub files: usize,
    /// How many there were that are not among them: more than [`MAX_FILES`], or
    /// not the path of a file in the folder.
    pub left_out: usize,
}

/// How far a [`FilePlan`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStep {
    More,
    Done,
    /// There is no such workspace any more. None of its files is in the index.
    Gone,
    /// The index is damaged and about to be made again, with the files it had.
    /// Hand the new ones over again later.
    Damaged,
}

impl FilePlan {
    /// `paths` start at the folder of the workspace. The first ones are kept if
    /// there are too many, so hand them over in a fixed order.
    pub fn new(
        db: &Reader<'_>,
        workspace: &Id,
        paths: impl IntoIterator<Item = String>,
    ) -> Result<Self, StoreError> {
        let tree = workspace.to_string();
        let mut wanted = BTreeSet::new();
        let mut left_out = 0;
        for path in paths {
            if wanted.contains(&path) {
                continue;
            }
            if wanted.len() < MAX_FILES && is_relative(&path) {
                wanted.insert(path);
            } else {
                left_out += 1;
            }
        }
        let files = wanted.len();
        let there = db.rows(
            "SELECT ref_id FROM search_doc WHERE scope_id = ?1 AND kind = ?2",
            [&*tree, SearchDoc::FILE],
            |row| row.get::<_, String>(0),
        )?;
        let mut remove = Vec::new();
        for ref_id in &there {
            let path = path_in(ref_id, &tree).unwrap_or_default();
            // What stays in `wanted` is what is missing.
            if !wanted.remove(path) {
                remove.push(path.to_owned());
            }
        }
        Ok(Self {
            tree,
            add: wanted.into_iter().collect(),
            remove,
            files,
            left_out,
        })
    }

    pub fn is_done(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }

    /// Do a part of it.
    pub fn step(&mut self, tx: &mut WriteTx<'_>) -> Result<FileStep, StoreError> {
        if !is_kept(tx, &self.tree)? {
            return Ok(FileStep::Gone);
        }
        let step = tx.indexing(|tx| self.part(tx))?;
        Ok(step.unwrap_or(FileStep::Damaged))
    }

    fn part(&mut self, tx: &mut WriteTx<'_>) -> Result<FileStep, StoreError> {
        let started = Instant::now();
        while let Some(path) = self.remove.pop() {
            tx.unindex(SearchDoc::FILE, &format!("{}/{path}", self.tree))?;
            if is_full(tx, started) {
                break;
            }
        }
        while !is_full(tx, started)
            && let Some(path) = self.add.pop()
        {
            index(tx, &self.tree, &path)?;
        }
        Ok(match self.is_done() {
            true => FileStep::Done,
            false => FileStep::More,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_from_the_folder_of_the_workspace() {
        for good in ["a", "src/main.rs", ".gitignore", "a b/.env.example", "…/é"] {
            assert!(is_relative(good), "{good}");
        }
        let long = "x/".repeat(Limits::PATH_BYTES);
        for bad in [
            "",
            "/",
            "/etc/hosts",
            "a/",
            "a//b",
            "./a",
            "../a",
            "a/../../b",
            ".git",
            ".git/config",
            "sub/.git/HEAD",
            "a\0b",
            &long,
        ] {
            assert!(!is_relative(bad), "{bad}");
        }
    }
}
