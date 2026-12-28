//! Looking at the files of a workspace.
//!
//! The client names a workspace and something in it, and never a path on the
//! drive. `goober-files` sees to it that nothing outside of the workspace is
//! read, and that nothing is run. Nothing here writes to the workspace. The text
//! of a file, its name and its path go to the connection that asked, and to no
//! log, no event and not to the database.
//!
//! - `find` says which folder belongs to a workspace, and whether it can be
//!   looked at now.
//! - `search` looks for a text in all of them.
//! - `viewed` remembers which files the user has seen, and with which contents.
//! - `watch` tells a client that something changed, while somebody looks.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use goober_files::{Content, Entry, Kind, Refused, Text, There, may_hold_secrets};
use goober_protocol::changes::{ListViewed, MarkViewed, UnmarkViewed};
use goober_protocol::files::{
    FileContent, FileEntry, FileKind, FileList, FileMark, FileMarks, FileState, FileText,
    ListFiles, LongLine, ReadFile, SearchFiles, WatchFiles,
};
use goober_protocol::frame::MAX_CONTROL;
use goober_protocol::message::{Empty, ErrorBody};
use goober_store::Id;
use serde::Serialize;
use tokio::sync::{Mutex as Turn, Semaphore};
use tokio::time::timeout;

use super::workspace::WorkspaceError;
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

mod find;
mod search;
mod viewed;
mod watch;

pub(super) use find::{Found, can_be_read, find_ready};
pub(super) use search::Waits;
use watch::Watches;

/// Why something was not read.
pub type FilesError = WorkspaceError;

/// Where something is on the drive, for a program that the user wants to have it.
pub(super) enum Place {
    File(PathBuf),
    Folder(PathBuf),
}

/// How long a drive may take. One on a network can take for ever.
const WAIT: Duration = Duration::from_secs(10);

/// Files and folders that are read at the same time. One that takes for ever
/// keeps its place, so that such a drive costs a few threads and no more.
const AT_ONCE: usize = 8;

/// The most that an answer may have, with some room for what is around it.
pub(super) const ANSWER: usize = MAX_CONTROL - 4 * 1024;

/// JSON writes one byte as six, at worst. A text this long fits whatever is in
/// it, also with the numbers of 50,000 lines beside it.
const SURELY_FITS: usize = 512 * 1024;

/// The queries of this service. Copies are the same service.
#[derive(Clone)]
pub struct Files {
    inner: Arc<Inner>,
}

struct Inner {
    database: Database,
    subscriptions: Subscriptions,
    places: Arc<Semaphore>,
    searches: Arc<Semaphore>,
    ignored: Mutex<Option<Arc<dyn IgnoreProvider>>>,
    watches: Mutex<Watches>,
    /// Held while a watch begins or ends, so that these happen in the order in
    /// which they were asked for.
    turn: Turn<()>,
}

/// See [`IgnoreProvider::ignored`].
pub type Ignored<'a> = Pin<Box<dyn Future<Output = Result<Vec<bool>, FilesError>> + Send + 'a>>;

/// See [`IgnoreProvider::surely_ignored`].
pub type SurelyIgnored<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Vec<bool>>, FilesError>> + Send + 'a>>;

/// See [`IgnoreProvider::surely_listed`].
pub type SurelyListed<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Vec<String>>, FilesError>> + Send + 'a>>;

/// See [`IgnoreProvider::marks`].
pub type Marks<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Vec<Option<FileMark>>>, FilesError>> + Send + 'a>>;

/// Knows what git says about files, and which ones nobody wants to see because
/// git ignores them. Until somebody provides it all of them are shown.
pub trait IgnoreProvider: Send + Sync {
    /// Say for each of these paths whether it is ignored. They start at the top
    /// of the workspace, and need not exist.
    fn ignored(&self, workspace: &Id, paths: Vec<String>) -> Ignored<'_>;

    /// The same for whoever must not get a file that is ignored. An error means
    /// that nobody can tell, and then none of them may go anywhere. None for all
    /// of them together is a folder that is in no repository, where nothing is
    /// ignored. The paths are those that the drive has.
    fn surely_ignored(&self, _workspace: &Id, _paths: Vec<String>) -> SurelyIgnored<'_> {
        Box::pin(async { Err(nobody_can_say()) })
    }

    /// The other way around, for whoever wants to look through many files: all of
    /// them in this folder that are not ignored. The path is that of a folder or
    /// a file, as the drive has it, and empty for all of the workspace. What is
    /// in the list may be gone, or be a repository. The rest is as for
    /// [`surely_ignored`](Self::surely_ignored).
    fn surely_listed(&self, _workspace: &Id, _path: String) -> SurelyListed<'_> {
        Box::pin(async { Err(nobody_can_say()) })
    }

    /// Say for each of these names in one folder of a workspace which mark it
    /// has. None for all of them together is a folder that is in no repository.
    fn marks(&self, workspace: &Id, folder: String, names: Vec<String>) -> Marks<'_>;
}

fn nobody_can_say() -> FilesError {
    refused(
        "ignored_unknown",
        "nobody can say what git ignores in this folder",
    )
}

impl Files {
    pub(crate) fn new(database: Database, subscriptions: Subscriptions) -> Self {
        Self {
            inner: Arc::new(Inner {
                database,
                subscriptions,
                places: Arc::new(Semaphore::new(AT_ONCE)),
                searches: Arc::new(Semaphore::new(search::AT_ONCE)),
                ignored: Mutex::default(),
                watches: Mutex::default(),
                turn: Turn::default(),
            }),
        }
    }

    pub fn provide_ignored(&self, provider: Arc<dyn IgnoreProvider>) {
        *lock(&self.inner.ignored) = Some(provider);
    }

    /// One folder of a workspace.
    pub async fn list(&self, params: ListFiles) -> Result<FileList, FilesError> {
        let found = self.find(&params.workspace_id).await?;
        let (here, folder) = (found.clone(), params.folder.clone());
        let listing = self.on_drive(move || here.open()?.list(&folder)).await?;
        let names = listing.entries.iter().map(|it| it.name.clone()).collect();
        let (marks, marked) = self.marks(&found.id, params.folder, names).await;
        let entries = listing.entries.into_iter().zip(marked);
        let mut entries: Vec<_> = entries.map(|(it, mark)| entry(it, mark)).collect();
        let all = entries.len();
        if !params.show_ignored {
            entries.retain(|it| it.mark != Some(FileMark::Ignored));
        }
        let ignored = number(all - entries.len());
        let (entries, all_fit) = fit(entries.into_iter(), ANSWER);
        Ok(FileList {
            entries,
            truncated: listing.truncated || !all_fit,
            unnamed: number(listing.unnamed),
            ignored,
            marks,
        })
    }

    /// Where the folder of a workspace is on the drive, and something in it. Only
    /// for a program that the user wants to have it open. What is behind a link
    /// can be anywhere, so nobody is sent there.
    pub(super) async fn place(
        &self,
        workspace: &str,
        path: Option<String>,
    ) -> Result<Place, FilesError> {
        let found = self.find(workspace).await?;
        self.on_drive(move || {
            let folder = PathBuf::from(&found.path);
            let root = found.open()?;
            let Some(path) = path else {
                return Ok(Place::Folder(folder));
            };
            match root.find(&path)? {
                There::File(_) => Ok(Place::File(folder.join(path))),
                There::Folder { .. } => Ok(Place::Folder(folder.join(path))),
                There::Link(_) => Err(Refused::Link),
                There::Nothing => Err(Refused::NotFound),
            }
        })
        .await
    }

    /// One file of a workspace, as text.
    pub async fn read(&self, params: ReadFile) -> Result<FileContent, FilesError> {
        let found = self.find(&params.workspace_id).await?;
        self.on_drive(move || {
            let read = found.open()?.read(&params.path)?;
            let (state, text) = match read.content {
                Content::Text(found) => (FileState::Ok, Some(text(found))),
                Content::TooLarge => (FileState::TooLarge, None),
                Content::Binary => (FileState::Binary, None),
                Content::NotUtf8 => (FileState::NotUtf8, None),
                Content::NotDownloaded => (FileState::NotDownloaded, None),
            };
            let secrets_hint = may_hold_secrets(&params.path);
            let content = |state, text| FileContent {
                state,
                size: read.size,
                secrets_hint,
                text,
            };
            let found = content(state, text);
            let is_long = |it: &FileText| it.text.len() > SURELY_FITS;
            if found.text.as_ref().is_some_and(is_long) && json_size(&found) > ANSWER {
                return Ok(content(FileState::TooLarge, None));
            }
            Ok(found)
        })
        .await
    }

    /// Do something that waits for a drive.
    async fn on_drive<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> Result<T, Refused> + Send + 'static,
    ) -> Result<T, FilesError> {
        let slow = |_| {
            refused(
                "files_timeout",
                "the drive took too long; it may be one on a network that is gone",
            )
        };
        let interrupted = || {
            refused(
                "interrupted",
                "the engine was stopped, or failed, in the middle of this",
            )
        };
        let place = Arc::clone(&self.inner.places).acquire_owned();
        let place = timeout(WAIT, place).await.map_err(slow)?;
        let place = place.map_err(|_| interrupted())?;
        let job = tokio::task::spawn_blocking(move || {
            let _place = place;
            job()
        });
        let done = timeout(WAIT, job).await.map_err(slow)?;
        Ok(done.map_err(|_| interrupted())??)
    }

    fn provider(&self) -> Option<Arc<dyn IgnoreProvider>> {
        lock(&self.inner.ignored).clone()
    }

    /// The marks of these names in a folder. None of them has one when nobody
    /// knows, so none is taken for one that is ignored: what is shown too much
    /// can be seen, and what is missing cannot.
    async fn marks(
        &self,
        workspace: &Id,
        folder: String,
        names: Vec<String>,
    ) -> (FileMarks, Vec<Option<FileMark>>) {
        let none = vec![None; names.len()];
        let Some(provider) = self.provider() else {
            return (FileMarks::Unknown, none);
        };
        match provider.marks(workspace, folder, names).await {
            Ok(Some(marks)) if marks.len() == none.len() => (FileMarks::Known, marks),
            Ok(Some(_)) => (FileMarks::Unknown, none),
            Ok(None) => (FileMarks::None, none),
            Err(err) => {
                tracing::warn!(why = err.code(), "could not tell what git says about files");
                (FileMarks::Unknown, none)
            }
        }
    }

    /// Which of these paths are ignored. None of them when nobody knows.
    async fn ignored(&self, workspace: &Id, paths: Vec<String>) -> Vec<bool> {
        let none = vec![false; paths.len()];
        let Some(provider) = self.provider().filter(|_| !paths.is_empty()) else {
            return none;
        };
        match provider.ignored(workspace, paths).await {
            Ok(ignored) if ignored.len() == none.len() => ignored,
            Ok(_) => none,
            Err(err) => {
                tracing::warn!(why = err.code(), "could not tell which files are ignored");
                none
            }
        }
    }
}

/// As many of these as one answer can have, and whether that is all of them. A
/// name can have 255 bytes, and JSON can write each as six.
pub(super) fn fit<T: Serialize>(
    entries: impl Iterator<Item = T>,
    mut room: usize,
) -> (Vec<T>, bool) {
    let mut fit = Vec::new();
    for entry in entries {
        match room.checked_sub(json_size(&entry) + 1) {
            Some(left) => room = left,
            None => return (fit, false),
        }
        fit.push(entry);
    }
    (fit, true)
}

pub(super) fn json_size(of: &impl Serialize) -> usize {
    // Writing these types into memory cannot fail.
    serde_json::to_vec(of).map_or(usize::MAX - 1, |json| json.len())
}

fn entry(found: Entry, mark: Option<FileMark>) -> FileEntry {
    FileEntry {
        mark,
        name: found.name,
        kind: match found.kind {
            Kind::File => FileKind::File,
            Kind::Folder => FileKind::Folder,
            Kind::Link => FileKind::Link,
            Kind::Other => FileKind::Other,
        },
        size: found.size,
        secrets_hint: found.secrets_hint,
    }
}

fn text(found: Text) -> FileText {
    let long_line = |it: goober_files::LongLine| LongLine {
        line: number(it.line),
        chars: number(it.chars),
    };
    FileText {
        text: found.text,
        lines: number(found.lines),
        truncated: found.truncated,
        long_lines: found.long_lines.into_iter().map(long_line).collect(),
        lone_cr: found.lone_cr.into_iter().map(number).collect(),
    }
}

/// None of these counts can be too large for it: they are limited before.
pub(super) fn number(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

impl From<Refused> for WorkspaceError {
    fn from(why: Refused) -> Self {
        refused(why.code(), why.message())
    }
}

fn refused(code: &'static str, message: &'static str) -> FilesError {
    FilesError::refused(code, message)
}

/// Take a lock even if a thread panicked while holding it. What is behind these
/// is valid at every step.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Everything the app can ask this service for. None of it changes a file.
pub(super) fn register(registry: &mut Registry, files: &Files) {
    let it = files.clone();
    registry.method("files.list", move |_: AppOrigin, params: ListFiles| {
        let it = it.clone();
        async move { it.list(params).await.map_err(ErrorBody::from) }
    });
    let it = files.clone();
    registry.method("files.read", move |_: AppOrigin, params: ReadFile| {
        let it = it.clone();
        async move { it.read(params).await.map_err(ErrorBody::from) }
    });
    let it = files.clone();
    registry.method("files.search", move |_: AppOrigin, params: SearchFiles| {
        let it = it.clone();
        async move { it.search(params).await.map_err(ErrorBody::from) }
    });
    let it = files.clone();
    registry.method(
        "files.watch",
        move |origin: AppOrigin, params: WatchFiles| {
            let it = it.clone();
            async move {
                let done = it.watch(&origin, params).await;
                done.map(|()| Empty {}).map_err(ErrorBody::from)
            }
        },
    );
    let it = files.clone();
    registry.method(
        "files.unwatch",
        move |origin: AppOrigin, params: WatchFiles| {
            let it = it.clone();
            async move {
                it.unwatch(&origin, params).await;
                Ok::<_, ErrorBody>(Empty {})
            }
        },
    );
    let it = files.clone();
    registry.method(
        "files.mark_viewed",
        move |_: AppOrigin, params: MarkViewed| {
            let it = it.clone();
            async move {
                let done = it.mark_viewed(params).await;
                done.map(|()| Empty {}).map_err(ErrorBody::from)
            }
        },
    );
    let it = files.clone();
    registry.method(
        "files.unmark_viewed",
        move |_: AppOrigin, params: UnmarkViewed| {
            let it = it.clone();
            async move {
                let done = it.unmark_viewed(params).await;
                done.map(|()| Empty {}).map_err(ErrorBody::from)
            }
        },
    );
    let it = files.clone();
    registry.method(
        "files.viewed_list",
        move |_: AppOrigin, params: ListViewed| {
            let it = it.clone();
            async move { it.viewed_list(params).await.map_err(ErrorBody::from) }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_fits_into_one_answer() {
        let named = |name: &str| FileEntry {
            name: name.to_owned(),
            kind: FileKind::File,
            size: 1,
            secrets_hint: false,
            mark: Some(FileMark::Untracked),
        };
        let all = |count, name: &str| (0..count).map(|_| named(name)).collect::<Vec<_>>();
        let names = all(5_000, &"x".repeat(255));
        let (entries, all_fit) = fit(names.clone().into_iter(), ANSWER);
        assert_eq!((entries, all_fit), (names, true));
        let (entries, all_fit) = fit(all(5_000, &"\u{1}".repeat(255)).into_iter(), ANSWER);
        assert!(!all_fit && entries.len() > 2_000);
        assert!(json_size(&entries) <= ANSWER);
    }

    #[test]
    fn a_text_that_surely_fits_does() {
        let content = FileContent {
            state: FileState::Ok,
            size: u64::MAX,
            secrets_hint: true,
            text: Some(FileText {
                text: "\u{1}".repeat(SURELY_FITS),
                lines: u32::MAX,
                truncated: true,
                long_lines: vec![
                    LongLine {
                        line: u32::MAX,
                        chars: u32::MAX,
                    };
                    SURELY_FITS / 5_000
                ],
                lone_cr: (0..50_000).collect(),
            }),
        };
        assert!(json_size(&content) <= ANSWER);
    }
}
