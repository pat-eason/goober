//! Getting from a folder to something in it, and nowhere else.
//!
//! Each step goes from an open directory to one name in it. The system is told
//! to follow no link, so a name leads to what is in that directory or to
//! nothing. Whatever happens to the names above it meanwhile, an open directory
//! stays the one it is.
//!
//! What has the name is looked at before it is opened, because opening can
//! already do something: a program that waits to write into a pipe goes on when
//! somebody opens it. It is looked at again once it is open, because only then
//! it cannot be swapped any more.

use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat, fstat, open, openat, statat};
use rustix::io::Errno;

use crate::error::Refused;
use crate::limits::PATH_BYTES;

/// For a directory that is opened to work in.
pub const DIRECTORY: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

/// For a whole path that must not have a link anywhere in it. macOS does not
/// take both flags at once.
pub const NO_LINKS: OFlags = DIRECTORY
    .difference(OFlags::NOFOLLOW)
    .union(OFlags::NOFOLLOW_ANY);

const FILE: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);

/// The system's mark for something whose contents are only online.
const DATALESS: u32 = 0x4000_0000;

/// A file or directory, whatever it is called.
pub fn id(stat: &Stat) -> (i32, u64) {
    (stat.st_dev, stat.st_ino)
}

pub(crate) fn is_online_only(stat: &Stat) -> bool {
    stat.st_flags & DATALESS != 0
}

/// Whether a name is that of git's own directory, or of the file in its place.
/// A Mac's drive takes other capitals for the same name.
pub(crate) fn is_git(name: &str) -> bool {
    name.eq_ignore_ascii_case(".git")
}

/// One name, as it can be in a directory. The system takes a path here as well.
pub(crate) fn check_name(name: &str) -> Result<(), Refused> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
        return Err(Refused::Path);
    }
    if is_git(name) {
        return Err(Refused::Git);
    }
    Ok(())
}

/// Take a path inside of a folder apart.
pub(crate) fn parts(path: &str) -> Result<Vec<&str>, Refused> {
    if path.len() > PATH_BYTES {
        return Err(Refused::Path);
    }
    let parts: Vec<_> = path.split('/').collect();
    for part in &parts {
        check_name(part)?;
    }
    Ok(parts)
}

/// Whether this can be the path of something inside of a folder that is shown.
/// Does not look whether there is anything.
pub fn check_path(path: &str) -> Result<(), Refused> {
    parts(path).map(drop)
}

/// Whether this is git's directory under another spelling of its name, such as
/// one with characters that the drive leaves out.
fn check_not_git(directory: &OwnedFd, found: &Stat) -> Result<(), Refused> {
    match statat(directory, ".git", AtFlags::SYMLINK_NOFOLLOW) {
        Ok(git) if id(&git) == id(found) => Err(Refused::Git),
        _ => Ok(()),
    }
}

/// What has this name in an open directory, without opening it.
fn look(directory: &OwnedFd, name: &str, wanted: FileType, or: Refused) -> Result<(), Refused> {
    let stat = statat(directory, name, AtFlags::SYMLINK_NOFOLLOW)?;
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Symlink => Err(Refused::Link),
        found if found == wanted => Ok(()),
        _ => Err(or),
    }
}

/// Go from an open directory into one that is in it.
pub fn enter(directory: &OwnedFd, name: &str) -> Result<OwnedFd, Refused> {
    enter_while(directory, name, &mut || ())
}

/// `meanwhile` is called each time before the name is used, for the tests: what
/// has the name can be another one by then.
fn enter_while(
    directory: &OwnedFd,
    name: &str,
    meanwhile: &mut dyn FnMut(),
) -> Result<OwnedFd, Refused> {
    check_name(name)?;
    meanwhile();
    look(directory, name, FileType::Directory, Refused::NotAFolder)?;
    meanwhile();
    let next = openat(directory, name, DIRECTORY, Mode::empty())?;
    check_not_git(directory, &fstat(&next)?)?;
    Ok(next)
}

/// Open a file that is in an open directory. What is not a file is not opened,
/// as far as can be told before.
pub fn open_file(directory: &OwnedFd, name: &str) -> Result<(OwnedFd, Stat), Refused> {
    open_file_while(directory, name, &mut || ())
}

/// The same for a file as [`enter_while`].
fn open_file_while(
    directory: &OwnedFd,
    name: &str,
    meanwhile: &mut dyn FnMut(),
) -> Result<(OwnedFd, Stat), Refused> {
    check_name(name)?;
    let (file, stat) = open_any_file(directory, name, meanwhile)?;
    check_not_git(directory, &stat)?;
    Ok((file, stat))
}

/// The file that a worktree has in the place of a `.git` directory. For the code
/// that looks after worktrees, and never to be shown.
pub fn open_git_file(directory: &OwnedFd) -> Result<OwnedFd, Refused> {
    Ok(open_any_file(directory, ".git", &mut || ())?.0)
}

fn open_any_file(
    directory: &OwnedFd,
    name: &str,
    meanwhile: &mut dyn FnMut(),
) -> Result<(OwnedFd, Stat), Refused> {
    meanwhile();
    look(directory, name, FileType::RegularFile, Refused::NotAFile)?;
    meanwhile();
    let file = openat(directory, name, FILE, Mode::empty()).map_err(|err| match err {
        Errno::NOTDIR => Refused::NotAFile,
        err => err.into(),
    })?;
    let stat = fstat(&file)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(Refused::NotAFile);
    }
    Ok((file, stat))
}

/// Open a directory by a path that has no link in it.
pub fn open_folder(path: &Path) -> Result<OwnedFd, Refused> {
    open(path, NO_LINKS, Mode::empty()).map_err(|_| Refused::Changed)
}

/// Whether a path still leads to the directory that has this [`id`], and through
/// no link.
pub fn leads_to(path: &Path, wanted: (i32, u64)) -> bool {
    let found = open_folder(path).and_then(|it| Ok(fstat(&it)?));
    found.is_ok_and(|stat| id(&stat) == wanted)
}

/// A folder that is open. What is in it is read through this and not by its
/// path, so all of it comes from the one folder that had the path at first.
#[derive(Debug)]
pub struct Root {
    pub(crate) folder: OwnedFd,
    /// Whether the contents of something are only online. The tests need another
    /// answer than the drive gives.
    pub(crate) is_online_only: fn(&Stat) -> bool,
}

/// A file that is open.
#[derive(Debug)]
pub struct Opened {
    pub(crate) file: OwnedFd,
    /// What the system said when it was opened. It can have grown since.
    pub size: u64,
    /// Reading it would fetch it.
    pub is_online_only: bool,
    /// Its owner may run it. Of all that a file is allowed, git keeps this.
    pub is_executable: bool,
    /// See [`id`].
    pub id: (i32, u64),
}

impl Root {
    /// `path` is stored as the system spells it, so without links. If there is
    /// one now, something else was put there.
    pub fn open(path: &Path) -> Result<Self, Refused> {
        Ok(Self {
            folder: open_folder(path)?,
            is_online_only,
        })
    }

    /// The same for a folder that is open already.
    pub fn of(folder: &OwnedFd) -> Result<Self, Refused> {
        let folder = folder.try_clone().map_err(|_| Refused::Unreadable)?;
        Ok(Self {
            folder,
            is_online_only,
        })
    }

    /// Tells this folder from another one with the same path.
    pub fn id(&self) -> Result<(i32, u64), Refused> {
        Ok(id(&fstat(&self.folder)?))
    }

    /// Open a file.
    pub fn open_file(&self, path: &str) -> Result<Opened, Refused> {
        self.open_while(path, &mut || ())
    }

    /// See [`enter_while`].
    fn open_while(&self, path: &str, meanwhile: &mut dyn FnMut()) -> Result<Opened, Refused> {
        let mut parts = parts(path)?;
        let name = parts.pop().ok_or(Refused::Path)?;
        let directory = self.walk(&parts, meanwhile)?;
        let directory = directory.as_ref().unwrap_or(&self.folder);
        let (file, stat) = open_file_while(directory, name, meanwhile)?;
        Ok(self.opened(file, &stat))
    }

    pub(crate) fn opened(&self, file: OwnedFd, stat: &Stat) -> Opened {
        Opened {
            file,
            size: u64::try_from(stat.st_size).unwrap_or(u64::MAX),
            is_online_only: (self.is_online_only)(stat),
            is_executable: Mode::from_raw_mode(stat.st_mode).contains(Mode::XUSR),
            id: id(stat),
        }
    }

    /// Open a directory. An empty path is the folder itself.
    pub(crate) fn open_directory(&self, path: &str) -> Result<OwnedFd, Refused> {
        let parts = match path {
            "" => Vec::new(),
            path => parts(path)?,
        };
        match self.walk(&parts, &mut || ())? {
            Some(directory) => Ok(directory),
            // Opened again, because reading the names moves a place in it.
            None => Ok(openat(&self.folder, ".", DIRECTORY, Mode::empty())?),
        }
    }

    /// None when there is no step to take.
    fn walk(
        &self,
        parts: &[&str],
        meanwhile: &mut dyn FnMut(),
    ) -> Result<Option<OwnedFd>, Refused> {
        let mut directory = None;
        self.check_is_here(&self.folder)?;
        for part in parts {
            let from = directory.as_ref().unwrap_or(&self.folder);
            let next = enter_while(from, part, meanwhile)?;
            self.check_is_here(&next)?;
            directory = Some(next);
        }
        Ok(directory)
    }

    /// Looking for a name in a directory that is only online fetches it.
    pub(crate) fn check_is_here(&self, directory: &OwnedFd) -> Result<(), Refused> {
        if (self.is_online_only)(&fstat(directory)?) {
            return Err(Refused::NotDownloaded);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::limits::FILE_BYTES;
    use crate::testing::{pipe, temp_dir, write};

    const OUTSIDE: &str = "from outside";

    fn text(root: &Root, path: &str) -> Result<String, Refused> {
        let opened = root.open_file(path)?;
        let bytes = opened.bytes(FILE_BYTES)?.expect("not too large");
        Ok(String::from_utf8(bytes).expect("text"))
    }

    /// A folder with something of everything in it, and a file beside it.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let (dir, real) = temp_dir();
        write(&real.join("outside/secret"), OUTSIDE);
        let root = real.join("root");
        write(&root.join("a/b/file"), "in b");
        write(&root.join("file"), "here");
        write(&root.join("a/.git/config"), "nested");
        write(&root.join(".git/config"), "top");
        write(&root.join("a/..b"), "dots");
        (dir, root)
    }

    #[test]
    fn files_path_guard() {
        let (_dir, real) = folder();
        let around = real.parent().expect("a parent");
        symlink(around.join("outside"), real.join("to-folder")).expect("link");
        symlink(around.join("outside/secret"), real.join("a/to-file")).expect("link");
        symlink("b/file", real.join("a/near")).expect("link");
        symlink("gone", real.join("dangling")).expect("link");
        pipe(&real.join("pipe"));
        let _socket = UnixListener::bind(real.join("socket")).expect("a socket");
        let root = Root::open(&real).expect("opens");
        assert_eq!(text(&root, "file").as_deref(), Ok("here"));
        assert_eq!(text(&root, "a/b/file").as_deref(), Ok("in b"));
        assert_eq!(text(&root, "a/..b").as_deref(), Ok("dots"));

        let full = real.join("file");
        for (path, why) in [
            ("", Refused::Path),
            ("..", Refused::Path),
            ("../outside/secret", Refused::Path),
            ("a/../file", Refused::Path),
            ("a/b/../../../outside/secret", Refused::Path),
            (".", Refused::Path),
            ("./file", Refused::Path),
            ("/", Refused::Path),
            ("/etc/hosts", Refused::Path),
            (full.to_str().expect("text"), Refused::Path),
            ("a//b/file", Refused::Path),
            ("a/b/", Refused::Path),
            ("file/", Refused::Path),
            ("fi\0le", Refused::Path),
            ("file\0", Refused::Path),
            (&"a/".repeat(600), Refused::Path),
            (&"x".repeat(1000), Refused::Path),
            (".git", Refused::Git),
            (".git/config", Refused::Git),
            (".GIT/config", Refused::Git),
            (".Git/config", Refused::Git),
            ("a/.git/config", Refused::Git),
            ("a/.gIt/config", Refused::Git),
            ("to-folder", Refused::Link),
            ("to-folder/secret", Refused::Link),
            ("a/to-file", Refused::Link),
            ("a/near", Refused::Link),
            ("dangling", Refused::Link),
            ("a", Refused::NotAFile),
            ("pipe", Refused::NotAFile),
            ("socket", Refused::NotAFile),
            ("file/x", Refused::NotAFolder),
            ("pipe/x", Refused::NotAFolder),
            ("gone", Refused::NotFound),
            ("gone/x", Refused::NotFound),
        ] {
            assert_eq!(text(&root, path), Err(why), "{path:?}");
            assert!(!why.to_string().contains("secret"));
        }
        // The parts of a path have no slash, but the system would take one.
        for name in ["/etc/hosts", "b/file", "a\0", "..", ".GIT"] {
            assert!(enter(&root.folder, name).is_err(), "{name:?}");
            assert!(open_file(&root.folder, name).is_err(), "{name:?}");
        }
        // There are devices in /dev, and nowhere else without being root.
        let devices = Root::open(Path::new("/dev")).expect("opens");
        assert_eq!(text(&devices, "null"), Err(Refused::NotAFile));
        assert_eq!(text(&devices, "zero"), Err(Refused::NotAFile));
    }

    /// Looking before opening matters to whoever is at the other end.
    #[test]
    fn a_pipe_is_not_even_opened() {
        let (_dir, real) = folder();
        let path = real.join("pipe");
        pipe(&path);
        let root = Root::open(&real).expect("opens");
        let through = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // Waits until somebody opens the other end.
                let _writer = fs::OpenOptions::new().write(true).open(&path);
                through.store(true, Ordering::SeqCst);
            });
            // On a slow computer it can take longer to get there. Then this
            // proves nothing, and fails for no reason either.
            for _ in 0..200 {
                let refused = root.open_file("pipe").expect_err("refused");
                assert_eq!(refused, Refused::NotAFile);
                std::thread::sleep(Duration::from_millis(1));
            }
            let was_through = through.load(Ordering::SeqCst);
            let _reader = open(&path, FILE, Mode::empty()).expect("opens");
            while !through.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            assert!(!was_through);
        });
    }

    /// Git's directory is known by what it is and not only by its name.
    #[test]
    fn git_under_another_name() {
        let (_dir, real) = folder();
        let root = Root::open(&real).expect("opens");
        let a = enter(&root.folder, "a").expect("opens");
        let git = statat(&a, ".git", AtFlags::SYMLINK_NOFOLLOW).expect("is there");
        assert_eq!(check_not_git(&a, &git), Err(Refused::Git));
        // The file that a worktree has instead, under a second name.
        write(&real.join("w/.git"), "gitdir: /elsewhere");
        fs::hard_link(real.join("w/.git"), real.join("w/other")).expect("link");
        assert_eq!(text(&root, "w/other"), Err(Refused::Git));
    }

    /// For whoever looks after worktrees, and by the same rules.
    #[test]
    fn the_git_file_of_a_worktree() {
        let (_dir, real) = folder();
        let look = |name: &str| open_git_file(&open_folder(&real.join(name)).expect("opens"));
        assert_eq!(look("a").expect_err("a directory"), Refused::NotAFile);
        for name in ["file", "link", "pipe", "none"] {
            fs::create_dir_all(real.join("w").join(name)).expect("create");
        }
        write(&real.join("w/file/.git"), "gitdir: x");
        symlink("../file/.git", real.join("w/link/.git")).expect("link");
        pipe(&real.join("w/pipe/.git"));
        assert!(look("w/file").is_ok());
        assert_eq!(look("w/link").expect_err("a link"), Refused::Link);
        assert_eq!(look("w/pipe").expect_err("a pipe"), Refused::NotAFile);
        assert_eq!(look("w/none").expect_err("nothing"), Refused::NotFound);
    }

    #[test]
    fn a_folder_that_was_replaced_by_a_link() {
        let (_dir, real) = folder();
        let around = real.parent().expect("a parent");
        let before = Root::open(&real).expect("opens");
        fs::rename(&real, around.join("moved")).expect("rename");
        assert_eq!(Root::open(&real).expect_err("gone"), Refused::Changed);
        symlink(around.join("outside"), &real).expect("link");
        for path in [real.clone(), real.join(""), real.join(".")] {
            assert_eq!(Root::open(&path).expect_err("a link"), Refused::Changed);
        }
        // Also when the link is further up.
        fs::create_dir(around.join("outside/sub")).expect("create");
        let below = Root::open(&real.join("sub"));
        assert_eq!(below.expect_err("a link"), Refused::Changed);
        // What is open is still the folder it was.
        assert_eq!(text(&before, "file").as_deref(), Ok("here"));
        assert_eq!(text(&before, "secret"), Err(Refused::NotFound));
        fs::write(around.join("file"), "x").expect("write");
        let file = Root::open(&around.join("file"));
        assert_eq!(file.expect_err("not a folder"), Refused::Changed);
    }

    /// Somebody puts something else in the place of a directory or of the file,
    /// at every moment at which that could matter.
    #[test]
    fn files_swap_race() {
        let swaps: [(&str, Option<&str>); 5] = [
            ("a", Some("../outside")),
            ("a/b", Some("../../outside")),
            ("a/b/file", Some("../../../outside/secret")),
            // A pipe, which must not be waited for.
            ("a/b", None),
            ("a/b/file", None),
        ];
        let mut read = 0;
        for (swapped, target) in swaps {
            for moment in 0..7 {
                let (_dir, real) = folder();
                let outside = real.parent().expect("a parent").join("outside");
                write(&outside.join("b/file"), OUTSIDE);
                write(&outside.join("file"), OUTSIDE);
                let root = Root::open(&real).expect("opens");
                let mut step = 0;
                let opened = root.open_while("a/b/file", &mut || {
                    if step == moment {
                        let path = real.join(swapped);
                        fs::rename(&path, real.join("away")).expect("rename");
                        match target {
                            Some(target) => symlink(target, &path).expect("link"),
                            None => pipe(&path),
                        }
                    }
                    step += 1;
                });
                // Each of the three names is used twice.
                assert!(step == 6 || opened.is_err(), "{step}");
                let Ok(opened) = opened else { continue };
                let bytes = opened.bytes(FILE_BYTES).expect("reads");
                assert_eq!(bytes.as_deref(), Some(&b"in b"[..]));
                read += 1;
            }
        }
        // Once its name was used, a swap changes nothing: 5 + 3 + 1 + 3 + 1.
        assert_eq!(read, 13);
    }

    /// The same without knowing where it could matter.
    #[test]
    fn nothing_from_outside_under_constant_swaps() {
        let (_dir, real) = folder();
        let outside = real.parent().expect("a parent").join("outside");
        write(&outside.join("file"), OUTSIDE);
        let root = Root::open(&real).expect("opens");
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let (path, away) = (real.join("a/b"), real.join("away"));
                let link = real.join("link");
                while !done.load(Ordering::Relaxed) {
                    symlink(&outside, &link).expect("link");
                    fs::rename(&path, &away).expect("rename");
                    fs::rename(&link, &path).expect("rename");
                    fs::remove_file(&path).expect("remove the link");
                    fs::rename(&away, &path).expect("rename");
                }
            });
            let read = (0..20_000).filter_map(|_| text(&root, "a/b/file").ok());
            let wrong = read.filter(|text| text != "in b").count();
            // Before anything can fail, or the other thread goes on for ever.
            done.store(true, Ordering::Relaxed);
            assert_eq!(wrong, 0);
        });
    }

    #[test]
    fn what_is_only_online_is_not_fetched() {
        let (_dir, real) = folder();
        write(&real.join("long"), "a longer one");
        let mut root = Root::open(&real).expect("opens");
        assert!(!root.open_file("file").expect("opens").is_online_only);
        root.is_online_only = |stat| stat.st_size == 4;
        assert!(root.open_file("file").expect("opens").is_online_only);
        assert!(!root.open_file("long").expect("opens").is_online_only);
        root.is_online_only = |stat| FileType::from_raw_mode(stat.st_mode) == FileType::Directory;
        let online = Refused::NotDownloaded;
        assert_eq!(root.open_file("file").expect_err("online"), online);
        assert_eq!(root.open_directory("").expect_err("online"), online);
    }
}
