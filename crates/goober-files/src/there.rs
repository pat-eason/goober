//! What is under a path, whatever it is, and what tells its contents from others.

use rustix::fs::{AtFlags, FileType, readlinkat, statat};
use sha2::{Digest, Sha256};

use crate::error::Refused;
use crate::limits::COMPARED_BYTES;
use crate::open::{Opened, Root, enter};

/// What has a name in a folder. No link is followed to find out.
#[derive(Debug)]
pub enum There {
    /// Nothing, or something that is only behind a link.
    Nothing,
    File(Opened),
    /// A link, with what is in it.
    Link(Vec<u8>),
    Folder {
        is_repository: bool,
    },
}

/// Contents that have an id.
#[derive(Debug, Clone, Copy)]
pub enum Contents<'a> {
    Nothing,
    File {
        bytes: &'a [u8],
        is_executable: bool,
    },
    Link(&'a [u8]),
}

impl Contents<'_> {
    /// The same for the same contents, whenever they were written, and another
    /// one for all others. It is 64 digits.
    pub fn id(self) -> String {
        let (kind, bytes): (&[u8], &[u8]) = match self {
            Self::Nothing => (b"nothing", b""),
            Self::File {
                bytes,
                is_executable: true,
            } => (b"program", bytes),
            Self::File { bytes, .. } => (b"file", bytes),
            Self::Link(target) => (b"link", target),
        };
        let digest = Sha256::new().chain_update(kind).chain_update(b"\0");
        let digest = digest.chain_update(bytes).finalize();
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl Root {
    /// Look at what has this path.
    pub fn find(&self, path: &str) -> Result<There, Refused> {
        match self.open_file(path) {
            Ok(opened) => Ok(There::File(opened)),
            Err(Refused::NotFound | Refused::NotAFolder) => Ok(There::Nothing),
            // The path is one, and what it leads to is no file.
            Err(Refused::Link | Refused::NotAFile) => match self.look_closer(path) {
                Err(Refused::Link | Refused::NotFound | Refused::NotAFolder) => Ok(There::Nothing),
                found => found,
            },
            Err(err) => Err(err),
        }
    }

    fn look_closer(&self, path: &str) -> Result<There, Refused> {
        let (way, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut directory = None;
        for part in way.split('/').filter(|it| !it.is_empty()) {
            let next = enter(directory.as_ref().unwrap_or(&self.folder), part)?;
            directory = Some(next);
        }
        let directory = directory.as_ref().unwrap_or(&self.folder);
        let itself = AtFlags::SYMLINK_NOFOLLOW;
        let stat = statat(directory, name, itself)?;
        match FileType::from_raw_mode(stat.st_mode) {
            FileType::Symlink => {
                let target = readlinkat(directory, name, Vec::new())?;
                Ok(There::Link(target.into_bytes()))
            }
            FileType::Directory => {
                let folder = enter(directory, name)?;
                Ok(There::Folder {
                    is_repository: statat(&folder, ".git", itself).is_ok(),
                })
            }
            // It has become one just now.
            FileType::RegularFile => Err(Refused::NotFound),
            _ => Err(Refused::NotAFile),
        }
    }

    /// The id of what is under a path now. None for what is not compared: a
    /// large file, one that is only online, and a repository.
    pub fn content_id(&self, path: &str) -> Result<Option<String>, Refused> {
        Ok(match self.find(path)? {
            There::File(opened) if opened.is_online_only => None,
            There::File(opened) => {
                let is_executable = opened.is_executable;
                let bytes = opened.bytes(COMPARED_BYTES)?;
                bytes.map(|bytes| {
                    let bytes = &bytes;
                    Contents::File {
                        bytes,
                        is_executable,
                    }
                    .id()
                })
            }
            There::Link(target) => Some(Contents::Link(&target).id()),
            There::Folder {
                is_repository: true,
            } => None,
            // Whatever is in it now has names of its own.
            There::Nothing | There::Folder { .. } => Some(Contents::Nothing.id()),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;
    use crate::testing::temp_dir;

    #[test]
    fn the_same_contents_have_the_same_id() {
        let (_dir, real) = temp_dir();
        let root = Root::open(&real).expect("opens");
        let id = |path: &str| root.content_id(path).expect("reads");
        let write = |path: &str, text: &str| fs::write(real.join(path), text).expect("write");
        write("a", "one");
        write("b", "one");
        write("c", "two");
        assert_eq!(id("a"), id("b"));
        assert_eq!(id("a").map(|it| it.len()), Some(64));
        let runs = fs::Permissions::from_mode(0o755);
        write("runs", "one");
        fs::set_permissions(real.join("runs"), runs).expect("chmod");
        symlink("one", real.join("link")).expect("link");
        write("empty", "");
        fs::create_dir(real.join("folder")).expect("create");
        let all = ["a", "c", "runs", "link", "empty", "gone"].map(id);
        for (index, one) in all.iter().enumerate() {
            assert!(one.is_some() && !all[..index].contains(one), "{index}");
        }
        assert_eq!((id("folder"), id("a/x")), (id("gone"), id("gone")));

        // What nobody compares.
        fs::create_dir_all(real.join("own/.git")).expect("create");
        assert_eq!(id("own"), None);
        let large = fs::File::create(real.join("large")).expect("create");
        large.set_len(COMPARED_BYTES + 1).expect("sets");
        assert_eq!(id("large"), None);
        large.set_len(COMPARED_BYTES).expect("sets");
        assert!(id("large").is_some());
    }
}
