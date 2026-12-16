//! Copying files that git ignores, such as `.env`, from the main checkout into
//! a new worktree.
//!
//! Such a file often holds secrets. So it must not end up anywhere else, must
//! not become something that git would commit, and must not replace anything:
//!
//! - Both ends are walked from an open directory, one name at a time, and a
//!   link anywhere on the way is refused. What is read and written afterwards
//!   is what was opened then.
//! - Git has to ignore the file in the main checkout **and** in the worktree,
//!   whose commit can have other rules.
//! - Everything is checked before the first file is written.
//! - A file is written under another name outside of the worktree and then moved
//!   into its place, which fails if there is something. So the place never has
//!   half a file, and nothing is replaced.
//!
//! The names and contents are never in an error. [`BadFile`] has the number of
//! the entry.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, RenameFlags, fchmod, fstat, mkdirat, open, openat,
    renameat_with, statat, unlinkat,
};
use rustix::io::Errno;

use crate::error::{DISK_FULL, Refused};
use crate::git::{About, Git, Takes};
use crate::place::{DIRECTORY, NO_LINKS, PRIVATE};
use crate::repository::Repository;

const PATH_BYTES: usize = 1023;

#[derive(Debug, Clone, Copy)]
pub struct CopyLimits {
    /// The largest file, in bytes.
    pub file: u64,
    /// All of them together.
    pub all: u64,
}

impl Default for CopyLimits {
    fn default() -> Self {
        Self {
            file: 10 * 1024 * 1024,
            all: 50 * 1024 * 1024,
        }
    }
}

/// An entry of the list that cannot be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadFile {
    /// Which one, counted from 0. None when it is not about one of them.
    pub index: Option<usize>,
    pub why: Refused,
}

impl From<Refused> for BadFile {
    fn from(why: Refused) -> Self {
        Self { index: None, why }
    }
}

const OUTSIDE: Refused = Refused::new(
    "copy_path_outside",
    "has to be a path inside the main checkout, without `..`, and not in `.git`",
);
const SYMLINK: Refused = Refused::new("copy_symlink", "is a link, or has one in its path");
const NOT_REGULAR: Refused = Refused::new(
    "copy_not_regular",
    "has to be one file; folders and patterns are not copied",
);
const NOT_FOUND: Refused = Refused::new("copy_not_found", "is not in the main checkout");
const NOT_IGNORED: Refused = Refused::new(
    "copy_not_ignored",
    "git does not ignore this file, so it is in the workspace already or should be committed",
);
const NOT_IGNORED_THERE: Refused = Refused::new(
    "copy_not_ignored_in_workspace",
    "git would not ignore this file in the workspace, because the branch it starts from has no \
     rule for it, and the next commit could include it",
);
const TOO_LARGE: Refused = Refused::new("copy_too_large", "is larger than Goober copies");
const FAILED: Refused = Refused::new("copy_failed", "could not be read or written");

/// Whether an entry is a path that can be in the list at all.
pub fn check_path(path: &str) -> Result<(), Refused> {
    let part = |part: &str| {
        !part.is_empty() && part != "." && part != ".." && !part.eq_ignore_ascii_case(".git")
    };
    if path.len() > PATH_BYTES || path.contains(char::is_control) || !path.split('/').all(part) {
        return Err(OUTSIDE);
    }
    // Git reads more into a colon at the start, and it cannot be told not to.
    if path.contains(['*', '?', '[']) || path.starts_with(':') {
        return Err(NOT_REGULAR);
    }
    Ok(())
}

struct Source {
    file: File,
    size: u64,
    mode: Mode,
}

/// Look at each entry in the main checkout, and say of each whether it could be
/// copied now.
pub async fn check_sources(
    git: &Git,
    repository: &Repository,
    files: &[String],
    limits: CopyLimits,
) -> Result<Vec<Result<(), Refused>>, Refused> {
    let found = sources(git, repository, files, limits).await?;
    Ok(found.into_iter().map(|it| it.map(drop)).collect())
}

async fn sources(
    git: &Git,
    repository: &Repository,
    files: &[String],
    limits: CopyLimits,
) -> Result<Vec<Result<Source, Refused>>, Refused> {
    let (top, names) = (repository.top.clone(), files.to_owned());
    let opened = tokio::task::spawn_blocking(move || {
        let top = open(&top, NO_LINKS, Mode::empty());
        let top = top.map_err(|_| MAIN_GONE)?;
        let opened = names.iter().map(|name| open_source(&top, name, limits));
        Ok(opened.collect::<Vec<_>>())
    });
    let mut opened = opened.await.unwrap_or(Err(FAILED))?;
    let good = files.iter().zip(&opened).filter(|(_, it)| it.is_ok());
    let good: Vec<_> = good.map(|(name, _)| name.as_str()).collect();
    let ignored = ignored(git, repository.about(), &good).await?;
    for (name, opened) in files.iter().zip(&mut opened) {
        if opened.is_ok() && !ignored.contains(name.as_bytes()) {
            *opened = Err(NOT_IGNORED);
        }
    }
    Ok(opened)
}

const MAIN_GONE: Refused = Refused::new(
    "repository_missing",
    "the main checkout of this repository is not where it was",
);

/// Which of these git ignores and has not stored anyway. They need not exist.
async fn ignored(git: &Git, about: About<'_>, names: &[&str]) -> Result<HashSet<Vec<u8>>, Refused> {
    if names.is_empty() {
        return Ok(HashSet::new());
    }
    let input = names.iter().flat_map(|name| [name.as_bytes(), b"\0"]);
    let input = input.collect::<Vec<_>>().concat();
    let question = ["check-ignore", "--stdin", "-z"];
    let answer = git.ask(about, Takes::Look, &question, input).await?;
    // 1 means that none is.
    if !matches!(answer.code, Some(0 | 1)) {
        return Err(Refused::new(
            "repository_unreadable",
            "git could not say which files it ignores",
        ));
    }
    let names = answer.output.split(|byte| *byte == 0);
    Ok(names.map(<[u8]>::to_vec).collect())
}

fn open_source(top: &OwnedFd, path: &str, limits: CopyLimits) -> Result<Source, Refused> {
    check_path(path)?;
    let (parents, name) = split(path);
    let mut directory = None;
    for parent in parents {
        let next = enter(directory.as_ref().unwrap_or(top), parent)?.ok_or(NOT_FOUND)?;
        directory = Some(next);
    }
    let directory = directory.as_ref().unwrap_or(top);
    // Opening a pipe would wait for somebody to write to it.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = openat(directory, name, flags, Mode::empty()).map_err(|err| match err {
        Errno::LOOP => SYMLINK,
        Errno::NOENT => NOT_FOUND,
        Errno::OPNOTSUPP | Errno::NXIO => NOT_REGULAR,
        _ => FAILED,
    })?;
    let stat = fstat(&file).map_err(|_| FAILED)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(NOT_REGULAR);
    }
    let size = u64::try_from(stat.st_size).unwrap_or(u64::MAX);
    if size > limits.file {
        return Err(TOO_LARGE);
    }
    Ok(Source {
        file: file.into(),
        size,
        mode: Mode::from_raw_mode(stat.st_mode) & (Mode::RUSR | Mode::WUSR),
    })
}

fn split(path: &str) -> (Vec<&str>, &str) {
    let mut parts: Vec<_> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    (parts, name)
}

/// Go into a directory. None when there is nothing with this name.
fn enter(directory: &OwnedFd, name: &str) -> Result<Option<OwnedFd>, Refused> {
    match openat(directory, name, DIRECTORY, Mode::empty()) {
        Ok(next) => Ok(Some(next)),
        Err(Errno::NOENT) => Ok(None),
        // For a link, macOS says one or the other.
        Err(Errno::LOOP | Errno::NOTDIR) => Err(if is_link(directory, name) {
            SYMLINK
        } else {
            NOT_REGULAR
        }),
        Err(_) => Err(FAILED),
    }
}

fn is_link(directory: &OwnedFd, name: &str) -> bool {
    let stat = statat(directory, name, AtFlags::SYMLINK_NOFOLLOW);
    stat.is_ok_and(|it| FileType::from_raw_mode(it.st_mode) == FileType::Symlink)
}

/// Where a file goes.
struct Target {
    /// The last directory on the way that is there.
    directory: OwnedFd,
    /// Those that are missing after it.
    missing: Vec<String>,
    name: String,
    there: bool,
}

/// Copy `files` from the main checkout of `repository` into the worktree at
/// `path`, whose record is in `git_dir`. Returns how many were copied. A file
/// that is there already, and that git ignores, is left as it is.
///
/// `spare` is a name that nothing has in the directory around the worktree.
pub async fn copy_files(
    git: &Git,
    repository: &Repository,
    (path, git_dir): (&Path, &Path),
    files: &[String],
    limits: CopyLimits,
    spare: String,
) -> Result<usize, BadFile> {
    let mut sources = first_bad(sources(git, repository, files, limits).await?)?;
    let all = sources
        .iter()
        .map(|it| it.size)
        .fold(0, u64::saturating_add);
    if all > limits.all {
        return Err(TOO_LARGE.into());
    }

    let (place, names) = (path.to_owned(), files.to_owned());
    let found = tokio::task::spawn_blocking(move || {
        let top = open(&place, NO_LINKS, Mode::empty());
        let top = top.map_err(|_| {
            Refused::new(
                "workspace_missing",
                "the folder of the workspace is not where it was",
            )
        })?;
        let targets = names.iter().map(|name| find_target(&top, name));
        Ok::<_, Refused>((targets.collect::<Vec<_>>(), top))
    });
    let (targets, top) = found.await.unwrap_or(Err(FAILED))?;
    let targets = first_bad(targets)?;

    let about = About::Pinned {
        git_dir,
        work_tree: path,
    };
    let names: Vec<_> = files.iter().map(String::as_str).collect();
    let ignored = ignored(git, about, &names).await?;
    for (index, name) in files.iter().enumerate() {
        if !ignored.contains(name.as_bytes()) {
            return Err(BadFile {
                index: Some(index),
                why: NOT_IGNORED_THERE,
            });
        }
    }

    let written = tokio::task::spawn_blocking(move || {
        // The directory around it, on the same drive and in no checkout: there
        // a copy that is not finished cannot be committed.
        let around = openat(&top, "..", DIRECTORY, Mode::empty()).map_err(|_| FAILED)?;
        let mut copied = 0;
        for (index, (source, target)) in sources.iter_mut().zip(targets).enumerate() {
            let done = write(source, target, &around, &spare, limits.file);
            let index = Some(index);
            copied += usize::from(done.map_err(|why| BadFile { index, why })?);
        }
        Ok(copied)
    });
    written.await.unwrap_or(Err(FAILED.into()))
}

fn first_bad<T>(all: Vec<Result<T, Refused>>) -> Result<Vec<T>, BadFile> {
    let all = all.into_iter().enumerate();
    all.map(|(index, it)| {
        it.map_err(|why| BadFile {
            index: Some(index),
            why,
        })
    })
    .collect()
}

fn find_target(top: &OwnedFd, path: &str) -> Result<Target, Refused> {
    let (parents, name) = split(path);
    let mut directory = top.try_clone().map_err(|_| FAILED)?;
    let mut missing = Vec::new();
    for parent in parents {
        if missing.is_empty()
            && let Some(next) = enter(&directory, parent)?
        {
            directory = next;
        } else {
            missing.push(parent.to_owned());
        }
    }
    let mut there = false;
    if missing.is_empty() {
        there = match statat(&directory, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => false,
            Err(_) => return Err(FAILED),
            Ok(stat) => match FileType::from_raw_mode(stat.st_mode) {
                FileType::RegularFile => true,
                FileType::Symlink => return Err(SYMLINK),
                _ => return Err(NOT_REGULAR),
            },
        };
    }
    Ok(Target {
        directory,
        missing,
        name: name.to_owned(),
        there,
    })
}

/// Returns whether it was copied. It was not if there is a file.
fn write(
    source: &mut Source,
    target: Target,
    around: &OwnedFd,
    spare: &str,
    most: u64,
) -> Result<bool, Refused> {
    if target.there {
        return Ok(false);
    }
    let mut directory = target.directory;
    for name in &target.missing {
        // Another file of the list may have made it.
        match mkdirat(&directory, name, PRIVATE) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(err) => return Err(cannot_copy(err)),
        }
        directory = enter(&directory, name)?.ok_or(FAILED)?;
    }
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let copy = openat(around, spare, flags, Mode::RUSR | Mode::WUSR).map_err(cannot_copy)?;
    let moved = fill(source, File::from(copy), most).and_then(|()| {
        let flags = RenameFlags::NOREPLACE;
        match renameat_with(around, spare, &directory, &target.name, flags) {
            Ok(()) => Ok(true),
            // Somebody was faster.
            Err(Errno::EXIST) => Ok(false),
            Err(err) => Err(cannot_copy(err)),
        }
    });
    if !matches!(moved, Ok(true)) {
        // Goober's own copy, made a moment ago under a name that was free.
        let _ = unlinkat(around, spare, AtFlags::empty());
    }
    moved
}

fn fill(source: &mut Source, mut copy: File, most: u64) -> Result<(), Refused> {
    // It can have grown since it was looked at.
    let mut left = most + 1;
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let length = source.file.read(&mut chunk).map_err(|_| FAILED)?;
        if length == 0 {
            break;
        }
        left = left.saturating_sub(length as u64);
        if left == 0 {
            return Err(TOO_LARGE);
        }
        copy.write_all(&chunk[..length]).map_err(|err| {
            let code = err.raw_os_error();
            cannot_copy(code.map_or(Errno::IO, Errno::from_raw_os_error))
        })?;
    }
    // For nobody else, and no more than the user could do with the original.
    fchmod(copy.as_fd(), source.mode).map_err(cannot_copy)
}

fn cannot_copy(err: Errno) -> Refused {
    match err {
        Errno::NOSPC | Errno::DQUOT => DISK_FULL,
        _ => FAILED,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;
    use crate::testing::temp_dir;

    fn directory(path: &Path) -> OwnedFd {
        open(path, DIRECTORY, Mode::empty()).expect("opens")
    }

    #[test]
    fn paths_that_can_be_in_the_list() {
        for good in [
            ".env",
            "a/.env",
            "caf\u{e9}",
            ".github/x",
            "a b",
            ".gitx",
            "..a",
        ] {
            assert_eq!(check_path(good), Ok(()), "{good}");
        }
        for (bad, why) in [
            ("", OUTSIDE),
            ("/etc/hosts", OUTSIDE),
            ("../x", OUTSIDE),
            ("a/../../x", OUTSIDE),
            ("a/..", OUTSIDE),
            ("./x", OUTSIDE),
            ("a//x", OUTSIDE),
            ("a/", OUTSIDE),
            (".git/config", OUTSIDE),
            ("a/.GIT/config", OUTSIDE),
            ("a\nb", OUTSIDE),
            ("a\0b", OUTSIDE),
            ("*.env", NOT_REGULAR),
            (".env?", NOT_REGULAR),
            ("[a]", NOT_REGULAR),
            (":/x", NOT_REGULAR),
            (":(top)x", NOT_REGULAR),
        ] {
            assert_eq!(check_path(bad), Err(why), "{bad:?}");
        }
    }

    #[test]
    fn what_is_not_one_file_is_not_opened() {
        let (_dir, real) = temp_dir();
        fs::create_dir_all(real.join("top/folder")).expect("create");
        fs::create_dir(real.join("outside")).expect("create");
        for file in ["outside/secret", "top/folder/.env", "top/file", "top/large"] {
            fs::write(real.join(file), "12345").expect("write");
        }
        fs::write(real.join("top/large"), [0; 11]).expect("write");
        symlink(real.join("outside"), real.join("top/link")).expect("link");
        symlink(real.join("top/file"), real.join("top/alias")).expect("link");
        symlink(real.join("nowhere"), real.join("top/dangling")).expect("link");
        let pipe = real.join("top/pipe");
        crate::testing::pipe(&pipe);
        let _socket = std::os::unix::net::UnixListener::bind(real.join("top/sock")).expect("bind");

        let top = directory(&real.join("top"));
        let limits = CopyLimits { file: 10, all: 10 };
        let code = |path: &str| open_source(&top, path, limits).map(drop);
        assert_eq!(code("folder/.env"), Ok(()));
        for (path, why) in [
            ("link/secret", SYMLINK),
            ("alias", SYMLINK),
            ("dangling", SYMLINK),
            ("folder", NOT_REGULAR),
            ("pipe", NOT_REGULAR),
            ("sock", NOT_REGULAR),
            ("file/x", NOT_REGULAR),
            ("gone", NOT_FOUND),
            ("gone/x", NOT_FOUND),
            ("large", TOO_LARGE),
        ] {
            assert_eq!(code(path), Err(why), "{path}");
        }
    }

    /// The directory is swapped for a link after it was looked at. What is
    /// written goes where the look went.
    #[test]
    fn a_swapped_directory_gets_nothing() {
        let (_dir, real) = temp_dir();
        for made in ["top", "tree/config", "outside"] {
            fs::create_dir_all(real.join(made)).expect("create");
        }
        fs::write(real.join("top/.env"), "secret").expect("write");
        let limits = CopyLimits::default();
        let mut source = open_source(&directory(&real.join("top")), ".env", limits);
        let source = source.as_mut().expect("opens");
        let tree = directory(&real.join("tree"));
        let target = find_target(&tree, "config/.env").expect("free");

        fs::rename(real.join("tree/config"), real.join("away")).expect("rename");
        symlink(real.join("outside"), real.join("tree/config")).expect("link");
        let around = directory(&real);
        assert_eq!(write(source, target, &around, "spare", 100), Ok(true));
        let inside = |path: &str| fs::read_dir(real.join(path)).expect("lists").count();
        assert_eq!((inside("outside"), inside("away")), (0, 1));
        assert_eq!(find_target(&tree, "config/.env").map(drop), Err(SYMLINK));
    }

    #[test]
    fn nothing_is_replaced_and_nothing_is_left_half() {
        let (_dir, real) = temp_dir();
        for made in ["top", "tree"] {
            fs::create_dir_all(real.join(made)).expect("create");
        }
        fs::write(real.join("top/.env"), "from main").expect("write");
        let mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(real.join("top/.env"), mode).expect("chmod");
        let (top, tree) = (directory(&real.join("top")), directory(&real.join("tree")));
        let around = directory(&real);
        let copy = |most: u64, meanwhile: &dyn Fn()| {
            let source = open_source(&top, ".env", CopyLimits::default());
            let target = find_target(&tree, "a/.env").expect("looks");
            meanwhile();
            write(&mut source.expect("opens"), target, &around, "spare", most)
        };
        let copied = real.join("tree/a/.env");
        // Larger than it was when it was looked at.
        assert_eq!(copy(3, &|| {}), Err(TOO_LARGE));
        assert!(!copied.exists() && !real.join("spare").exists());
        // Somebody else puts one there in between.
        let other = || fs::write(&copied, "theirs").expect("write");
        assert_eq!(copy(100, &other), Ok(false));
        assert_eq!(fs::read_to_string(&copied).expect("reads"), "theirs");
        assert_eq!(copy(100, &|| {}), Ok(false));
        assert_eq!(fs::read_to_string(&copied).expect("reads"), "theirs");
        assert!(!real.join("spare").exists());
        // And now it is copied, for nobody else and not as a program.
        fs::remove_file(&copied).expect("remove");
        assert_eq!(copy(100, &|| {}), Ok(true));
        assert_eq!(fs::read_to_string(&copied).expect("reads"), "from main");
        let mode = fs::metadata(&copied)
            .expect("is there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o600);
    }
}
