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

use std::path::PathBuf;

use crate::error::Refused;
use crate::git::{Git, Takes};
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    pub why: Refused,
    pub left: Left,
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
        let clean = |why| Failure {
            why,
            left: Left::default(),
        };
        let place = new.place.clone();
        let made = tokio::task::spawn_blocking(move || place.make()).await;
        let directory = made.unwrap_or(Err(INTERRUPTED)).map_err(clean)?;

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
                Err(why) => why,
                Ok(()) => answer.failure(Refused::new(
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
                });
            }
        };
        if let Some(why) = refused {
            return Err(Failure {
                why,
                left: Left {
                    directory: !directory.take_back(),
                    branch: false,
                },
            });
        }

        let path = directory.path().to_owned();
        let path = path.to_str().unwrap_or_default();
        let add = ["worktree", "add", "--quiet", path, &new.branch];
        let why = match self.ask(about, Takes::Work, &add, Vec::new()).await {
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
                    left: Left {
                        directory: true,
                        branch: true,
                    },
                });
            }
            Ok(answer) => answer.failure(Refused::new(
                "worktree_not_made",
                "git could not make the worktree",
            )),
            Err(why) => why,
        };
        // The branch belongs to what is in the directory, if that stays.
        let gone = directory.take_back();
        let branch_gone = gone && self.take_back_branch(new, &branch).await;
        Err(Failure {
            why,
            left: Left {
                directory: !gone,
                branch: !branch_gone,
            },
        })
    }

    /// Remove the branch that was just made, if it is still where it was made.
    /// Git compares and removes in one step. Returns whether it is gone.
    async fn take_back_branch(&self, new: &NewWorktree, branch: &str) -> bool {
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

const INTERRUPTED: Refused = Refused::new("interrupted", "this was interrupted");
