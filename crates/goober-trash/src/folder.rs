//! A folder that stands for the Trash, for tests and development.

use std::path::{Path, PathBuf};

use rustix::fs::{CWD, Mode, RenameFlags, mkdir, renameat_with};
use rustix::io::Errno;

use crate::{NotTrashed, Trash, TrashedItem};

/// Moves into a directory that is on the same drive as what it is given.
#[derive(Debug, Clone)]
pub struct FolderTrash {
    dir: PathBuf,
}

impl FolderTrash {
    /// The directory is made when the first thing goes into it.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

impl Trash for FolderTrash {
    fn trash(&self, path: &Path) -> Result<TrashedItem, NotTrashed> {
        let name = path.file_name().and_then(|it| it.to_str());
        let name = name.ok_or(NotTrashed)?;
        match mkdir(&self.dir, Mode::RWXU) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(_) => return Err(NotTrashed),
        }
        // As the system does it: something with the same name stays, and the new
        // one gets another.
        for number in 1..1000 {
            let resulting_path = self.dir.join(match number {
                1 => name.to_owned(),
                _ => format!("{name} {number}"),
            });
            match renameat_with(CWD, path, CWD, &resulting_path, RenameFlags::NOREPLACE) {
                Ok(()) => {
                    let resulting_path = Some(resulting_path);
                    return Ok(TrashedItem { resulting_path });
                }
                Err(Errno::EXIST) => {}
                Err(_) => break,
            }
        }
        Err(NotTrashed)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_folder_is_moved_and_nothing_replaced() {
        let dir = tempfile::Builder::new().prefix("gb-").tempdir_in("/tmp");
        let dir = dir.expect("a directory");
        let trash = FolderTrash::new(dir.path().join("trash"));
        let place = dir.path().join("shop");
        for (text, name) in [("one", "shop"), ("two", "shop 2")] {
            fs::create_dir(&place).expect("create");
            fs::write(place.join("file"), text).expect("write");
            let item = trash.trash(&place).expect("moves it");
            let there = item.resulting_path.expect("a place");
            assert_eq!(there, dir.path().join("trash").join(name));
            assert!(!place.exists());
            let file = fs::read_to_string(there.join("file"));
            assert_eq!(file.expect("is there"), text);
        }
        assert_eq!(trash.trash(&place), Err(NotTrashed), "there is none");
    }
}
