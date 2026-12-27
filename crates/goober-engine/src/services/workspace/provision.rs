//! Who makes the worktree of a new project.
//!
//! This service knows nothing about git. Whoever does implements
//! [`Provisioner`] and hands it to
//! [`Workspace::provide_worktrees`](super::Workspace::provide_worktrees). Then
//! `project.create` with a worktree goes like this:
//!
//! 1. [`Provisioner::plan`] decides everything and changes nothing.
//! 2. The project and its workspace are stored, in the state `creating`. From
//!    here on the path and the name are taken, and a crash leaves a row that
//!    says what was being made.
//! 3. [`PlannedWorktree::create`] makes it and moves the workspace on to its
//!    next state with events of its own.
//! 4. If that fails, the project is taken back and its text is purged, so the
//!    client finds nothing but the error. One with a session by then stays, with
//!    a workspace that is `missing`.
//!
//! Before a project is purged, and after one was taken back,
//! [`Provisioner::let_go`] is asked.

use std::path::PathBuf;
use std::pin::Pin;

use goober_protocol::workspace::NewWorktree;
use goober_store::{Actor, Id};

use super::WorkspaceError;

/// Work that goes on for a while. It may start git, which can take minutes, so
/// it must not hold a transaction.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, WorkspaceError>> + Send + 'a>>;

/// A project that is about to be made. Nothing is stored yet.
#[derive(Debug, Clone)]
pub struct NewProject {
    /// Who asked for it, and who the events of making it belong to.
    pub actor: Actor,
    pub project: Id,
    pub workspace: Id,
    /// The name as it will be stored.
    pub name: String,
    pub worktree: NewWorktree,
}

pub trait Provisioner: Send + Sync {
    /// The directory that worktrees are made in, which need not exist yet.
    /// Folder projects stay out of it.
    fn root(&self) -> Pending<'_, PathBuf>;

    /// Check the request and settle what the worktree will be.
    ///
    /// What this returns can hold a lock, for example one per repository. It
    /// is kept until the worktree is made or given up.
    fn plan(&self, new: NewProject) -> Pending<'_, Box<dyn PlannedWorktree>>;

    /// The project of this workspace is closed and is to be purged, or it was
    /// taken back. End what still goes on there, and delete what is kept about it
    /// outside of the database. Nothing is purged when this fails.
    fn let_go(&self, _workspace: Id) -> Pending<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

pub trait PlannedWorktree: Send {
    fn worktree(&self) -> &Worktree;

    /// Make it. Both rows exist by now, and the workspace is in the state
    /// `creating`.
    ///
    /// An error means that nothing is left behind: no directory, no branch, and
    /// no rows that refer to the project. If something is, and it cannot be
    /// removed without a doubt, say so in the state of the workspace and return
    /// no error. The rows stay then, and tell the user where it is.
    fn create(self: Box<Self>) -> Pending<'static, ()>;
}

/// What is stored about a worktree.
#[derive(Debug, Clone)]
pub struct Worktree {
    pub repository: Id,
    /// The name of its directory.
    pub name: String,
    /// Absolute, and spelled as [`std::fs::canonicalize`] will spell it once it
    /// exists.
    pub path: String,
    pub branch: String,
    pub base_ref: String,
    /// The full id of the commit it starts from.
    pub base_commit: String,
}
