//! What a setup command printed.
//!
//! It can hold anything, secrets too. So it is in a file of its own that only
//! the user can read, and in no event, database or other log. It is kept until
//! the next attempt begins, until the project is purged, or until its workspace
//! is removed or forgotten.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use goober_store::Id;

/// The largest log.
pub(super) const MOST: usize = 1024 * 1024;

/// How much of it is in one answer. In JSON a byte can take six.
const PART: u64 = 256 * 1024;

fn path(data_dir: &Path, workspace: &Id) -> PathBuf {
    let dir = data_dir.join("logs/workspace-setup");
    dir.join(format!("{workspace}.log"))
}

/// An empty log, for a new attempt.
pub(super) fn begin(data_dir: &Path, workspace: &Id) -> io::Result<File> {
    let path = path(data_dir, workspace);
    if let Some(dir) = path.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

/// Part of a log.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) text: String,
    pub(super) next: u64,
    pub(super) size: u64,
}

/// Read from byte `from` on. A number from an earlier and longer log starts
/// again at the beginning.
pub(super) fn read(data_dir: &Path, workspace: &Id, from: u64) -> io::Result<Part> {
    let mut file = match File::open(path(data_dir, workspace)) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Part::default()),
        file => file?,
    };
    let size = file.metadata()?.len();
    let from = if from > size { 0 } else { from };
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(PART).read_to_end(&mut bytes)?;
    let whole = whole_letters(&bytes);
    Ok(Part {
        text: String::from_utf8_lossy(&bytes[..whole]).into_owned(),
        next: from + whole as u64,
        size,
    })
}

/// How much of it there is without a letter whose last bytes are missing. They
/// come with the next part.
fn whole_letters(bytes: &[u8]) -> usize {
    let tail = bytes.len().saturating_sub(3);
    for start in (tail..bytes.len()).rev() {
        // A byte that a letter begins with.
        if bytes[start] >= 0xC0 {
            let unfinished =
                std::str::from_utf8(&bytes[start..]).is_err_and(|err| err.error_len().is_none());
            // Unless there is nothing else, or it would never be read.
            return if unfinished && start > 0 {
                start
            } else {
                bytes.len()
            };
        }
    }
    bytes.len()
}

/// Delete a log, if there is one.
pub(super) fn delete(data_dir: &Path, workspace: &Id) -> io::Result<()> {
    match std::fs::remove_file(path(data_dir, workspace)) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn parts_of_a_log() {
        let dir = tempfile::tempdir().expect("a directory");
        let id = Id::new();
        assert_eq!(read(dir.path(), &id, 5).expect("reads"), Part::default());
        let letters = "caf\u{e9} \u{1f600}\u{1f600}";
        let text = format!("{}{}", "x".repeat(PART as usize - 1), letters);
        let mut log = begin(dir.path(), &id).expect("begins");
        log.write_all(text.as_bytes()).expect("writes");
        let (mut from, mut all) = (0, String::new());
        loop {
            let part = read(dir.path(), &id, from).expect("reads");
            assert_eq!(part.size, text.len() as u64);
            all.push_str(&part.text);
            from = part.next;
            if part.next == part.size {
                break;
            }
        }
        assert_eq!(all, text);
        // A new attempt, and a client that remembers the old one.
        begin(dir.path(), &id)
            .expect("begins")
            .write_all(b"new")
            .expect("writes");
        assert_eq!(read(dir.path(), &id, from).expect("reads").text, "new");
        delete(dir.path(), &id).expect("deletes");
        delete(dir.path(), &id).expect("is gone already");
        assert_eq!(read(dir.path(), &id, 0).expect("reads"), Part::default());
    }

    #[test]
    fn letters_are_not_cut() {
        assert_eq!(whole_letters(b"abc"), 3);
        assert_eq!(whole_letters("a\u{e9}".as_bytes()), 3);
        for cut in 1..4 {
            let bytes = "ab\u{1f600}".as_bytes();
            assert_eq!(whole_letters(&bytes[..2 + cut]), 2, "{cut}");
        }
        // What is no text at all is read as it is.
        assert_eq!(whole_letters(b"a\xff\xff"), 3);
        assert_eq!(whole_letters(b"\xf0\x9f"), 2);
        assert_eq!(whole_letters(b""), 0);
    }
}
