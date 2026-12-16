//! The user's own Trash.

use std::path::Path;

use objc2::rc::autoreleasepool;
use objc2_foundation::{NSFileManager, NSURL};

use crate::{NotTrashed, Trash, TrashedItem};

/// `NSFileManager`'s `trashItemAtURL:resultingItemURL:error:`. On a drive that
/// has no Trash it fails, and nothing is moved.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemTrash;

impl Trash for SystemTrash {
    fn trash(&self, path: &Path) -> Result<TrashedItem, NotTrashed> {
        autoreleasepool(|_| {
            let url = NSURL::from_directory_path(path).ok_or(NotTrashed)?;
            let mut moved = None;
            NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&url, Some(&mut moved))
                .map_err(|_| NotTrashed)?;
            Ok(TrashedItem {
                resulting_path: moved.and_then(|url| url.to_file_path()),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    use super::*;

    /// Run it by hand, once for each version of macOS:
    ///
    /// ```text
    /// cargo test -p goober-trash -- --ignored real_trash --nocapture
    /// ```
    ///
    /// It makes one folder with a random name in the directory for temporary
    /// files, with two small files in it, moves that folder to the Trash of
    /// whoever runs it, and moves it back. Nothing else is touched, and nothing
    /// in the Trash is listed. When moving back fails, the folder stays in the
    /// Trash, and the test says what it is called.
    #[test]
    #[ignore = "puts a folder into the Trash of whoever runs it"]
    fn real_trash() {
        let dir = tempfile::Builder::new().prefix("gb-").tempdir();
        let dir = dir.expect("a directory");
        let id = dir.path().file_name().expect("a name").to_string_lossy();
        let name = format!("goober-trash-test-{id}");
        let place = dir.path().canonicalize().expect("exists").join(&name);
        fs::create_dir(&place).expect("create");
        fs::write(place.join(".env"), "a secret").expect("write");
        fs::write(place.join("edit.txt"), [0, 159, 146, 150]).expect("write");
        let inode = fs::metadata(&place).expect("is there").ino();

        let item = SystemTrash.trash(&place).expect("moves it");
        assert!(!place.exists(), "it is still where it was");
        let there = item.resulting_path;
        let there = there.unwrap_or_else(|| panic!("macOS did not say where {name} went"));
        println!("It went to the Trash, and no permission was needed for that.");

        let back = fs::rename(&there, &place);
        back.unwrap_or_else(|err| {
            panic!("could not move {name} back, so it is in your Trash: {err}");
        });
        let found = fs::metadata(&place).expect("is there");
        assert_eq!(found.ino(), inode, "it was copied and not moved");
        let read = |name: &str| fs::read(place.join(name)).expect("reads");
        assert_eq!(read(".env"), b"a secret");
        assert_eq!(read("edit.txt"), [0, 159, 146, 150]);
        println!("It came back as it was.");
    }
}
