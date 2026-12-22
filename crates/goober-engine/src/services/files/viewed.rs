//! Which files the user has marked as viewed.
//!
//! A mark is for the contents that were on screen. It counts for as long as the
//! file has these, so whatever writes to the file afterwards takes the mark away
//! without knowing of it. When nobody can say what is in a file, it is not shown
//! as viewed.
//!
//! The marks are in the database, without the path of any file, and no event
//! tells of them. This is the only thing here that writes to it.

use std::time::Instant;

use goober_files::Root;
use goober_protocol::changes::{ListViewed, MarkViewed, UnmarkViewed, ViewedFiles, ViewedMark};
use goober_store::{Viewed, WriteTx};
use goober_worktree::changes::FILES;

use super::find::{find, ready};
use super::{Files, FilesError, WAIT, refused};

impl Files {
    /// Mark a file, if it still has the contents that were on screen.
    pub async fn mark_viewed(&self, params: MarkViewed) -> Result<(), FilesError> {
        let found = self.find(&params.workspace_id).await?;
        let (id, path) = (found.id.clone(), params.path.clone());
        let now = self.on_drive(move || found.open()?.content_id(&path));
        if now.await?.as_ref() != Some(&params.content_id) {
            return Err(refused(
                "file_changed",
                "this file is not as it was on screen; look at it again",
            ));
        }
        self.store(move |tx| {
            // Nothing would take a mark away that came after its workspace had
            // been forgotten.
            ready(find(tx, &id)?)?;
            Ok(tx.mark_viewed(id.as_str(), &params.path, &params.content_id)?)
        })
        .await
    }

    /// Take the mark of a file away, if it has one.
    pub async fn unmark_viewed(&self, params: UnmarkViewed) -> Result<(), FilesError> {
        let id = self.find(&params.workspace_id).await?.id;
        self.store(move |tx| Ok(tx.unmark_viewed(id.as_str(), &params.path)?))
            .await
    }

    /// Change the marks in the database. `check-git-commands.sh` lets only this
    /// line through.
    async fn store(
        &self,
        change: impl FnOnce(&mut WriteTx<'_>) -> Result<(), FilesError> + Send + 'static,
    ) -> Result<(), FilesError> {
        let done = self.inner.database.run(|store| store.write(change));
        done.await.map(drop)
    }

    /// Say of each of these files whether it was viewed.
    pub async fn viewed_list(&self, params: ListViewed) -> Result<ViewedFiles, FilesError> {
        if params.paths.len() > FILES {
            return Err(refused(
                "too_many_files",
                "that is more files than a list of changes has",
            ));
        }
        let found = self.find(&params.workspace_id).await?;
        let id = found.id.clone();
        let viewed = self.inner.database.run(move |store| {
            let viewed = store.read(|r| r.viewed(id.as_str()));
            viewed.map_err(FilesError::from)
        });
        let viewed = viewed.await?;
        // Marks that nobody could check in time are better than no answer.
        let until = Instant::now() + WAIT / 2;
        let look = move || Ok(marks(&found.open()?, &viewed, &params.paths, until));
        let marks = self.on_drive(look).await?;
        Ok(ViewedFiles { marks })
    }
}

/// Only files with a mark are read, and none after `until`.
fn marks(
    root: &Root,
    viewed: &Viewed,
    paths: &[String],
    until: Instant,
) -> Vec<Option<ViewedMark>> {
    let mark = |path: &String| {
        let mark = viewed.of(path)?;
        let now = match Instant::now() < until {
            true => root.content_id(path).ok().flatten(),
            false => None,
        };
        Some(match now {
            None => ViewedMark::Unknown,
            Some(now) if viewed.is_for(mark, path, &now) => ViewedMark::Viewed,
            Some(_) => ViewedMark::Changed,
        })
    };
    paths.iter().map(mark).collect()
}

#[cfg(test)]
mod tests {
    use goober_store::Store;

    use super::*;

    #[test]
    fn a_mark_that_nobody_checked_in_time_is_not_shown_as_viewed() {
        let dir = tempfile::Builder::new()
            .prefix("gb-")
            .tempdir_in("/tmp")
            .expect("temporary directory");
        let folder = dir.path().canonicalize().expect("exists");
        let store = Store::open(&folder.join("data")).expect("opens");
        std::fs::write(folder.join("a"), "one").expect("writes");
        let root = Root::open(&folder).expect("opens");
        let seen = root.content_id("a").expect("reads").expect("has one");
        let marked = store.write(move |tx| tx.mark_viewed("here", "a", &seen));
        marked.expect("marks");
        let viewed = store.read(|r| r.viewed("here")).expect("reads");

        let paths = ["a", "b"].map(str::to_owned);
        let now = Instant::now();
        let in_time = marks(&root, &viewed, &paths, now + WAIT);
        assert_eq!(in_time, [Some(ViewedMark::Viewed), None]);
        let too_late = marks(&root, &viewed, &paths, now);
        assert_eq!(too_late, [Some(ViewedMark::Unknown), None]);
    }
}
