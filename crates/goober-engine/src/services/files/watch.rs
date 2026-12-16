//! Telling a client that something changed in a workspace it has on screen.
//!
//! There is one watch for each workspace that somebody looks at, however many
//! do. It begins with the first one and ends with the last, also when their
//! connections just end. Without one nothing happens: the system tells what
//! changed, and nobody looks by themselves. So what a watch costs does not
//! depend on how large the workspace is or how many others there are.
//!
//! What a client is told is that it should look again, and not what it would
//! see. So it does not matter when several changes become one message.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Duration;
use std::{fs, mem};

use goober_files::{Changes, Refused, Watch, sift};
use goober_protocol::files::{FileLimits, FilesChanged, WatchEnded, WatchFiles};
use goober_store::Id;
use goober_worktree::find_record;
use serde::Serialize;
use tokio::task::AbortHandle;

use super::find::Found;
use super::{Files, FilesError, lock, number, refused};
use crate::connection::AppOrigin;

/// Changes within this time are told at once.
const EVERY: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(super) struct Watches {
    open: HashMap<Id, Open>,
    /// The connections that this service hears of when they end.
    known: HashSet<u64>,
    last: u64,
}

struct Open {
    /// Tells this watch from a later one of the same workspace.
    number: u64,
    watchers: BTreeSet<u64>,
    /// The task that has the watch. Stopping it ends the watch.
    task: AbortHandle,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Watches {
    /// One connection stops looking at a workspace, or at all of them.
    fn leave(&mut self, connection: u64, workspace: Option<&Id>) {
        self.open.retain(|id, open| {
            if workspace.is_none_or(|it| it == id) {
                open.watchers.remove(&connection);
            }
            !open.watchers.is_empty()
        });
    }
}

/// A watch that has begun, with what is needed to make sense of it.
struct Begun {
    watch: Watch,
    found: Found,
    /// Tells the folder from another one with the same path.
    folder: (i32, u64),
    git: Option<GitFiles>,
}

/// Where git keeps the state of a checkout.
struct GitFiles {
    directory: PathBuf,
    state: GitState,
}

/// When which files of git's were changed.
type GitState = [Option<(u64, i64, i64, u64)>; 3];

impl GitFiles {
    /// None for a folder that is not the top of a checkout, and for one whose
    /// repository cannot be read.
    fn find(found: &Found) -> Option<Self> {
        let path = Path::new(&found.path);
        let directory = match &found.repository {
            // What is in the folder says where its record is, but whoever works
            // there can change that.
            Some(repository) => find_record(repository, path).ok()??.git_dir,
            None => {
                let directory = path.join(".git");
                let is_there = directory.symlink_metadata().is_ok_and(|it| it.is_dir());
                is_there.then_some(directory)?
            }
        };
        let state = Self::look(&directory);
        Some(Self { directory, state })
    }

    /// The index changes when something is staged, HEAD when another branch is
    /// checked out, and its log with every commit and reset.
    fn look(directory: &Path) -> GitState {
        ["HEAD", "index", "logs/HEAD"].map(|name| {
            let found = fs::symlink_metadata(directory.join(name)).ok()?;
            Some((found.ino(), found.mtime(), found.mtime_nsec(), found.len()))
        })
    }
}

impl Begun {
    fn begin(found: Found) -> Result<Self, Refused> {
        let folder = found.open()?.id()?;
        let git = GitFiles::find(&found);
        let directory = git.as_ref().and_then(|git| git.directory.to_str());
        let mut paths = vec![found.path.as_str()];
        paths.extend(directory);
        Ok(Self {
            watch: Watch::start(&paths, EVERY)?,
            folder,
            git,
            found,
        })
    }
}

impl Files {
    /// Tell the connection that `origin` came in on when something changes in a
    /// workspace. Asking for it again changes nothing.
    pub async fn watch(&self, origin: &AppOrigin, params: WatchFiles) -> Result<(), FilesError> {
        let _turn = self.inner.turn.lock().await;
        let found = self.find(&params.workspace_id).await?;
        let connection = origin.connection();
        self.hear_of_its_end(origin)?;
        if let Some(open) = self.watches().open.get_mut(&found.id) {
            open.watchers.insert(connection);
            return Ok(());
        }
        if self.watching() >= FileLimits::WATCHES {
            return Err(refused(
                "watch_limit",
                "as many workspaces are watched as can be; end one first",
            ));
        }
        let begun = self.on_drive(move || Begun::begin(found)).await?;
        let mut watches = self.watches();
        watches.last += 1;
        let number = watches.last;
        let id = begun.found.id.clone();
        let task = tokio::spawn(self.clone().follow(number, begun));
        let open = Open {
            number,
            watchers: BTreeSet::from([connection]),
            task: task.abort_handle(),
        };
        watches.open.insert(id, open);
        // It can have ended while the drive was busy, but then its requests have
        // not: nobody has left yet, and this watch goes with the others.
        Ok(())
    }

    /// Not an error when nobody watches it: the watch can just have ended.
    pub async fn unwatch(&self, origin: &AppOrigin, params: WatchFiles) {
        let _turn = self.inner.turn.lock().await;
        if let Ok(id) = Id::parse(&params.workspace_id) {
            self.watches().leave(origin.connection(), Some(&id));
        }
    }

    /// How many workspaces are watched now.
    pub fn watching(&self) -> usize {
        self.watches().open.len()
    }

    fn watches(&self) -> MutexGuard<'_, Watches> {
        lock(&self.inner.watches)
    }

    /// See to it that the watches of a connection end with it.
    fn hear_of_its_end(&self, origin: &AppOrigin) -> Result<(), FilesError> {
        let subscriptions = &self.inner.subscriptions;
        if !subscriptions
            .is_subscribed(origin)
            .map_err(FilesError::Refused)?
        {
            return Err(refused(
                "not_subscribed",
                "changes are told to connections that follow the events; subscribe first",
            ));
        }
        let connection = origin.connection();
        if !self.watches().known.insert(connection) {
            return Ok(());
        }
        let files = self.clone();
        let done = subscriptions.at_end(origin, move || {
            let mut watches = files.watches();
            watches.known.remove(&connection);
            watches.leave(connection, None);
        });
        done.map_err(|err| {
            self.watches().known.remove(&connection);
            FilesError::Refused(err)
        })
    }

    /// Say what changes until there is nothing to look at any more. When nobody
    /// looks, this is stopped.
    async fn follow(self, number: u64, mut begun: Begun) {
        loop {
            let changes = begun.watch.next().await;
            if changes.moved && !self.is_in_place(&begun).await {
                break;
            }
            // When that cannot be read now, the next change will tell.
            if !self.is_still(&begun.found).await.unwrap_or(true) {
                break;
            }
            self.tell(number, &mut begun, changes).await;
        }
        self.end(number, &begun.found.id);
    }

    /// Whether the path still leads to the folder that is watched.
    async fn is_in_place(&self, begun: &Begun) -> bool {
        let (found, folder) = (begun.found.clone(), begun.folder);
        let is_it = self.on_drive(move || Ok(found.open()?.id()? == folder));
        is_it.await.unwrap_or(false)
    }

    async fn tell(&self, watch: u64, begun: &mut Begun, changes: Changes) {
        let missed = changes.missed || changes.moved;
        let found = &begun.found;
        let directory = begun.git.as_ref().and_then(|git| git.directory.to_str());
        let (folders, in_git) = sift(&found.path, directory, &changes.folders);
        let mut git_changed = false;
        if let Some(git) = begun.git.as_mut().filter(|_| in_git || missed) {
            let directory = git.directory.clone();
            let now = self.on_drive(move || Ok(GitFiles::look(&directory))).await;
            git_changed = now.as_ref().ok() != Some(&git.state);
            git.state = now.unwrap_or_default();
        }
        let ignored = self.ignored(&begun.found.id, folders).await;
        let count = ignored.iter().filter(|it| !**it).count();
        if count == 0 && !git_changed && !missed {
            return;
        }
        let id = &begun.found.id;
        let watchers = {
            let watches = self.watches();
            let open = watches.open.get(id).filter(|it| it.number == watch);
            open.map(|open| open.watchers.clone()).unwrap_or_default()
        };
        let message = FilesChanged {
            workspace_id: id.to_string(),
            count: number(count),
            git_changed,
            missed,
        };
        self.push(&watchers, "files.changed", &message);
    }

    fn end(&self, watch: u64, id: &Id) {
        // Whoever asks from here on gets a watch of their own, or hears why not.
        let watchers = {
            let mut watches = self.watches();
            if watches.open.get(id).is_none_or(|it| it.number != watch) {
                return;
            }
            let open = watches.open.remove(id);
            open.map(|mut open| mem::take(&mut open.watchers))
        };
        let message = WatchEnded {
            workspace_id: id.to_string(),
        };
        let watchers = watchers.unwrap_or_default();
        self.push(&watchers, "files.watch_ended", &message);
    }

    /// Send something to these connections.
    fn push(&self, watchers: &BTreeSet<u64>, kind: &str, message: &impl Serialize) {
        // Writing these into memory cannot fail, and they fit into any frame.
        let message = serde_json::to_value(message).unwrap_or_default();
        let subscriptions = &self.inner.subscriptions;
        let _ = subscriptions.live_to(|it| watchers.contains(&it), kind, message);
    }
}
