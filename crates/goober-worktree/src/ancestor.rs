//! Deleting a branch that Goober made, when nothing can be lost with it.
//!
//! Git compares the branch with the commit that was looked at and deletes it in
//! one step. So a branch that moved in between stays, and no flag that forces
//! anything is needed.

use crate::error::Refused;
use crate::git::{Git, Takes};
use crate::repository::{Repository, UNREADABLE};

impl Git {
    /// Delete `branch`, if all its commits are in `base`, the full name of a
    /// branch or tag.
    pub async fn delete_merged_branch(
        &self,
        repository: &Repository,
        branch: &str,
        base: &str,
    ) -> Result<(), Refused> {
        let there = self.branch(repository, branch).await?;
        let there = there.ok_or(Refused::new(
            "branch_not_found",
            "the branch of this workspace is not there any more",
        ))?;
        if there.checked_out {
            return Err(Refused::new(
                "branch_checked_out",
                "the branch is checked out in a worktree",
            ));
        }
        let not_merged = Refused::new(
            "branch_not_merged",
            "this branch has commits that are not in the one it was made from, so it stays",
        );
        // The id of a commit leads to it only as long as something else does.
        if !base.starts_with("refs/") || base == format!("refs/heads/{branch}") {
            return Err(not_merged);
        }
        let base = format!("{base}^{{commit}}");
        let question = ["merge-base", "--is-ancestor", &there.commit, &base];
        let asked = self.ask(repository.about(), Takes::Work, &question, Vec::new());
        match asked.await?.code {
            Some(0) => {}
            Some(1) => return Err(not_merged),
            _ => {
                return Err(Refused::new(
                    "base_ref_not_found",
                    "what the branch was made from is not there any more",
                ));
            }
        }
        if !self
            .delete_branch_at(repository, branch, &there.commit)
            .await
        {
            return Err(match self.branch(repository, branch).await? {
                Some(now) if now.commit != there.commit => Refused::new(
                    "branch_moved",
                    "there are new commits on this branch, so it stays",
                ),
                _ => UNREADABLE,
            });
        }
        Ok(())
    }

    /// Delete `branch` if it is at this commit and checked out nowhere. Returns
    /// whether it is gone.
    pub async fn delete_branch_at(
        &self,
        repository: &Repository,
        branch: &str,
        commit: &str,
    ) -> bool {
        match self.branch(repository, branch).await {
            Ok(None) => return true,
            Ok(Some(there)) if there.commit == commit && !there.checked_out => {}
            _ => return false,
        }
        let name = format!("refs/heads/{branch}");
        let remove = ["update-ref", "--no-deref", "-d", &name, commit];
        let asked = self.ask(repository.about(), Takes::Look, &remove, Vec::new());
        asked.await.is_ok_and(|answer| answer.worked())
    }
}
