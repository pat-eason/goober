//! What is in one directory.

use std::collections::BinaryHeap;
use std::os::fd::OwnedFd;

use rustix::fs::{AtFlags, Dir, FileType, statat};

use crate::error::Refused;
use crate::limits::{ENTRIES, NAMES};
use crate::open::{Root, id, is_git};
use crate::secrets::may_hold_secrets;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// Sorted by the bytes of their names, so in the same order each time.
    pub entries: Vec<Entry>,
    /// There are more. What is here are the first ones in that order.
    pub truncated: bool,
    /// Entries that are left out because their names are not text. Nobody could
    /// ask for one.
    pub unnamed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// In bytes. Of a directory it says nothing.
    pub size: u64,
    /// See [`may_hold_secrets`]. Never for a directory.
    pub secrets_hint: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// Where it leads is not looked at.
    Link,
    /// A pipe, a socket or a device.
    Other,
}

impl Root {
    /// The entries of one directory, and nothing of what is in those. `path` is
    /// empty for the folder itself. What git keeps is left out.
    pub fn list(&self, path: &str) -> Result<Listing, Refused> {
        self.list_up_to(path, ENTRIES, NAMES)
    }

    fn list_up_to(&self, path: &str, most: usize, look_at: usize) -> Result<Listing, Refused> {
        entries_of(&self.open_directory(path)?, path, most, look_at)
    }
}

/// The entries of an open directory, which has this path.
pub(crate) fn entries_of(
    directory: &OwnedFd,
    path: &str,
    most: usize,
    look_at: usize,
) -> Result<Listing, Refused> {
    let mut names = First::new(most);
    let mut unnamed = 0;
    for (number, entry) in Dir::read_from(directory)?.enumerate() {
        if number == look_at {
            names.left_out = true;
            break;
        }
        match entry?.file_name().to_str() {
            Ok("." | "..") => {}
            Ok(name) if is_git(name) => {}
            Ok(name) => names.add(name),
            Err(_) => unnamed += 1,
        }
    }
    let truncated = names.left_out;
    let itself = AtFlags::SYMLINK_NOFOLLOW;
    // Under another spelling of its name.
    let git = statat(directory, ".git", itself).ok().map(|it| id(&it));
    let entries = names
        .names
        .into_sorted_vec()
        .into_iter()
        .filter_map(|name| {
            // One that went meanwhile is not there.
            let stat = statat(directory, &*name, itself).ok()?;
            if git == Some(id(&stat)) {
                return None;
            }
            let kind = match FileType::from_raw_mode(stat.st_mode) {
                FileType::RegularFile => Kind::File,
                FileType::Directory => Kind::Folder,
                FileType::Symlink => Kind::Link,
                _ => Kind::Other,
            };
            Some(Entry {
                secrets_hint: kind != Kind::Folder && may_hold_secrets(&below(path, &name)),
                name,
                kind,
                size: u64::try_from(stat.st_size).unwrap_or(0),
            })
        });
    Ok(Listing {
        entries: entries.collect(),
        truncated,
        unnamed,
    })
}

/// The path of something in the directory `path`.
pub(crate) fn below(path: &str, name: &str) -> String {
    match path {
        "" => name.to_owned(),
        path => format!("{path}/{name}"),
    }
}

/// The first few of any number of names, in order. Keeps no others, so a
/// directory with a million of them takes no more room than another.
struct First {
    names: BinaryHeap<String>,
    most: usize,
    left_out: bool,
}

impl First {
    fn new(most: usize) -> Self {
        Self {
            names: BinaryHeap::new(),
            most,
            left_out: false,
        }
    }

    fn add(&mut self, name: &str) {
        if self.names.len() == self.most {
            self.left_out = true;
            if self.names.peek().is_none_or(|last| name >= last.as_str()) {
                return;
            }
            self.names.pop();
        }
        self.names.push(name.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::testing::{pipe, temp_dir, write};

    fn names(listing: &Listing) -> Vec<&str> {
        listing.entries.iter().map(|it| it.name.as_str()).collect()
    }

    #[test]
    fn files_list_lazy() {
        let (_dir, real) = temp_dir();
        write(&real.join("b/deep/file"), "x");
        write(&real.join("b/.GIT/config"), "x");
        write(&real.join(".git/config"), "x");
        write(&real.join(".env"), "SECRET=1");
        write(&real.join("a.txt"), "abc");
        write(&real.join(".ssh/config"), "x");
        symlink("/etc", real.join("link")).expect("link");
        pipe(&real.join("pipe"));
        let _socket = UnixListener::bind(real.join("socket")).expect("a socket");
        let root = Root::open(&real).expect("opens");

        let listing = root.list("").expect("lists");
        assert!(!listing.truncated);
        assert_eq!(listing.unnamed, 0);
        let found = listing.entries.iter();
        let found: Vec<_> = found
            .map(|it| (it.name.as_str(), it.kind, it.secrets_hint))
            .collect();
        assert_eq!(
            found,
            [
                (".env", Kind::File, true),
                (".ssh", Kind::Folder, false),
                ("a.txt", Kind::File, false),
                ("b", Kind::Folder, false),
                ("link", Kind::Link, false),
                ("pipe", Kind::Other, false),
                ("socket", Kind::Other, false),
            ]
        );
        assert_eq!(listing.entries[2].size, 3);
        assert_eq!(names(&root.list("b").expect("lists")), ["deep"]);
        assert!(root.list(".ssh").expect("lists").entries[0].secrets_hint);

        for (path, why) in [
            ("link", Refused::Link),
            ("a.txt", Refused::NotAFolder),
            ("pipe", Refused::NotAFolder),
            (".git", Refused::Git),
            ("b/.git", Refused::Git),
            ("..", Refused::Path),
            ("/", Refused::Path),
            ("b/", Refused::Path),
            ("gone", Refused::NotFound),
        ] {
            assert_eq!(root.list(path), Err(why), "{path}");
        }
    }

    #[test]
    fn a_large_directory_gives_its_first_names() {
        let (_dir, real) = temp_dir();
        for number in 0..6_000 {
            write(&real.join(format!("{number:05}")), "");
        }
        let root = Root::open(&real).expect("opens");
        let listing = root.list("").expect("lists");
        assert!(listing.truncated);
        let wanted: Vec<_> = (0..5_000).map(|number| format!("{number:05}")).collect();
        assert_eq!(names(&listing), wanted);
        // Exactly as many as there can be are all of them.
        assert!(!root.list_up_to("", 6_000, NAMES).expect("lists").truncated);
        // With more names than anybody looks at it ends as well.
        let some = root.list_up_to("", 10, 100).expect("lists");
        assert_eq!((some.entries.len(), some.truncated), (10, true));
    }

    /// The entry is in the list, and reading it says what is wrong.
    #[test]
    fn what_cannot_be_read_is_listed() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, real) = temp_dir();
        write(&real.join("closed/file"), "x");
        write(&real.join("locked"), "x");
        let close = |name: &str, mode| {
            fs::set_permissions(real.join(name), fs::Permissions::from_mode(mode)).expect("chmod");
        };
        close("locked", 0);
        close("closed", 0);
        let root = Root::open(&real).expect("opens");
        assert_eq!(names(&root.list("").expect("lists")), ["closed", "locked"]);
        assert_eq!(root.list("closed"), Err(Refused::Unreadable));
        close("closed", 0o700);
    }
}
