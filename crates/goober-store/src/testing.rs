//! Helpers for tests, in the crate and in `tests/`.
#![allow(dead_code)]

use std::cell::Cell;
use std::collections::HashSet;
use std::hash::{BuildHasher, RandomState};
use std::ops::Range;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

/// A fresh data directory with a short name, removed at the end.
pub fn data_dir() -> TempDir {
    tempfile::Builder::new()
        .prefix("goober.")
        .tempdir_in("/tmp")
        .expect("a temporary directory")
}

/// The bytes of a file, or nothing when it does not exist.
///
/// Read by another process on purpose: closing a file drops every POSIX lock
/// this process has on it, SQLite's among them, and the store may be open.
pub fn read_raw(file: &Path) -> Vec<u8> {
    let read = Command::new("/bin/cat")
        .arg(file)
        .output()
        .expect("cat runs");
    assert!(read.status.success() || !file.exists(), "{file:?}");
    read.stdout
}

/// Text that can be recognised from any piece of it.
///
/// Most of it is in Hangul syllables, at three bytes a letter, and no two
/// canaries of a thread share a letter. So two letters in a row, the shortest
/// prefix the search index keeps, are already six bytes that occur nowhere
/// else. The last word is in Latin letters with a capital and an accent, which
/// the tokenizer folds away.
#[derive(Clone)]
pub struct Canary {
    pub text: String,
    pieces: HashSet<Vec<u8>>,
    letters: Range<u32>,
}

/// Two Hangul letters.
const PIECE: usize = 6;
/// Long enough that two random words do not share one.
const LATIN_PIECE: usize = 8;

/// How many letters each canary has for itself, and the first of all.
const LETTERS: u32 = 48;
const FIRST: u32 = 0xAC00;
const LAST: u32 = 0xD7A3;
thread_local! {
    /// Tests run on a thread each, so this counts the canaries of one test.
    /// Make them on the test's own thread, not inside a command.
    static CANARIES: Cell<u32> = const { Cell::new(0) };
}

impl Canary {
    /// Use the letters again, for a test that makes one database after another.
    pub fn start_over() {
        CANARIES.set(0);
    }

    pub fn new() -> Self {
        Self::with_words(4)
    }

    /// Each word is ten letters, so 31 bytes with its space.
    pub fn with_words(words: usize) -> Self {
        let random = RandomState::new();
        let mut count = 0u64;
        let mut pick = |from: u32| {
            count += 1;
            (random.hash_one(count) % u64::from(from)) as u32
        };
        let first = FIRST + CANARIES.replace(CANARIES.get() + 1) * LETTERS;
        assert!(first + LETTERS <= LAST, "too many canaries in one test");
        let mut pieces = HashSet::new();
        let mut text = String::new();
        for _ in 0..words {
            let word: Vec<char> = (0..10)
                .map(|_| char::from_u32(first + pick(LETTERS)).expect("a letter"))
                .collect();
            for pair in word.windows(2) {
                pieces.insert(pair.iter().collect::<String>().into_bytes());
            }
            text.extend(word);
            text.push(' ');
        }
        let latin: Vec<u8> = (0..16)
            .map(|_| b"bcdfghjkmpqtvwxz"[pick(16) as usize])
            .collect();
        pieces.extend(latin.windows(LATIN_PIECE).map(<[u8]>::to_vec));
        // "u" with two dots becomes "u" in the index.
        text.push('\u{dc}');
        text.push_str(&String::from_utf8(latin).expect("ASCII"));
        Self {
            text,
            pieces,
            letters: first..first + LETTERS,
        }
    }

    /// One that finds a piece of any of these, so that a file is read once.
    pub fn any_of<'a>(canaries: impl IntoIterator<Item = &'a Self>) -> Self {
        let mut all = Self {
            text: String::new(),
            pieces: HashSet::new(),
            letters: 0..0,
        };
        for canary in canaries {
            all.pieces.extend(canary.pieces.iter().cloned());
        }
        all
    }

    /// How many different pieces of this text are in `bytes`.
    pub fn pieces_in(&self, bytes: &[u8]) -> usize {
        let lower = bytes.to_ascii_lowercase();
        let found: HashSet<&[u8]> = lower
            .windows(PIECE)
            // Where a letter of three bytes may begin; only to save time.
            .filter(|window| window[0] >= 0xE0)
            .chain(lower.windows(LATIN_PIECE))
            .filter(|window| window[0].is_ascii_lowercase() || window[0] >= 0xE0)
            .filter(|window| self.pieces.contains(*window))
            .collect();
        found.len()
    }

    /// How many single letters of this text are in `bytes`. Finds even a
    /// fragment of a word that the search index split off, but three bytes are
    /// few, so this is for small amounts of data.
    pub fn letters_in(&self, bytes: &[u8]) -> usize {
        bytes
            .windows(3)
            .filter_map(|window| std::str::from_utf8(window).ok()?.chars().next())
            .filter(|letter| self.letters.contains(&u32::from(*letter)))
            .count()
    }

    pub fn piece_count(&self) -> usize {
        self.pieces.len()
    }

    /// Every file under `dir` that holds a piece of this text, with how many.
    /// Looks at all files, so one that nobody thought of is found too.
    pub fn files(&self, dir: &Path) -> Vec<(String, usize)> {
        let mut found = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("lists")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                found.extend(self.files(&path));
                continue;
            }
            let pieces = self.pieces_in(&read_raw(&path));
            if pieces > 0 {
                let name = path.file_name().expect("a name").to_string_lossy();
                found.push((name.into_owned(), pieces));
            }
        }
        found
    }
}

/// Copy the files of a database as they are now, which is what a crash at this
/// moment would leave. The shared-memory file is left out: SQLite makes it
/// again, as it does after a restart.
pub fn crash_copy(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("lists") {
        let path = entry.expect("an entry").path();
        let name = path.file_name().expect("a name");
        if path.is_file() && !name.to_string_lossy().ends_with("-shm") {
            let copied = Command::new("/bin/cp")
                .arg(&path)
                .arg(to.join(name))
                .status()
                .expect("cp runs");
            assert!(copied.success());
        }
    }
}
