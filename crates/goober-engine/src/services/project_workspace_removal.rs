//! Moving workspaces to the Trash, getting them back, and giving them up.
//!
//! The folder of a workspace can have work in it that exists nowhere else. So
//! nothing here deletes it, or anything in it. It goes to the Trash by the
//! system's own call, in one piece, or it stays. What can go is git's record of
//! the worktree, which a folder that comes back gets a new one of.
//!
//! **Before.** The user is told what is in there ([`report`](Removal::report)).
//! Saying yes goes for what they saw: the answer has the seal of that report,
//! and when the folder is not as it was, they are asked again. It is refused
//! while something runs in it, when Goober did not make it, and when what is at
//! its path is not the folder that was made, or has another project or worktree
//! in it.
//!
//! **Meanwhile.** This is what is there when the engine ends after each step,
//! and what the next one makes of it:
//!
//! | After | Folder | Git's record | State | The next engine |
//! |---|---|---|---|---|
//! | Nothing yet | In place | Whole | As before | |
//! | It is said that it goes | In place | Whole | `removing` | Puts the state back |
//! | Commits on no branch got one | In place | Whole | `removing` | The same. The branch stays |
//! | It went | In the Trash | Whole | `removing` | Says `trashed`, without knowing where. Clears the record |
//! | That is stored | In the Trash | Whole | `trashed` | Clears the record |
//! | The record names no folder | In the Trash | Marked | `trashed` | Clears the record |
//! | The record is cleared | In the Trash | Gone | `trashed` | |
//!
//! **After.** `recover` makes a worktree of the folder again if it is back, and
//! otherwise a new folder from the branch, which always stays.
//!
//! The path can lead to another folder between the last look and the system's
//! call, which takes nothing but a path. So the folder stays open, and is looked
//! for afterwards: if another one went to the Trash, that is put back.
//!
//! Names, paths, branches and what a report says are content. They go to the
//! client that asked, and are in no event, log or error.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use goober_protocol::message::ErrorBody;
use goober_protocol::project_workspace_removal::{
    RecoverWorkspace, RemoveWorkspace, ReportGroup, ReportItem, ReportKind, WorkspaceRemoval,
    WorkspaceReport,
};
use goober_protocol::workspace::{ById, WorkspaceState};
use goober_store::{Actor, Id};
use goober_trash::Trash;
use goober_worktree::report::Kind;
use goober_worktree::{Cleared, Linked, Report, Repository, Seen, look_at, put_back};
use tokio::sync::OwnedMutexGuard;
use tokio::time::{sleep, timeout};

use crate::connection::AppOrigin;
use crate::registry::Registry;

use super::project_workspace::{Known, ProjectWorkspaces, Slot, blocking, refused};
use super::workspace::WorkspaceError;

mod recover;
mod tree;

use tree::{Did, InTrash, Table, Tree};

/// The commands of this service. Copies are the same service.
#[derive(Clone)]
pub struct Removal {
    workspaces: ProjectWorkspaces,
    trash: Arc<dyn Trash>,
}

/// A worktree and its repository.
struct Ground {
    tree: Tree,
    path: PathBuf,
    known: Known,
    repository: Repository,
    /// Keeps others from changing the repository through Goober. None for
    /// somebody who only looks.
    _held: Option<OwnedMutexGuard<()>>,
}

/// What is in a worktree, and the worktree.
struct Looked {
    wire: WorkspaceReport,
    report: Report,
    linked: Linked,
}

/// What became of the worktree of a build that did not start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RolledBack {
    /// The folder is in the Trash. Otherwise it is where it was made.
    pub folder_trashed: bool,
    /// The branch is gone. Otherwise it stays.
    pub branch_deleted: bool,
}

impl Removal {
    pub(crate) fn new(workspaces: ProjectWorkspaces, trash: Arc<dyn Trash>) -> Self {
        Self { workspaces, trash }
    }

    // What is in it -----------------------------------------------------------

    /// Say what is in a workspace that a new checkout would not bring back.
    pub async fn report(&self, id: String) -> Result<WorkspaceReport, WorkspaceError> {
        self.report_on(Table::Workspace, id).await
    }

    /// The same for the separate worktree of a build.
    pub async fn report_build_worktree(
        &self,
        id: String,
    ) -> Result<WorkspaceReport, WorkspaceError> {
        self.report_on(Table::BuildWorktree, id).await
    }

    async fn report_on(&self, table: Table, id: String) -> Result<WorkspaceReport, WorkspaceError> {
        let tree = self.find(table, id).await?;
        if !tree.is_worktree {
            return Ok(WorkspaceReport {
                seen: String::new(),
                files_stay: true,
                filters_off: false,
                groups: Vec::new(),
            });
        }
        check_there(&tree)?;
        let ground = self.ground_for(tree, false).await?;
        Ok(self.look_into(&ground).await?.wire)
    }

    async fn find(&self, table: Table, id: String) -> Result<Tree, WorkspaceError> {
        self.workspaces
            .read(move |r| tree::find(r, table, &id))
            .await
    }

    /// Look at the repository of a worktree and take its lock.
    async fn ground(&self, tree: Tree) -> Result<Ground, WorkspaceError> {
        self.ground_for(tree, true).await
    }

    async fn ground_for(&self, tree: Tree, change: bool) -> Result<Ground, WorkspaceError> {
        let purged = || refused("workspace_forgotten", "this workspace was given up");
        let path = PathBuf::from(tree.path.clone().ok_or_else(purged)?);
        let repository = tree.repository.clone().ok_or_else(purged)?;
        let known = self.workspaces.any_repository(repository).await?;
        let Some(common_dir) = known.common_dir.clone() else {
            return Err(refused(
                "repository_removed",
                "the repository of this workspace was removed from Goober; forget the workspace, \
                 and move its folder yourself",
            ));
        };
        let held = if change {
            Some(self.workspaces.hold(&common_dir).await?)
        } else {
            None
        };
        let repository = self.workspaces.at_hand(&known).await?;
        Ok(Ground {
            tree,
            path,
            known,
            repository,
            _held: held,
        })
    }

    /// What is at the path of a worktree. Does not wait for a drive that does
    /// not answer.
    async fn seen(&self, common_dir: &Path, path: &Path) -> Result<Seen, WorkspaceError> {
        let (common_dir, path) = (common_dir.to_owned(), path.to_owned());
        let looking = blocking(move || Ok(look_at(&common_dir, &path)?));
        let limit = self.workspaces.limits().folder;
        timeout(limit, looking).await.unwrap_or_else(|_| {
            Err(refused(
                "workspace_unreadable",
                "the drive with this workspace does not answer",
            ))
        })
    }

    async fn look_into(&self, ground: &Ground) -> Result<Looked, WorkspaceError> {
        let linked = match self
            .seen(&ground.repository.common_dir, &ground.path)
            .await?
        {
            Seen::Linked(linked) => linked,
            Seen::Nothing => {
                return Err(refused(
                    "workspace_missing",
                    "the folder of this workspace is not where it was; recover it or forget it",
                ));
            }
            Seen::Loose(_) | Seen::Other => {
                return Err(refused(
                    "workspace_not_recognized",
                    "what is at the path of this workspace is not the worktree that Goober made, \
                     or git has lost its record of it; recover the workspace, or forget it and \
                     move the folder yourself",
                ));
            }
        };
        let git = self.workspaces.git();
        let files = &ground.known.copy_files;
        let report = git.report(&ground.repository, &linked, files).await?;
        let tree = ground.tree.clone();
        let parked = self.workspaces.read(move |r| Ok(tree.parked(r)?)).await?;
        let wire = wire(&report, &ground.tree, parked);
        Ok(Looked {
            wire,
            report,
            linked,
        })
    }

    // Removing it -------------------------------------------------------------

    /// Move the folder of a workspace to the Trash, if the user has seen what is
    /// in it. The project stays. Only the app can ask for this, for the user.
    pub async fn remove(
        &self,
        _origin: &AppOrigin,
        params: RemoveWorkspace,
    ) -> Result<WorkspaceRemoval, WorkspaceError> {
        self.remove_from(Table::Workspace, params).await
    }

    /// The same for the separate worktree of a build.
    pub async fn remove_build_worktree(
        &self,
        _origin: &AppOrigin,
        params: RemoveWorkspace,
    ) -> Result<WorkspaceRemoval, WorkspaceError> {
        self.remove_from(Table::BuildWorktree, params).await
    }

    async fn remove_from(
        &self,
        table: Table,
        params: RemoveWorkspace,
    ) -> Result<WorkspaceRemoval, WorkspaceError> {
        let service = self.clone();
        finish(async move {
            let tree = service.find(table, params.id).await?;
            if !tree.is_worktree {
                service.give_up(tree).await?;
                return Ok(WorkspaceRemoval::Unlinked);
            }
            let (_slot, tree) = service.take(tree).await?;
            let ground = service.ready_to_go(tree).await?;
            let seen = match params.seen {
                Some(seen) => seen,
                None => {
                    let looked = service.look_into(&ground).await?;
                    check_movable(&looked)?;
                    if !looked.wire.groups.is_empty() {
                        let report = looked.wire;
                        return Ok(WorkspaceRemoval::WorkspaceHasWork { report });
                    }
                    looked.wire.seen
                }
            };
            service.remove_now(&ground, &seen).await
        })
        .await
    }

    /// The right to do something with a worktree, and what is stored about it
    /// from then on. What an earlier engine left half done is settled first.
    async fn take(&self, tree: Tree) -> Result<(Slot, Tree), WorkspaceError> {
        let limit = Instant::now() + self.workspaces.limits().folder;
        let slot = loop {
            if let Some(slot) = self.workspaces.slot(&tree.id)? {
                break slot;
            }
            let now = self.find(tree.table, tree.id.to_string()).await?;
            if now.state == WorkspaceState::SetupRunning {
                self.workspaces.read(move |r| now.check_unused(r)).await?;
                continue;
            }
            // In these states nothing takes long: an engine that has just
            // started looks at what the last one left.
            let soon = check_there(&now).is_ok() || now.state == WorkspaceState::Trashed;
            if !soon || Instant::now() > limit {
                return Err(refused(
                    "workspace_busy",
                    "the workspace is being made, removed or recovered; try again in a moment",
                ));
            }
            sleep(Duration::from_millis(20)).await;
        };
        let tree = self.settle(tree.table, tree.id.to_string()).await?;
        Ok((slot, tree))
    }

    /// Refuse what cannot be seen without looking into the folder.
    async fn ready_to_go(&self, tree: Tree) -> Result<Ground, WorkspaceError> {
        if !tree.is_goobers {
            return Err(refused(
                "workspace_not_ours",
                "Goober did not make this folder, so it does not move it; forget the workspace \
                 instead",
            ));
        }
        check_there(&tree)?;
        let first = tree.clone();
        let free = self.workspaces.read(move |r| {
            first.check_unused(r)?;
            first.check_alone(r)
        });
        free.await?;
        self.ground(tree).await
    }

    /// Say that it goes, look at it once more, and move it.
    async fn remove_now(
        &self,
        ground: &Ground,
        seen: &str,
    ) -> Result<WorkspaceRemoval, WorkspaceError> {
        let tree = ground.tree.clone();
        // From here on no terminal and no agent starts in it.
        let going = self.workspaces.write(move |tx| {
            tree.check_unused(tx)?;
            tree.check_alone(tx)?;
            let event = tree.table.event(Actor::User, Did::Removing, &tree.id);
            let event = event.data("was", tree.state.as_str());
            tree.step(tx, &[tree.state], WorkspaceState::Removing, vec![], event)
        });
        if !going.await?.value {
            return Err(refused(
                "workspace_busy",
                "the workspace has changed just now; try again",
            ));
        }
        match self.move_away(ground, seen).await {
            Ok(Moved::Away { to, rescued }) => {
                self.went(ground, to.clone(), rescued.is_some()).await?;
                Ok(WorkspaceRemoval::Trashed {
                    trash_path: to.path,
                    rescued,
                })
            }
            Ok(Moved::Changed(report)) => {
                self.stays(&ground.tree, "workspace_changed").await?;
                Ok(WorkspaceRemoval::WorkspaceChanged { report })
            }
            Err(err) => {
                let code = match err.code() {
                    "trash_failed" => "trash_failed",
                    "folder_changed" => "folder_changed",
                    _ => "not_moved",
                };
                self.stays(&ground.tree, code).await?;
                Err(err)
            }
        }
    }

    /// An error says that the folder is where it was.
    async fn move_away(&self, ground: &Ground, seen: &str) -> Result<Moved, WorkspaceError> {
        let looked = self.look_into(ground).await?;
        check_movable(&looked)?;
        if looked.wire.seen != seen {
            return Ok(Moved::Changed(looked.wire));
        }
        let git = self.workspaces.git();
        let (linked, head) = (looked.linked, looked.report.head.unwrap_or_default());
        let repository = &ground.repository;
        let rescue = rescue_name(&ground.tree.id);
        let rescued = git.rescue(repository, &linked.git_dir, &rescue).await?;
        let mut to = InTrash {
            path: None,
            inode: linked.inode(),
            branch: head.branch,
            commit: head.commit,
        };
        let trash = Arc::clone(&self.trash);
        let moved = blocking(move || move_to(&*trash, &linked)).await;
        match moved {
            Ok(path) => {
                to.path = path.and_then(|it| it.to_str().map(str::to_owned));
                let rescued = rescued.map(|it| it.branch);
                Ok(Moved::Away { to, rescued })
            }
            Err(err) => {
                if let Some(rescued) = rescued {
                    git.take_back_rescue(repository, &rescued).await;
                }
                Err(err)
            }
        }
    }

    /// Store that the folder is in the Trash, and tidy up after it.
    async fn went(
        &self,
        ground: &Ground,
        to: InTrash,
        rescued: bool,
    ) -> Result<(), WorkspaceError> {
        let tree = ground.tree.clone();
        let stored = self.workspaces.write(move |tx| {
            let text = serde_json::to_string(&to).unwrap_or_default();
            let text = tx.text(InTrash::KIND, text);
            let event = tree.table.event(Actor::User, Did::Trashed, &tree.id);
            let place_known = to.path.is_some();
            let event = event
                .data("rescued", rescued)
                .data("place_known", place_known);
            let set = vec![("trash_content_id", (&text).into())];
            let from = &[WorkspaceState::Removing];
            tree.step(tx, from, WorkspaceState::Trashed, set, event)
        });
        // If this fails, the next one to look finds the folder gone.
        stored.await?;
        self.delete_log(&ground.tree).await;
        self.clear(ground).await;
        Ok(())
    }

    /// Nothing can go wrong for the user any more, so this is not an error. Git
    /// then takes the worktree for one whose folder is missing, and the next
    /// engine tries again.
    async fn clear(&self, ground: &Ground) {
        let git = self.workspaces.git();
        let rescue = rescue_name(&ground.tree.id);
        let cleared = git.clear_record(&ground.repository, &ground.path, &rescue);
        let workspace = &ground.tree.id;
        match cleared.await {
            Ok((Cleared::Gone, _)) => {}
            Ok((Cleared::Kept, _)) => {
                tracing::info!(%workspace, "git's record of a removed workspace stays");
            }
            Err(why) => {
                tracing::warn!(%workspace, why = why.code, "could not clear git's record");
            }
        }
    }

    async fn delete_log(&self, tree: &Tree) {
        if tree.table == Table::Workspace
            && let Err(err) = self.workspaces.delete_log(&tree.id).await
        {
            tracing::warn!(workspace = %tree.id, why = err.code(), "a setup log stays");
        }
    }

    /// Say that the folder was not moved.
    async fn stays(&self, tree: &Tree, code: &'static str) -> Result<(), WorkspaceError> {
        let tree = tree.clone();
        let done = self.workspaces.write(move |tx| {
            let event = tree.table.event(Actor::System, Did::Kept, &tree.id);
            let event = event.data("code", code);
            let was = tree.before(tx)?;
            tree.step(tx, &[WorkspaceState::Removing], was, vec![], event)
        });
        done.await?;
        Ok(())
    }

    // What an engine left -----------------------------------------------------

    /// For the engine to call once, when it starts. Goes on by itself.
    pub(crate) fn recover_all(&self) {
        let service = self.clone();
        tokio::spawn(async move {
            if let Err(err) = service.look_at_all().await {
                tracing::error!(%err, "could not look at workspaces that were being removed");
            }
        });
    }

    async fn look_at_all(&self) -> Result<(), WorkspaceError> {
        let left = self.workspaces.read(|r| {
            let mut all = tree::in_state(r, WorkspaceState::Removing)?;
            all.extend(tree::in_state(r, WorkspaceState::Trashed)?);
            Ok(all)
        });
        for tree in left.await? {
            let id = tree.id.clone();
            if let Err(err) = self.look_at_one(tree).await {
                tracing::warn!(workspace = %id, why = err.code(), "a removed workspace is not settled");
            }
        }
        Ok(())
    }

    async fn look_at_one(&self, tree: Tree) -> Result<(), WorkspaceError> {
        // Somebody does something with it already, and has settled it then.
        let Some(_slot) = self.workspaces.slot(&tree.id)? else {
            return Ok(());
        };
        let tree = self.settle(tree.table, tree.id.to_string()).await?;
        if tree.state != WorkspaceState::Trashed {
            return Ok(());
        }
        let Some(path) = tree.path.clone().map(PathBuf::from) else {
            return Ok(());
        };
        // Reading two small files first, before git is asked anything.
        let common_dir = self.common_dir(&tree).await?;
        let Some(common_dir) = common_dir else {
            return Ok(());
        };
        let has_record = blocking(move || Ok(goober_worktree::has_record(&common_dir, &path)?));
        if has_record.await? {
            let ground = self.ground(tree).await?;
            self.clear(&ground).await;
        }
        Ok(())
    }

    async fn common_dir(&self, tree: &Tree) -> Result<Option<PathBuf>, WorkspaceError> {
        match tree.repository.clone() {
            Some(id) => Ok(self.workspaces.any_repository(id).await?.common_dir),
            None => Ok(None),
        }
    }

    /// Read what is stored, and when it is that the folder is going, find out
    /// whether it went. Only for who has the right to do something with it.
    async fn settle(&self, table: Table, id: String) -> Result<Tree, WorkspaceError> {
        let tree = self.find(table, id.clone()).await?;
        if tree.state != WorkspaceState::Removing {
            return Ok(tree);
        }
        let path = PathBuf::from(tree.path.clone().unwrap_or_default());
        let common_dir = self.common_dir(&tree).await?.unwrap_or_default();
        let seen = self.seen(&common_dir, &path).await?;
        let around = path.parent().map(Path::to_owned).unwrap_or_default();
        let (to, did) = match seen {
            Seen::Linked(_) | Seen::Loose(_) => (None, Did::Kept),
            // Somebody has put something else there, or its drive is not
            // attached. It can have gone to the Trash, or not.
            Seen::Other => (Some(WorkspaceState::Missing), Did::Missing),
            Seen::Nothing if !around.is_dir() => (Some(WorkspaceState::Missing), Did::Missing),
            Seen::Nothing => (Some(WorkspaceState::Trashed), Did::Trashed),
        };
        let done = self.workspaces.write(move |tx| {
            let was = tree.before(tx)?;
            let event = tree.table.event(Actor::System, did, &tree.id);
            let event = match did {
                Did::Missing => event.data("was", was.as_str()),
                Did::Trashed => event.data("rescued", false).data("place_known", false),
                _ => event.data("code", "engine_stopped"),
            };
            let from = &[WorkspaceState::Removing];
            tree.step(tx, from, to.unwrap_or(was), vec![], event)?;
            tree::find(tx, table, &id)
        });
        Ok(done.await?.value)
    }

    // Builds ------------------------------------------------------------------

    /// Take back the worktree that was made for a build which did not start.
    ///
    /// If there is work in it, or the branch has moved, both stay. Otherwise the
    /// folder goes to the Trash, with what git ignores, and the branch goes if
    /// it still is where it was made.
    pub async fn roll_back_build_worktree(&self, id: String) -> Result<RolledBack, WorkspaceError> {
        let service = self.clone();
        finish(async move {
            let tree = service.find(Table::BuildWorktree, id).await?;
            let (_slot, tree) = service.take(tree).await?;
            let ground = service.ready_to_go(tree).await?;
            let looked = service.look_into(&ground).await?;
            check_movable(&looked)?;
            let stay = RolledBack {
                folder_trashed: false,
                branch_deleted: false,
            };
            // Commits of its own are in the report, also when they were made on
            // another branch.
            let ignored = |it: &ReportGroup| it.kind == ReportKind::Ignored && it.checked;
            let head = looked.report.head.clone().unwrap_or_default();
            let tree = &ground.tree;
            let unmoved = head.branch == tree.branch && head.commit == tree.base_commit;
            if !unmoved || !looked.wire.groups.iter().all(ignored) {
                return Ok(stay);
            }
            match service.remove_now(&ground, &looked.wire.seen).await? {
                WorkspaceRemoval::Trashed { .. } => {}
                _ => return Ok(stay),
            }
            let (Some(branch), Some(commit)) = (&tree.branch, &tree.base_commit) else {
                return Ok(stay);
            };
            let git = service.workspaces.git();
            let gone = git.delete_branch_at(&ground.repository, branch, commit);
            Ok(RolledBack {
                folder_trashed: true,
                branch_deleted: gone.await,
            })
        })
        .await
    }
}

enum Moved {
    Away {
        to: InTrash,
        rescued: Option<String>,
    },
    Changed(WorkspaceReport),
}

/// Do it to its end, also when whoever asked is gone. Between the folder going
/// and that being stored is no good place to stop.
async fn finish<T: Send + 'static>(
    job: impl Future<Output = Result<T, WorkspaceError>> + Send + 'static,
) -> Result<T, WorkspaceError> {
    tokio::spawn(job).await.unwrap_or_else(|_| {
        Err(refused(
            "interrupted",
            "this was stopped, or failed, in the middle; look at the workspace again",
        ))
    })
}

/// Only ids, so that it can be in an event and a log.
fn rescue_name(id: &Id) -> String {
    format!("goober/rescued/{id}")
}

/// Whether there should be a folder that can be moved.
fn check_there(tree: &Tree) -> Result<(), WorkspaceError> {
    let (code, message) = match tree.state {
        WorkspaceState::Ready | WorkspaceState::SetupFailed => return Ok(()),
        // `check_unused` says more about it.
        WorkspaceState::SetupRunning => return Ok(()),
        WorkspaceState::Missing => (
            "workspace_missing",
            "the folder of this workspace is not where it was; recover it or forget it",
        ),
        WorkspaceState::Trashed => (
            "workspace_trashed",
            "the folder of this workspace is in the Trash already",
        ),
        WorkspaceState::Forgotten => ("workspace_forgotten", "this workspace was given up"),
        WorkspaceState::Creating | WorkspaceState::Removing => (
            "workspace_busy",
            "the workspace is being made, removed or recovered; try again in a moment",
        ),
    };
    Err(refused(code, message))
}

/// Refuse what moving would break, whatever the user says.
fn check_movable(looked: &Looked) -> Result<(), WorkspaceError> {
    if looked.linked.locked {
        return Err(refused(
            "workspace_locked",
            "this worktree is locked; `git worktree unlock` unlocks it",
        ));
    }
    if looked.report.group(Kind::NestedWorktree).is_some() {
        return Err(refused(
            "workspace_has_nested_worktree",
            "there is another git worktree inside of this workspace, or a repository that has \
             worktrees elsewhere; moving it would break them, so move that away first",
        ));
    }
    Ok(())
}

/// Move the folder, and make sure that it was this one. Returns where it is.
fn move_to(trash: &dyn Trash, linked: &Linked) -> Result<Option<PathBuf>, WorkspaceError> {
    let changed = || {
        refused(
            "folder_changed",
            "the folder of this workspace was moved or replaced just now, so nothing was removed",
        )
    };
    let failed = || {
        refused(
            "trash_failed",
            "macOS could not move the folder to the Trash; it is where it was, and nothing in it \
             was changed",
        )
    };
    if !linked.is_in_place() {
        return Err(changed());
    }
    let moved = trash.trash(linked.path());
    let now = linked.now_at();
    let is_there = now.as_deref() == Some(linked.path());
    let Ok(item) = moved else {
        return Err(if is_there { failed() } else { changed() });
    };
    let number = |path: &Path| path.symlink_metadata().ok().map(|it| it.ino());
    if let Some(item) = &item.resulting_path
        && now.as_deref() != Some(item)
        && let Some(other) = number(item).filter(|it| *it != linked.inode())
    {
        // Another folder had taken its place. Nobody wanted that one removed.
        if put_back(item, other, linked.path()).is_err() {
            return Err(refused(
                "folder_changed",
                "another folder was at the path of this workspace just now, and went to the \
                 Trash instead; it could not be put back, so get it out of there",
            ));
        }
        return Err(changed());
    }
    if is_there {
        return Err(failed());
    }
    Ok(now.or(item.resulting_path))
}

fn wire(report: &Report, tree: &Tree, parked: Vec<String>) -> WorkspaceReport {
    let count = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let mut seal = vec![tree.table.as_str(), tree.id.as_str()];
    seal.extend(parked.iter().map(String::as_str));
    let seen = report.seal(&seal);
    let mut groups: Vec<_> = report
        .groups
        .iter()
        .map(|group| ReportGroup {
            kind: kind(group.kind),
            checked: group.checked,
            count: count(group.count),
            items: group
                .items
                .iter()
                .map(|item| ReportItem {
                    text: item.text.clone(),
                    copied: item.copied,
                })
                .collect(),
        })
        .collect();
    if !parked.is_empty() {
        let item = |text| ReportItem {
            text,
            copied: false,
        };
        groups.push(ReportGroup {
            kind: ReportKind::ParkedRun,
            checked: true,
            count: count(parked.len()),
            items: parked.into_iter().map(item).collect(),
        });
    }
    WorkspaceReport {
        seen,
        files_stay: false,
        filters_off: report.filters_off,
        groups,
    }
}

fn kind(kind: Kind) -> ReportKind {
    match kind {
        Kind::Changed => ReportKind::Changed,
        Kind::Untracked => ReportKind::Untracked,
        Kind::Ignored => ReportKind::Ignored,
        Kind::NestedRepository => ReportKind::NestedRepository,
        Kind::NestedWorktree => ReportKind::NestedWorktree,
        Kind::Hidden => ReportKind::Hidden,
        Kind::DetachedCommit => ReportKind::DetachedCommit,
        Kind::BranchCommit => ReportKind::BranchCommit,
        Kind::Operation => ReportKind::Operation,
        Kind::Submodule => ReportKind::Submodule,
    }
}

/// Everything the app can ask this service for.
#[rustfmt::skip]
pub(super) fn register(registry: &mut Registry, service: &Removal) {
    let mut on = Methods { registry, service: service.clone() };
    on.add("workspace.report", |it, _, p: ById| async move { it.report(p.id).await });
    on.add("workspace.remove", |it, origin, p: RemoveWorkspace| async move { it.remove(&origin, p).await });
    on.add("workspace.recover", |it, _, p: RecoverWorkspace| async move { it.recover(p).await });
    on.add("workspace.restore_from_trash", |it, _, p: ById| async move { it.restore_from_trash(p.id).await });
    on.add("workspace.forget", |it, origin, p: ById| async move { it.forget(&origin, p.id).await });
    on.add("workspace.delete_merged_branch", |it, origin, p: ById| async move {
        it.delete_merged_branch(&origin, p.id).await
    });
    on.add("worktree.report", |it, _, p: ById| async move { it.report_build_worktree(p.id).await });
    on.add("worktree.remove", |it, origin, p: RemoveWorkspace| async move { it.remove_build_worktree(&origin, p).await });
}

struct Methods<'a> {
    registry: &'a mut Registry,
    service: Removal,
}

impl Methods<'_> {
    fn add<P, R, F, Fut>(&mut self, name: &'static str, job: F)
    where
        P: serde::de::DeserializeOwned + Send + 'static,
        R: serde::Serialize,
        F: Fn(Removal, AppOrigin, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, WorkspaceError>> + Send + 'static,
    {
        let service = self.service.clone();
        self.registry
            .method(name, move |origin: AppOrigin, params: P| {
                let done = job(service.clone(), origin, params);
                async move { done.await.map_err(ErrorBody::from) }
            });
    }
}

/// Moving a folder away needs the user, so only the app can ask for it. This
/// compiles:
///
/// ```
/// use goober_engine::AppOrigin;
/// use goober_engine::project_workspace_removal::Removal;
/// use goober_protocol::project_workspace_removal::RemoveWorkspace;
///
/// async fn remove(service: &Removal, origin: &AppOrigin) {
///     let _ = service.remove(origin, RemoveWorkspace::default()).await;
/// }
/// ```
///
/// and this, for somebody without an origin, does not:
///
/// ```compile_fail
/// use goober_engine::AppOrigin;
/// use goober_engine::project_workspace_removal::Removal;
/// use goober_protocol::project_workspace_removal::RemoveWorkspace;
///
/// async fn remove(service: &Removal, origin: &AppOrigin) {
///     let _ = service.remove(RemoveWorkspace::default()).await;
/// }
/// ```
#[cfg(doctest)]
pub mod removal_origin {}
