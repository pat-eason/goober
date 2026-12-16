//! Looking whether the folders of workspaces are still there, and putting right
//! what the last engine did not finish. Nothing on the drive is changed, and git
//! is not asked to do anything.

use std::io::ErrorKind;
use std::path::Path;

use goober_protocol::project_workspace::{CheckWorkspaces, WorkspacesChecked};
use goober_protocol::workspace::WorkspaceState;
use goober_store::{Actor, Id, StoreError};
use goober_worktree::{Seen, find_record, look_at};
use tokio::time::timeout;

use crate::services::workspace::WorkspaceError;

use super::repositories;
use super::setup::failed;
use super::state::{self, CREATE_FAILED, Found, MISSING, Why};
use super::{ProjectWorkspaces, blocking, lock};

/// What is where a workspace should be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum There {
    Folder,
    Nothing,
    /// Nobody can say.
    Unknown,
}

/// States in which a folder should be there, or may come back.
const WATCHED: [WorkspaceState; 3] = [
    WorkspaceState::Ready,
    WorkspaceState::SetupFailed,
    WorkspaceState::Missing,
];

impl ProjectWorkspaces {
    /// For the engine to call once, before it serves anybody. Looks at the
    /// database only: a drive could keep everybody waiting.
    pub(crate) async fn recover(&self) -> Result<(), StoreError> {
        let job = |store: &goober_store::Store| {
            store.write(|tx| {
                // Their setup was a child of that engine.
                for found in state::in_state(tx, WorkspaceState::SetupRunning)? {
                    let event = failed(&found.id, "engine_stopped".into());
                    let from = &[WorkspaceState::SetupRunning];
                    state::step(tx, &found.id, from, WorkspaceState::SetupFailed, event)?;
                }
                let unfinished = state::in_state(tx, WorkspaceState::Creating)?;
                Ok::<_, WorkspaceError>(unfinished.into_iter().map(|it| it.id).collect())
            })
        };
        match self.inner.database.run(job).await {
            Ok(done) => *lock(&self.inner.unfinished) = done.value,
            Err(WorkspaceError::Store(err)) => return Err(err),
            // Nothing in there refuses anything.
            Err(WorkspaceError::Refused(_)) => {}
        }
        let service = self.clone();
        tokio::spawn(async move {
            let unfinished = std::mem::take(&mut *lock(&service.inner.unfinished));
            for id in unfinished {
                if let Err(err) = service.look_at_unfinished(id).await {
                    tracing::error!(%err, "could not look at a workspace that was being made");
                }
            }
            if let Err(err) = service.check(CheckWorkspaces::default()).await {
                tracing::error!(%err, "could not look at the folders of workspaces");
            }
        });
        Ok(())
    }

    /// The engine ended while it made this one. Say what became of it.
    async fn look_at_unfinished(&self, id: Id) -> Result<(), WorkspaceError> {
        let text = id.to_string();
        let found = self.read(move |r| {
            let found = state::find(r, &text)?;
            let repository = match &found.repository {
                Some(id) => Some(repositories::find(r, id.as_str())?),
                None => None,
            };
            Ok((found, repository.and_then(|it| it.common_dir)))
        });
        let (found, common_dir) = found.await?;
        let is_there = self.look(&found).await != There::Nothing;
        let path = found.path.clone().unwrap_or_default();
        let record = blocking(move || {
            let record = common_dir.map(|dir| find_record(&dir, Path::new(&path)));
            Ok(record.and_then(Result::ok).flatten())
        });
        let is_whole = is_there && record.await?.is_some_and(|record| !record.unfinished);
        let done = self.write(move |tx| {
            // Git was done, and only the setup is missing. Or it was not, and
            // then `workspace.setup_retry` notices that.
            let (to, event) = if is_whole {
                let event = failed(&id, "engine_stopped".into());
                (WorkspaceState::SetupFailed, event)
            } else {
                let event = state::event(Actor::System, CREATE_FAILED, &id);
                let event = Why::from("engine_stopped").add_to(event);
                let to = if is_there {
                    WorkspaceState::SetupFailed
                } else {
                    WorkspaceState::Missing
                };
                (to, event.data("directory_left", is_there))
            };
            state::step(tx, &id, &[WorkspaceState::Creating], to, event)
        });
        done.await?;
        Ok(())
    }

    /// Look whether the folder of one workspace is there, or those of all, and
    /// store what is new.
    pub async fn check(
        &self,
        params: CheckWorkspaces,
    ) -> Result<WorkspacesChecked, WorkspaceError> {
        let all = self.read(move |r| {
            if let Some(id) = params.id {
                return Ok(vec![state::find(r, &id)?]);
            }
            let mut all = Vec::new();
            for state in WATCHED {
                all.extend(state::in_state(r, state)?);
            }
            Ok(all)
        });
        let mut checked = WorkspacesChecked::default();
        for found in all.await? {
            if !WATCHED.iter().any(|state| found.is(*state)) {
                continue;
            }
            let was_missing = found.is(WorkspaceState::Missing);
            let id = found.id.clone();
            match self.look(&found).await {
                There::Unknown => checked.unknown.push(id.to_string()),
                There::Folder if was_missing => {
                    if self.is_known_to_git(&found).await? && self.is_back(&found).await? {
                        checked.returned.push(id.to_string());
                    }
                }
                There::Nothing if !was_missing => {
                    if self.is_gone(&found).await? {
                        checked.missing.push(id.to_string());
                    }
                }
                There::Folder | There::Nothing => {}
            }
        }
        Ok(checked)
    }

    async fn is_gone(&self, found: &Found) -> Result<bool, WorkspaceError> {
        let id = found.id.clone();
        let was = WorkspaceState::from_name(&found.state).unwrap_or(WorkspaceState::Ready);
        let done = self.write(move |tx| {
            let event = state::event(Actor::System, MISSING, &id).data("was", was.as_str());
            state::step(tx, &id, &[was], WorkspaceState::Missing, event)
        });
        Ok(done.await?.value)
    }

    /// Whether a folder that came back still works. Git can have cleared its
    /// record of it meanwhile. Then it needs `workspace.recover`.
    async fn is_known_to_git(&self, found: &Found) -> Result<bool, WorkspaceError> {
        let (Some(id), Some(path)) = (found.repository.clone(), found.path.clone()) else {
            return Ok(true);
        };
        let Some(common_dir) = self.any_repository(id).await?.common_dir else {
            return Ok(true);
        };
        let looked = blocking(move || Ok(look_at(&common_dir, Path::new(&path))?));
        Ok(matches!(looked.await?, Seen::Linked(_)))
    }

    /// It is what it was before: a setup that had failed is still to be done.
    async fn is_back(&self, found: &Found) -> Result<bool, WorkspaceError> {
        let id = found.id.clone();
        let done = self.write(move |tx| {
            let was = state::before_missing(tx, &id)?;
            let event = state::event(Actor::System, "workspace.returned", &id);
            state::step(tx, &id, &[WorkspaceState::Missing], was, event)
        });
        Ok(done.await?.value)
    }

    /// What is there now. Does not wait for a drive that does not answer.
    async fn look(&self, found: &Found) -> There {
        let Some(path) = found.path.clone() else {
            return There::Unknown;
        };
        let is_worktree = found.is_worktree;
        let look = tokio::task::spawn_blocking(move || look(Path::new(&path), is_worktree));
        match timeout(self.limits().folder, look).await {
            Ok(Ok(there)) => there,
            _ => There::Unknown,
        }
    }
}

/// A link is not the folder, and neither is another one that has no worktree in
/// it.
fn look(path: &Path, is_worktree: bool) -> There {
    let file = if is_worktree {
        path.join(".git").symlink_metadata()
    } else {
        path.symlink_metadata()
    };
    let kind = match file {
        Ok(file) => file.file_type(),
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return There::Nothing;
        }
        Err(_) => return There::Unknown,
    };
    let fits = if is_worktree {
        kind.is_file()
    } else {
        kind.is_dir()
    };
    match path.canonicalize() {
        Ok(real) if fits && real == path => There::Folder,
        Ok(_) => There::Nothing,
        Err(_) => There::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn what_counts_as_the_folder() {
        let dir = tempfile::Builder::new().prefix("gb-").tempdir_in("/tmp");
        let dir = dir.expect("temporary directory");
        let real = dir.path().canonicalize().expect("exists");
        for made in ["tree", "plain", "clone/.git"] {
            fs::create_dir_all(real.join(made)).expect("create");
        }
        fs::write(real.join("tree/.git"), "gitdir: x").expect("write");
        fs::write(real.join("file"), "x").expect("write");
        symlink(real.join("tree"), real.join("link")).expect("link");
        for (name, worktree, folder) in [
            ("tree", There::Folder, There::Folder),
            ("plain", There::Nothing, There::Folder),
            ("clone", There::Nothing, There::Folder),
            ("link", There::Nothing, There::Nothing),
            ("file", There::Nothing, There::Nothing),
            ("gone", There::Nothing, There::Nothing),
            ("file/x", There::Nothing, There::Nothing),
        ] {
            assert_eq!(look(&real.join(name), true), worktree, "{name}");
            assert_eq!(look(&real.join(name), false), folder, "{name}");
        }
    }
}
