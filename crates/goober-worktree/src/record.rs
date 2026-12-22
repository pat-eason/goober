//! What git has written down about a worktree.
//!
//! A worktree has a `.git` file that says where its record is, and whoever works
//! in it can change that file. So the record is looked for from the other end,
//! in the repository, by the path that is written in it.

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;

use crate::error::Refused;
use crate::place::real_path;

/// More worktrees than anybody has.
const MOST: usize = 10_000;

/// Longer than a path can be.
const LINE: u64 = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The directory with the index and the HEAD of this worktree.
    pub git_dir: PathBuf,
    /// Git was still filling the worktree, or was stopped while it did.
    pub unfinished: bool,
}

/// The record of the worktree at `path`, which need not exist any more.
pub fn find_record(common_dir: &Path, path: &Path) -> Result<Option<Record>, Refused> {
    let unreadable = |_| {
        Refused::new(
            "repository_unreadable",
            "git's own files of this repository cannot be read",
        )
    };
    let entries = match fs::read_dir(common_dir.join("worktrees")) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        entries => entries.map_err(unreadable)?,
    };
    let wanted = path.join(".git");
    for entry in entries.take(MOST) {
        let git_dir = entry.map_err(unreadable)?.path();
        let Some(line) = first_line(&git_dir.join("gitdir")) else {
            continue;
        };
        // Relative to the record in some repositories.
        if clean(&git_dir.join(line)) == wanted {
            return Ok(Some(Record {
                unfinished: is_unfinished(&git_dir),
                git_dir,
            }));
        }
    }
    Ok(None)
}

/// The reason git gives for its own lock on a worktree that it is making.
pub(crate) fn is_unfinished(git_dir: &Path) -> bool {
    first_line(&git_dir.join("locked")).is_some_and(|it| it == "initializing")
}

pub(crate) fn first_line(path: &Path) -> Option<String> {
    line_of(open(path)?)
}

/// The first line of a file that was opened without waiting.
pub(crate) fn line_of(file: fs::File) -> Option<String> {
    text_of(file)?.lines().next().map(str::to_owned)
}

/// Whether git goes to the repository in `common_dir` for the branches of a
/// checkout. It reads the place of what is shared from a file in the record, and
/// for branches it does so even when it is told another place with
/// `GIT_COMMON_DIR`.
pub(crate) fn shares_with(git_dir: &Path, common_dir: &Path) -> bool {
    let file = git_dir.join("commondir");
    if git_dir == common_dir {
        // Git would go by one in a main checkout as well.
        return file
            .symlink_metadata()
            .is_err_and(|err| err.kind() == io::ErrorKind::NotFound);
    }
    // Git takes all of the text for the path.
    let text = open(&file).and_then(text_of);
    let place = text.and_then(|it| real_path(&git_dir.join(it.trim_end_matches(['\n', '\r']))));
    place.as_deref() == Some(common_dir)
}

/// Never waits, as opening a pipe in the place of the file would.
fn open(path: &Path) -> Option<fs::File> {
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits().cast_signed())
        .open(path)
        .ok()
}

fn text_of(file: fs::File) -> Option<String> {
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(LINE).read_to_string(&mut text).ok()?;
    Some(text)
}

/// Take `..` out of a path by its names.
pub(crate) fn clean(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            part => clean.push(part),
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::temp_dir;

    #[test]
    fn records_are_found_by_path() {
        let (_dir, real) = temp_dir();
        assert_eq!(find_record(&real, Path::new("/w/one")), Ok(None));
        let add = |name: &str, file: &str, text: &str| {
            let dir = real.join("worktrees").join(name);
            fs::create_dir_all(&dir).expect("create");
            fs::write(dir.join(file), text).expect("write");
            dir
        };
        let one = add("one", "gitdir", "/w/one/.git\n");
        let two = add("one1", "gitdir", "/w/other/one/.git\n");
        add("one1", "locked", "initializing");
        let near = format!("{}/w/.git", real.display());
        let three = add("three", "gitdir", "../../w/.git\n");
        add("three", "locked", "on a drive");
        add("empty", "gitdir", "");
        let pipe = add("pipe", "x", "").join("gitdir");
        crate::testing::pipe(&pipe);

        let find = |path: &str| find_record(&real, Path::new(path)).expect("reads");
        let record = |git_dir, unfinished| {
            Some(Record {
                git_dir,
                unfinished,
            })
        };
        assert_eq!(find("/w/one"), record(one, false));
        assert_eq!(find("/w/other/one"), record(two, true));
        assert_eq!(find(near.trim_end_matches("/.git")), record(three, false));
        assert_eq!(find("/w"), None);
    }
}
