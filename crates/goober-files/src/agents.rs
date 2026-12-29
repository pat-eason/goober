//! What an agent gets of a folder.
//!
//! An agent's owner has said that it may read the files of a project. That is
//! less than what the owner can see, and an agent does not have to mean well: a
//! file that it has read can have told it what to ask for next. So:
//!
//! - **A name is the one that the drive has.** The drive takes many spellings for
//!   one name: other capitals, an accent as a letter of its own, a long s for an
//!   s. So a file is opened first, then its name is looked up in its directory,
//!   and everything that goes by a name goes by that one.
//! - **What usually holds secrets is not given**, going by [`kept_from_agents`].
//!   What looks like a key in any other file is taken out of its text, see
//!   [`keys`](crate::keys).
//! - **A repository inside of the folder is not entered.** What git ignores in
//!   there is something that only that repository knows.
//!
//! What git ignores is not known here. Whoever uses this asks git about
//! [`ForAgents::path`] and about every entry of a folder before anything is
//! given.

use std::ffi::CStr;
use std::os::fd::OwnedFd;

use objc2_core_foundation::{CFComparisonResult, CFString, CFStringCompareFlags};
use rustix::fs::{AtFlags, Dir, fstat, statat};
use rustix::io::{Errno, pread};

use crate::error::Refused;
use crate::keys::without_keys;
use crate::limits::{BINARY_LOOK, ENTRIES, FILE_BYTES, NAMES};
use crate::list::{Kind, Listing, below, entries_of};
use crate::open::{Opened, Root, check_name, enter, id, open_file, parts};
use crate::read::is_binary;
use crate::secrets::kept_from_agents;

/// A file that is open, and that its name does not keep from agents.
#[derive(Debug)]
pub struct ForAgents {
    /// The path that the drive has for it.
    pub path: String,
    opened: Opened,
}

/// What an agent can get of one file. The text is the whole of it.
#[derive(Debug, PartialEq, Eq)]
pub enum AgentText {
    Text {
        text: String,
        /// How many keys were taken out of it.
        keys: usize,
    },
    /// It holds a private key.
    Kept,
    TooLarge,
    Binary,
    NotUtf8,
    NotDownloaded,
}

/// One folder, without what no agent gets.
#[derive(Debug, PartialEq, Eq)]
pub struct AgentListing {
    /// The path that the drive has for it. Empty for the folder itself.
    pub path: String,
    pub listing: Listing,
    /// Entries that are not in the list: of git, with the name of a secret, a
    /// repository, or with a name that is no text.
    pub left_out: usize,
}

impl Root {
    /// Open a file for an agent.
    pub fn open_for_agents(&self, path: &str) -> Result<ForAgents, Refused> {
        // Also when there is no such file.
        if kept_from_agents(path) {
            return Err(Refused::Kept);
        }
        let mut parts = parts(path)?;
        let name = parts.pop().ok_or(Refused::Path)?;
        let (folder, directory) = self.walk_for_agents(&parts)?;
        let directory = directory.as_ref().unwrap_or(&self.folder);
        self.file_for_agents(&folder, directory, name, false)
    }

    /// Open a file in a folder that agents can look into. `is_its_name` says that
    /// the drive has the file under this very name.
    pub(crate) fn file_for_agents(
        &self,
        folder: &str,
        directory: &OwnedFd,
        name: &str,
        is_its_name: bool,
    ) -> Result<ForAgents, Refused> {
        let (file, stat) = open_file(directory, name)?;
        let path = match is_its_name {
            true => below(folder, name),
            false => below(folder, &name_of(directory, name, id(&stat))?),
        };
        if kept_from_agents(&path) {
            return Err(Refused::Kept);
        }
        let opened = self.opened(file, &stat);
        Ok(ForAgents { path, opened })
    }

    /// What the drive calls something that an agent wants to look into, and
    /// whether it is a folder or a file. An empty path is the folder itself.
    pub fn find_for_agents(&self, path: &str) -> Result<(String, Kind), Refused> {
        match self.list_for_agents(path) {
            Ok(found) => Ok((found.path, Kind::Folder)),
            Err(Refused::NotAFolder) => Ok((self.open_for_agents(path)?.path, Kind::File)),
            Err(why) => Err(why),
        }
    }

    /// The entries of one folder, for an agent. `path` is empty for the folder
    /// itself.
    pub fn list_for_agents(&self, path: &str) -> Result<AgentListing, Refused> {
        self.list_for_agents_up_to(ENTRIES, path)
    }

    /// The same, with another number of entries that are given back.
    pub(crate) fn list_for_agents_up_to(
        &self,
        most: usize,
        path: &str,
    ) -> Result<AgentListing, Refused> {
        if kept_from_agents(path) {
            return Err(Refused::Kept);
        }
        let parts = match path {
            "" => Vec::new(),
            path => parts(path)?,
        };
        let (path, directory) = self.walk_for_agents(&parts)?;
        if kept_from_agents(&path) {
            return Err(Refused::Kept);
        }
        let directory = directory.as_ref().unwrap_or(&self.folder);
        let mut listing = entries_of(directory, &path, most, NAMES)?;
        let all = listing.entries.len();
        listing.entries.retain(|it| {
            let is_repository = || it.kind == Kind::Folder && self.has_git(directory, &it.name);
            !kept_from_agents(&below(&path, &it.name)) && !is_repository()
        });
        let kept = all - listing.entries.len();
        // Without a `.git`, which is not one of the files that anybody works on.
        Ok(AgentListing {
            path,
            left_out: kept + listing.unnamed,
            listing,
        })
    }

    /// Go into these folders, and say what the drive calls them. None when there
    /// is no step to take.
    pub(crate) fn walk_for_agents(
        &self,
        parts: &[&str],
    ) -> Result<(String, Option<OwnedFd>), Refused> {
        let mut directory = None;
        let mut path = String::new();
        self.check_is_here(&self.folder)?;
        for part in parts {
            let from = directory.as_ref().unwrap_or(&self.folder);
            let next = enter(from, part)?;
            self.check_is_here(&next)?;
            let name = name_of(from, part, id(&fstat(&next)?))?;
            path = below(&path, &name);
            if is_repository(&next) {
                return Err(Refused::Nested);
            }
            directory = Some(next);
        }
        Ok((path, directory))
    }

    /// Whether a folder in this directory is a repository.
    fn has_git(&self, directory: &OwnedFd, name: &str) -> bool {
        let folder = enter(directory, name);
        // One that cannot be opened says so to whoever tries.
        folder.is_ok_and(|it| self.check_is_here(&it).is_ok() && is_repository(&it))
    }
}

/// Whether there is something called `.git` in a directory, or could be.
fn is_repository(directory: &OwnedFd) -> bool {
    let git = statat(directory, ".git", AtFlags::SYMLINK_NOFOLLOW);
    git.map_or_else(|why| why != Errno::NOENT, |_| true)
}

/// What a directory calls the thing that was just opened as `asked`. It has to
/// be the same name but for capitals and for how an accent is written.
fn name_of(directory: &OwnedFd, asked: &str, opened: (i32, u64)) -> Result<String, Refused> {
    let mut found = None;
    for entry in Dir::read_from(directory)?.take(NAMES) {
        let entry = entry?;
        let Some(name) = text(entry.file_name()) else {
            continue;
        };
        if name == asked {
            found = Some(name.to_owned());
            break;
        }
        // One file can have several names in one directory, as hard links.
        if entry.ino() == opened.1 && is_same_name(name, asked) {
            found = Some(name.to_owned());
        }
    }
    let name = found.ok_or(Refused::NotFound)?;
    check_name(&name)?;
    let stat = statat(directory, &*name, AtFlags::SYMLINK_NOFOLLOW)?;
    // Something else can have the name by now.
    (id(&stat) == opened)
        .then_some(name)
        .ok_or(Refused::NotFound)
}

fn text(name: &CStr) -> Option<&str> {
    name.to_str().ok()
}

fn is_same_name(one: &str, other: &str) -> bool {
    let how =
        CFStringCompareFlags::CompareCaseInsensitive | CFStringCompareFlags::CompareNonliteral;
    let (one, other) = (CFString::from_str(one), CFString::from_str(other));
    one.compare(Some(&other), how) == CFComparisonResult::CompareEqualTo
}

impl ForAgents {
    pub(crate) fn new(path: String, opened: Opened) -> Self {
        Self { path, opened }
    }

    /// Tells this file from any other, and how many bytes it has.
    pub(crate) fn which(&self) -> ((i32, u64), u64) {
        (self.opened.id, self.opened.size)
    }

    /// To read some of it. None when that would fetch it.
    pub(crate) fn to_look_into(&self) -> Option<&OwnedFd> {
        (!self.opened.is_online_only).then_some(&self.opened.file)
    }

    /// How many bytes reading it takes, and whether it can be text. The start
    /// says that of most files that are none, and what is only online is left
    /// there.
    pub(crate) fn is_worth_reading(&self) -> (u64, bool) {
        let size = self.opened.size;
        if self.opened.is_online_only || size > FILE_BYTES {
            return (0, false);
        }
        let mut start = [0; BINARY_LOOK];
        match pread(&self.opened.file, &mut start, 0) {
            Ok(read) if !is_binary(&start[..read]) => (size, true),
            _ => (size.min(BINARY_LOOK as u64), false),
        }
    }

    /// The text that was looked at is the one that is given: the file is read
    /// once.
    pub fn text(self) -> Result<AgentText, Refused> {
        self.text_up_to(FILE_BYTES)
    }

    /// The same for a file that has to be shorter.
    pub(crate) fn text_up_to(self, most: u64) -> Result<AgentText, Refused> {
        Ok(self.raw_up_to(most)?.map_or_else(|why| why, Raw::given))
    }

    /// The text before any key is taken out, or why there is none.
    pub(crate) fn raw(self) -> Result<Result<Raw, AgentText>, Refused> {
        self.raw_up_to(FILE_BYTES)
    }

    fn raw_up_to(self, most: u64) -> Result<Result<Raw, AgentText>, Refused> {
        if self.opened.is_online_only {
            return Ok(Err(AgentText::NotDownloaded));
        }
        let Some(bytes) = self.opened.bytes(most)? else {
            return Ok(Err(AgentText::TooLarge));
        };
        if is_binary(&bytes) {
            return Ok(Err(AgentText::Binary));
        }
        let path = self.path;
        let text = String::from_utf8(bytes).map_err(|_| AgentText::NotUtf8);
        Ok(text.map(|text| Raw { path, text }))
    }
}

/// A text as it is in the file. That can be more than an agent gets, so nobody
/// can have it from here.
pub(crate) struct Raw {
    path: String,
    text: String,
}

impl Raw {
    /// What of it an agent gets.
    pub(crate) fn given(self) -> AgentText {
        match without_keys(&self.path, self.text) {
            Some((text, keys)) => AgentText::Text { text, keys },
            None => AgentText::Kept,
        }
    }

    /// Whether this can be in there in capitals or in small letters. `text` has
    /// small ones. A no is certain, and costs far less than [`Raw::given`].
    pub(crate) fn can_have(&self, text: &str) -> bool {
        // Two letters that are not in ASCII have a small one that is: the signs for
        // kelvin and for an I with a dot. Other small letters are not looked at here.
        let is_plain =
            self.text.is_ascii() || text.is_ascii() && !self.text.contains(['\u{212a}', '\u{130}']);
        !is_plain || self.text.to_ascii_lowercase().contains(text)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use super::*;
    use crate::keys::MASK;
    use crate::testing::{pipe, temp_dir, write};

    const CANARY: &str = "canary";

    fn root(real: &Path) -> Root {
        Root::open(real).expect("opens")
    }

    /// The path and the text of a file, as an agent gets them.
    fn read(root: &Root, path: &str) -> Result<(String, String), Refused> {
        let file = root.open_for_agents(path)?;
        let name = file.path.clone();
        match file.text()? {
            AgentText::Text { text, .. } => Ok((name, text)),
            AgentText::Kept => Err(Refused::Kept),
            other => panic!("{path}: {other:?}"),
        }
    }

    fn names(listing: &AgentListing) -> Vec<&str> {
        let entries = listing.listing.entries.iter();
        entries.map(|it| it.name.as_str()).collect()
    }

    #[test]
    fn a_name_is_the_one_of_the_drive() {
        let (_dir, real) = temp_dir();
        write(&real.join("Read Me.md"), "text");
        // Written with an accent of its own.
        write(&real.join("Cafe\u{301}/Menu\u{e9}.txt"), "text");
        fs::hard_link(real.join("Read Me.md"), real.join("another.md")).expect("link");
        let root = root(&real);
        let path = |asked: &str| read(&root, asked).map(|it| it.0);
        for (asked, wanted) in [
            ("Read Me.md", "Read Me.md"),
            ("read me.MD", "Read Me.md"),
            ("another.md", "another.md"),
            ("ANOTHER.md", "another.md"),
            ("Cafe\u{301}/Menu\u{e9}.txt", "Cafe\u{301}/Menu\u{e9}.txt"),
            ("CAF\u{c9}/menue\u{301}.TXT", "Cafe\u{301}/Menu\u{e9}.txt"),
        ] {
            assert_eq!(path(asked).as_deref(), Ok(wanted), "{asked:?}");
        }
        let listing = root.list_for_agents("CAF\u{c9}").expect("lists");
        assert_eq!(listing.path, "Cafe\u{301}");
        assert_eq!(path("gone"), Err(Refused::NotFound));
    }

    /// The drive opens each of these. None may give what is in there.
    #[test]
    fn left_out_by_other_spelling() {
        let (_dir, real) = temp_dir();
        for path in [
            "credentials.json",
            "server.key",
            ".ssh/config",
            "deep/.docker/config.json",
            "a/.env",
            ".git/config",
        ] {
            write(&real.join(path), CANARY);
        }
        let root = root(&real);
        let mut opened = 0;
        for path in [
            "credentials.json",
            "CREDENTIALS.JSON",
            "credential\u{17f}.json",
            "credential\u{17f}.j\u{17f}on",
            "server.\u{212a}ey",
            "SERVER.KEY",
            ".ssh/config",
            ".SSH/config",
            ".\u{17f}\u{17f}h/config",
            ".s\u{17f}h/CONFIG",
            ".\u{df}h/config",
            ".\u{1e9e}h/config",
            "deep/.doc\u{212a}er/config.json",
            "DEEP/.docker/config.json",
            "a/.ENV",
            "A/.env",
            ".g\u{131}t/config",
            ".G\u{130}T/config",
            ".git/config",
            ".GIT/config",
        ] {
            opened += usize::from(real.join(path).exists());
            let found = read(&root, path);
            let refused = [Refused::Kept, Refused::NotFound, Refused::Git];
            assert!(found.is_err_and(|it| refused.contains(&it)), "{path:?}");
            let folder = path.rsplit_once('/').map_or("", |it| it.0);
            if !["", "a", "A"].contains(&folder) {
                let found = root.list_for_agents(folder);
                assert!(found.is_err_and(|it| refused.contains(&it)), "{folder:?}");
            }
        }
        // Or this test would say nothing.
        assert!(opened > 10, "{opened}");
    }

    #[test]
    fn what_is_left_out_of_a_list() {
        let (_dir, real) = temp_dir();
        for path in [
            "src/main.rs",
            ".env",
            ".env.example",
            "key.pem",
            ".ssh/config",
            ".git/config",
            "module/.git",
            "module/file",
            "other/.git/config",
        ] {
            write(&real.join(path), CANARY);
        }
        symlink("/etc", real.join("link")).expect("link");
        symlink("/etc/hosts", real.join("my.key")).expect("link");
        let root = root(&real);
        let top = root.list_for_agents("").expect("lists");
        assert_eq!(names(&top), [".env.example", "link", "src"]);
        // `.env`, `key.pem`, `my.key`, `.ssh` and two repositories.
        assert_eq!((top.left_out, top.listing.truncated), (6, false));
        let src = root.list_for_agents("src").expect("lists");
        assert_eq!((names(&src), src.left_out), (vec!["main.rs"], 0));
        for (path, why) in [
            ("module", Refused::Nested),
            ("other", Refused::Nested),
            (".ssh", Refused::Kept),
            (".git", Refused::Git),
            ("link", Refused::Link),
            ("src/main.rs", Refused::NotAFolder),
            ("gone", Refused::NotFound),
            ("..", Refused::Path),
            ("/", Refused::Path),
        ] {
            assert_eq!(root.list_for_agents(path), Err(why), "{path}");
        }
        for (path, why) in [
            ("module/file", Refused::Nested),
            ("other/deep/file", Refused::Nested),
            ("other/.git/config", Refused::Git),
            ("link/hosts", Refused::Link),
            ("my.key", Refused::Kept),
            // Says nothing about whether there is one.
            ("src/.env", Refused::Kept),
            ("src", Refused::NotAFile),
            ("../x", Refused::Path),
        ] {
            assert_eq!(read(&root, path), Err(why), "{path}");
        }
    }

    #[test]
    fn what_is_in_a_file_counts_too() {
        let (_dir, real) = temp_dir();
        let begin = format!("-----BEGIN {}-----", "RSA PRIVATE KEY");
        write(
            &real.join("notes.txt"),
            format!("{begin}\n{}", "Ab3/".repeat(16)),
        );
        write(
            &real.join("a.ts"),
            format!("const it = 'AKIA{}'\n", "Q2".repeat(8)),
        );
        write(&real.join("large"), vec![b'a'; 2 * 1024 * 1024 + 1]);
        write(&real.join("binary"), b"a\0b");
        write(&real.join("latin"), b"caf\xe9");
        pipe(&real.join("pipe"));
        let mut root = root(&real);
        let text = |path: &str| root.open_for_agents(path)?.text();
        assert_eq!(text("notes.txt"), Ok(AgentText::Kept));
        let wanted = AgentText::Text {
            text: format!("const it = '{MASK}'\n"),
            keys: 1,
        };
        assert_eq!(text("a.ts"), Ok(wanted));
        assert_eq!(text("large"), Ok(AgentText::TooLarge));
        assert_eq!(text("binary"), Ok(AgentText::Binary));
        assert_eq!(text("latin"), Ok(AgentText::NotUtf8));
        assert_eq!(text("pipe"), Err(Refused::NotAFile));
        root.is_online_only = |stat| stat.st_size == 3;
        let found = root.open_for_agents("binary").expect("opens").text();
        assert_eq!(found, Ok(AgentText::NotDownloaded));
    }

    /// The name is looked up after the file was opened, and something else can
    /// have it by then.
    #[test]
    fn a_name_that_was_given_to_something_else() {
        let (_dir, real) = temp_dir();
        write(&real.join("file"), "one");
        let root = root(&real);
        let (_, stat) = open_file(&root.folder, "file").expect("opens");
        let opened = id(&stat);
        let name = |asked| name_of(&root.folder, asked, opened);
        assert_eq!(name("file").as_deref(), Ok("file"));
        fs::rename(real.join("file"), real.join("server.key")).expect("rename");
        assert_eq!(name("file"), Err(Refused::NotFound));
        write(&real.join("file"), "two");
        assert_eq!(name("file"), Err(Refused::NotFound));
        assert_eq!(name("FILE"), Err(Refused::NotFound));
    }
}
