//! Noticing that something changed in a folder.
//!
//! The system says in which directories, and says so when it has lost track.
//! Nothing here looks at the folder by itself, so one in which nothing happens
//! costs nothing.

use std::collections::BTreeSet;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;

use crate::error::Refused;
use crate::limits::CHANGED;
use crate::open::is_git;
use crate::stream::{Event, News, Stream};

/// What happened since somebody asked the last time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// The directories in which something changed, by their full paths.
    pub folders: BTreeSet<String>,
    /// There was more than this. Everything has to be looked at again.
    pub missed: bool,
    /// A watched directory, or one around it, was moved or removed.
    pub moved: bool,
}

impl Changes {
    fn is_empty(&self) -> bool {
        self.folders.is_empty() && !self.missed && !self.moved
    }
}

/// Watches a few directories, at any depth, until it is dropped.
pub struct Watch {
    _stream: Stream<Waiting>,
    waiting: Arc<Waiting>,
}

/// What nobody has asked for yet. It is all in one place and has a limit, so
/// it does not matter how long nobody does.
#[derive(Default)]
struct Waiting {
    changes: Mutex<Changes>,
    more: Notify,
}

impl Waiting {
    fn lock(&self) -> MutexGuard<'_, Changes> {
        self.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl News for Waiting {
    fn add(&self, events: &mut dyn Iterator<Item = Event<'_>>) {
        let mut changes = self.lock();
        for event in events {
            match event {
                Event::Moved => changes.moved = true,
                Event::Missed => changes.missed = true,
                Event::Changed(_) if changes.missed => {}
                Event::Changed(path) => {
                    let path = path.trim_end_matches('/');
                    if !changes.folders.contains(path) {
                        changes.folders.insert(path.to_owned());
                    }
                }
            }
            if changes.folders.len() > CHANGED {
                changes.missed = true;
            }
            if changes.missed {
                changes.folders.clear();
            }
        }
        drop(changes);
        self.more.notify_one();
    }
}

impl Watch {
    /// `paths` are absolute and as the system spells them. What changes within
    /// `every` is told at once. Whatever changes after this has returned is
    /// told. Can take as long as the drive does.
    pub fn start(paths: &[&str], every: Duration) -> Result<Self, Refused> {
        let waiting = Arc::<Waiting>::default();
        Ok(Self {
            _stream: Stream::start(paths, every, Arc::clone(&waiting))?,
            waiting,
        })
    }

    /// Returns once something has changed.
    pub async fn next(&self) -> Changes {
        loop {
            let changes = mem::take(&mut *self.waiting.lock());
            if !changes.is_empty() {
                return changes;
            }
            self.waiting.more.notified().await;
        }
    }
}

/// Sort the directories that changed. `folder` is what somebody looks at, and
/// `git` where git keeps its files for it. Returns the paths inside of `folder`,
/// the empty one being the folder itself, and whether something changed in
/// `git`. Whatever else is in a `.git` is left out.
pub fn sift(folder: &str, git: Option<&str>, changed: &BTreeSet<String>) -> (Vec<String>, bool) {
    let mut inside = Vec::new();
    let mut in_git = false;
    for path in changed {
        if git.is_some_and(|git| below(git, path).is_some()) {
            in_git = true;
        } else if let Some(path) = below(folder, path)
            && !path.split('/').any(is_git)
        {
            inside.push(path.to_owned());
        }
    }
    (inside, in_git)
}

/// The way from a directory to something in it, which is empty for itself.
fn below<'a>(directory: &str, path: &'a str) -> Option<&'a str> {
    let rest = path.strip_prefix(directory)?;
    match rest {
        "" => Some(rest),
        rest => rest.strip_prefix('/'),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::testing::{temp_dir, write};

    const EVERY: Duration = Duration::from_millis(50);

    fn start(paths: &[&Path]) -> Watch {
        let paths: Vec<_> = paths.iter().map(|it| it.to_str().expect("text")).collect();
        Watch::start(&paths, EVERY).expect("watches")
    }

    /// Wait until this path was told. The system can also tell of what was there
    /// before.
    async fn until(watch: &Watch, path: &Path) -> Changes {
        loop {
            let changes = watch.next().await;
            let path = path.to_str().expect("text");
            if changes.missed || changes.moved || changes.folders.contains(path) {
                return changes;
            }
        }
    }

    #[tokio::test]
    async fn changes_at_any_depth_are_told() {
        let (_dir, real) = temp_dir();
        fs::create_dir_all(real.join("a/b")).expect("create");
        fs::create_dir_all(real.join("other")).expect("create");
        let watch = start(&[&real.join("a")]);
        write(&real.join("other/file"), "x");
        write(&real.join("a/b/file"), "x");
        let changes = until(&watch, &real.join("a/b")).await;
        assert!(!changes.missed && !changes.moved);
        let other = real.join("other");
        assert!(!changes.folders.contains(other.to_str().expect("text")));
        fs::remove_file(real.join("a/b/file")).expect("remove");
        until(&watch, &real.join("a/b")).await;
    }

    #[tokio::test]
    async fn a_folder_that_is_moved_is_noticed() {
        let (_dir, real) = temp_dir();
        fs::create_dir_all(real.join("around/a")).expect("create");
        let watch = start(&[&real.join("around/a")]);
        fs::rename(real.join("around"), real.join("gone")).expect("rename");
        while !watch.next().await.moved {}
        // It is back, and what happens in it is told as before.
        fs::rename(real.join("gone"), real.join("around")).expect("rename");
        write(&real.join("around/a/file"), "x");
        loop {
            let folders = watch.next().await.folders;
            if folders.iter().any(|it| it.ends_with("/around/a")) {
                break;
            }
        }
    }

    /// Ending one while events come in, again and again.
    #[tokio::test]
    async fn a_watch_ends_at_any_moment() {
        let (_dir, real) = temp_dir();
        for round in 0..30 {
            let watch = Watch::start(&[real.to_str().expect("text")], Duration::ZERO);
            let watch = watch.expect("watches");
            for number in 0..20 {
                write(&real.join(format!("{number}")), format!("{round}"));
            }
            if round % 2 == 0 {
                watch.next().await;
            }
            drop(watch);
        }
    }

    #[tokio::test]
    async fn what_nobody_asks_for_has_a_limit() {
        let waiting = Waiting::default();
        let path = |number: usize| format!("/a/{number}/");
        let add = |waiting: &Waiting, paths: &[String]| {
            waiting.add(&mut paths.iter().map(|it| Event::Changed(it)));
        };
        let first: Vec<_> = (0..CHANGED).map(path).collect();
        add(&waiting, &first);
        // The same ones again are no more.
        add(&waiting, &first);
        let changes = waiting.lock().clone();
        assert_eq!((changes.folders.len(), changes.missed), (CHANGED, false));
        assert!(changes.folders.contains("/a/0"));
        add(&waiting, &[path(CHANGED)]);
        for _ in 0..2 {
            let changes = waiting.lock().clone();
            assert_eq!((changes.folders.len(), changes.missed), (0, true));
            add(&waiting, &first);
        }
    }

    #[test]
    fn git_is_told_apart() {
        let sift = |git, paths: &[&str]| {
            let paths = paths.iter().map(|it| (*it).to_owned()).collect();
            super::sift("/w", git, &paths)
        };
        let inside = |paths: &[&str]| paths.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        let paths = [
            "/w",
            "/w/.git",
            "/w/.git/objects/ab",
            "/w/a",
            "/w/a/.GIT",
            "/w/a/.git/x",
            "/w/.github",
            "/wide",
            "/",
            "/repo/.git/worktrees/w",
        ];
        let all = inside(&["", ".github", "a"]);
        assert_eq!(sift(None, &paths), (all.clone(), false));
        assert_eq!(sift(Some("/w/.git"), &paths), (all.clone(), true));
        assert_eq!(sift(Some("/repo/.git/worktrees/w"), &paths), (all, true));
        assert_eq!(sift(Some("/w/.git"), &["/w/a"]), (inside(&["a"]), false));
        assert_eq!(sift(Some("/w/.git"), &["/w/a/.git"]), (vec![], false));
    }
}
