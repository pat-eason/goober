//! Making a worktree.
//!
//! In this order, so that at every step it is certain what is Goober's own and
//! can be taken back:
//!
//! 1. The directory. Making it fails if anything has its name.
//! 2. The branch, from the id of a commit. Making it fails if there is one.
//! 3. The worktree, in that directory and on that branch.
//!
//! When the third step fails, git removes what it has put into the directory.
//! Then Goober removes the directory if it is empty, and the branch if it still
//! is where it was made. Anything that is not so stays as it is, and the caller
//! is told. Goober never empties a directory.
//!
//! A branch that somebody else has made is opened without the second step, and
//! stays as it is whatever goes wrong. For one that was fetched, the second step
//! also writes into the settings of the repository what the new branch follows.
//! Taking the branch back takes that away as well.

use std::path::PathBuf;

use crate::error::Refused;
use crate::git::{Git, Takes};
use crate::leave::Branch;
use crate::place::{Directory, Place};
use crate::repository::{Base, Repository};

/// A worktree to make. Hold the lock of the repository.
#[derive(Debug, Clone)]
pub struct NewWorktree {
    pub repository: Repository,
    pub place: Place,
    /// Without `refs/heads/`.
    pub branch: String,
    pub base: Base,
    pub start: Start,
}

/// How a worktree gets its branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// It is made from the base.
    New,
    /// The same, and it follows the base, which is a branch of a remote.
    Fetched,
    /// It is there, and the base is the branch itself.
    Existing,
}

/// A worktree that was made.
#[derive(Debug)]
pub struct Made {
    directory: Directory,
}

impl Made {
    pub fn path(&self) -> PathBuf {
        self.directory.path().to_owned()
    }
}

/// It was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub why: Refused,
    pub left: Left,
    /// What git printed about it, which can be nothing. There are names of files
    /// in it, and what a filter of the repository printed. So it is for the user
    /// to read, and for no event and no log of the engine.
    pub said: String,
}

impl Failure {
    /// Nothing is left, and git has said nothing.
    fn clean(why: Refused) -> Self {
        Self {
            why,
            left: Left::default(),
            said: String::new(),
        }
    }
}

/// What is still there of a worktree that was not made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Left {
    pub directory: bool,
    pub branch: bool,
}

impl Left {
    pub fn nothing(self) -> bool {
        self == Self::default()
    }
}

impl Git {
    pub async fn make_worktree(&self, new: &NewWorktree) -> Result<Made, Failure> {
        if new.start == Start::Existing {
            let place = new.place.clone();
            return self
                .remake_worktree(&new.repository, place, &new.branch)
                .await;
        }
        let directory = make(new.place.clone()).await?;

        let about = new.repository.about();
        let branch = format!("refs/heads/{}", new.branch);
        let commit = new.base.commit.as_str();
        // With nothing as the old value the branch must not exist.
        let make = ["update-ref", "--no-deref", &branch, commit, ""];
        let asked = self.ask(about, Takes::Look, &make, Vec::new()).await;
        let refused = match asked {
            Ok(answer) if answer.worked() => None,
            // Somebody else may have made one since it was looked for.
            Ok(answer) => Some(match self.check_branch(&new.repository, &new.branch).await {
                Err(why) => (why, String::new()),
                Ok(()) => answer.failed(Refused::new(
                    "branch_not_made",
                    "git could not make the branch; another program may be using the repository",
                )),
            }),
            // It was stopped, and may have made it just before. A branch that is
            // there now can as well be somebody else's, so it stays.
            Err(why) => {
                let free = self.check_branch(&new.repository, &new.branch).await;
                return Err(Failure {
                    why,
                    left: Left {
                        directory: !directory.take_back(),
                        branch: free.is_err(),
                    },
                    said: String::new(),
                });
            }
        };
        if let Some((why, said)) = refused {
            return Err(Failure {
                why,
                left: Left {
                    directory: !directory.take_back(),
                    branch: false,
                },
                said,
            });
        }

        if new.start == Start::Fetched
            && let Err((why, said)) = self.follow(new).await
        {
            let directory = !directory.take_back();
            let branch = !self.take_back_branch(new, &branch).await;
            return Err(Failure {
                why,
                left: Left { directory, branch },
                said,
            });
        }
        let filled = self.fill(&new.repository, directory, &new.branch).await;
        let Err(mut failure) = filled else {
            return filled;
        };
        // The branch belongs to what is in the directory, if that stays.
        if !failure.left.directory {
            failure.left.branch = !self.take_back_branch(new, &branch).await;
        }
        Err(failure)
    }

    /// Make a worktree on a branch that is there already. Whatever goes wrong,
    /// the branch stays.
    pub async fn remake_worktree(
        &self,
        repository: &Repository,
        place: Place,
        branch: &str,
    ) -> Result<Made, Failure> {
        let there = self.branch(repository, branch).await;
        there.and_then(check_free).map_err(Failure::clean)?;
        let directory = make(place).await?;
        let filled = self.fill(repository, directory, branch).await;
        filled.map_err(|mut failure| {
            failure.left.branch = false;
            failure
        })
    }

    /// Check `branch` out into `directory`, which is empty. If that fails, the
    /// directory is taken back when it is empty again.
    async fn fill(
        &self,
        repository: &Repository,
        directory: Directory,
        branch: &str,
    ) -> Result<Made, Failure> {
        let path = directory.path().to_owned();
        let path = path.to_str().unwrap_or_default();
        let add = ["worktree", "add", "--quiet", path, branch];
        let asked = self.ask(repository.about(), Takes::Work, &add, Vec::new());
        let left = |stays| Left {
            directory: stays,
            branch: stays,
        };
        let (why, said) = match asked.await {
            Ok(answer) if answer.worked() && directory.is_in_place() => {
                return Ok(Made { directory });
            }
            // Git worked in another place. Nothing of that can be undone.
            Ok(answer) if answer.worked() => {
                return Err(Failure {
                    why: Refused::new(
                        "folder_changed",
                        "the folder of the workspace was moved or replaced while it was made",
                    ),
                    left: left(true),
                    said: String::new(),
                });
            }
            Ok(answer) => answer.failed(Refused::new(
                "worktree_not_made",
                "git could not make the worktree",
            )),
            Err(why) => (why, String::new()),
        };
        Err(Failure {
            why,
            left: left(!directory.take_back()),
            said,
        })
    }

    /// Have the branch that was just made follow its base, so that pulling and
    /// pushing in it need no further words. Nothing is fetched.
    async fn follow(&self, new: &NewWorktree) -> Result<(), (Refused, String)> {
        let base = format!("--set-upstream-to={}", new.base.name);
        let follow = ["branch", "--quiet", &base, &new.branch];
        let asked = self.ask(new.repository.about(), Takes::Look, &follow, Vec::new());
        let answer = asked.await.map_err(|why| (why, String::new()))?;
        if answer.worked() {
            return Ok(());
        }
        Err(answer.failed(Refused::new(
            "branch_not_followed",
            "existing_branch: git could not make a branch that follows this one; start a new \
             branch from it",
        )))
    }

    /// Remove the branch that was just made, if it is still where it was made.
    /// Git compares and removes in one step. Returns whether it is gone.
    async fn take_back_branch(&self, new: &NewWorktree, branch: &str) -> bool {
        let about = new.repository.about();
        if new.start == Start::Fetched {
            // Git refuses when it follows nothing, and then this is done.
            let unfollow = ["branch", "--unset-upstream", &new.branch];
            let _ = self.ask(about, Takes::Look, &unfollow, Vec::new()).await;
        }
        let remove = ["update-ref", "--no-deref", "-d", branch, &new.base.commit];
        let about = new.repository.about();
        let asked = self.ask(about, Takes::Look, &remove, Vec::new()).await;
        asked.is_ok_and(|answer| answer.worked())
            || self
                .check_branch(&new.repository, &new.branch)
                .await
                .is_ok()
    }
}

/// The first step.
async fn make(place: Place) -> Result<Directory, Failure> {
    let made = tokio::task::spawn_blocking(move || place.make()).await;
    made.unwrap_or(Err(INTERRUPTED)).map_err(Failure::clean)
}

/// Whether a worktree can be on this branch.
pub(crate) fn check_free(branch: Option<Branch>) -> Result<(), Refused> {
    match branch {
        None => Err(Refused::new(
            "branch_not_found",
            "the branch of this workspace is not there any more",
        )),
        Some(branch) if branch.checked_out => Err(Refused::new(
            "branch_checked_out",
            "the branch of this workspace is checked out in another worktree; switch that one to \
             another branch first",
        )),
        Some(_) => Ok(()),
    }
}

const INTERRUPTED: Refused = Refused::new("interrupted", "this was interrupted");
