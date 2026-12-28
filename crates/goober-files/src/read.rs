//! Reading one file.

use std::fs::File;
use std::io::Read;

use crate::error::Refused;
use crate::limits::{BINARY_LOOK, FILE_BYTES, LINES, LONG_LINE};
use crate::open::{Opened, Root};

/// A file, as far as it can be shown as text.
#[derive(Debug, PartialEq, Eq)]
pub struct FileRead {
    /// In bytes. Of a file that grows, as many as there were at first, or as
    /// were read if those are more.
    pub size: u64,
    pub content: Content,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Content {
    Text(Text),
    TooLarge,
    /// Has zero bytes near its start.
    Binary,
    /// Text in another encoding, or no text.
    NotUtf8,
    /// Only online. It was not fetched.
    NotDownloaded,
}

/// Lines end with `\n` and with nothing else, as they do for git. Their numbers
/// start at 1.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Text {
    /// Up to the end of line number [`LINES`].
    pub text: String,
    /// How many lines the whole file has.
    pub lines: usize,
    /// The file goes on after the text.
    pub truncated: bool,
    /// The lines with more than [`LONG_LINE`] characters.
    pub long_lines: Vec<LongLine>,
    /// The lines that have a carriage return in them, other than at their end.
    /// Many programs start a new line there.
    pub lone_cr: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LongLine {
    pub line: usize,
    /// Its length in characters, which is that of the whole line.
    pub chars: usize,
}

impl Root {
    /// Read a file to show it. A file that cannot be shown is no error.
    pub fn read(&self, path: &str) -> Result<FileRead, Refused> {
        let opened = self.open_file(path)?;
        let size = opened.size;
        let found = |content| Ok(FileRead { size, content });
        if opened.is_online_only {
            return found(Content::NotDownloaded);
        }
        let Some(bytes) = opened.bytes(FILE_BYTES)? else {
            return Ok(FileRead {
                size: size.max(FILE_BYTES + 1),
                content: Content::TooLarge,
            });
        };
        let size = size.max(bytes.len() as u64);
        let content = match String::from_utf8(bytes) {
            Ok(text) if is_binary(text.as_bytes()) => Content::Binary,
            Ok(text) => Content::Text(Text::of(text)),
            Err(err) if is_binary(err.as_bytes()) => Content::Binary,
            Err(_) => Content::NotUtf8,
        };
        Ok(FileRead { size, content })
    }
}

impl Opened {
    /// All of the file, or None when it has more than `most` bytes. No more than
    /// one byte above that is read, whatever the system says about its size.
    pub fn bytes(self, most: u64) -> Result<Option<Vec<u8>>, Refused> {
        if self.is_online_only {
            return Err(Refused::NotDownloaded);
        }
        if self.size > most {
            return Ok(None);
        }
        up_to(File::from(self.file), most, self.size)
    }
}

fn up_to(from: impl Read, most: u64, expected: u64) -> Result<Option<Vec<u8>>, Refused> {
    let mut bytes = Vec::with_capacity(usize::try_from(expected.min(most)).unwrap_or(0) + 1);
    let read = from.take(most.saturating_add(1)).read_to_end(&mut bytes);
    read.map_err(|_| Refused::Unreadable)?;
    Ok((bytes.len() as u64 <= most).then_some(bytes))
}

pub(crate) fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_LOOK)].contains(&0)
}

impl Text {
    fn of(mut text: String) -> Self {
        let mut found = Self::default();
        let mut end = None;
        let mut at = 0;
        for (index, line) in text.split_inclusive('\n').enumerate() {
            at += line.len();
            found.lines += 1;
            // What comes after the last line that is shown is only counted.
            if index >= LINES {
                continue;
            }
            if index + 1 == LINES {
                end = Some(at);
            }
            let number = index + 1;
            let line = match line.strip_suffix('\n') {
                Some(line) => line.strip_suffix('\r').unwrap_or(line),
                None => line,
            };
            // Counting is slow, and no line has more characters than bytes.
            if line.len() > LONG_LINE {
                let chars = line.chars().count();
                if chars > LONG_LINE {
                    let line = number;
                    found.long_lines.push(LongLine { line, chars });
                }
            }
            if line.contains('\r') {
                found.lone_cr.push(number);
            }
        }
        if let Some(end) = end.filter(|end| *end < text.len()) {
            text.truncate(end);
            found.truncated = true;
        }
        found.text = text;
        found
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs::{self, Permissions};
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::testing::{temp_dir, write};

    fn text(of: &str) -> Text {
        Text::of(of.to_owned())
    }

    #[test]
    fn files_limits() {
        let (_dir, real) = temp_dir();
        let root = Root::open(&real).expect("opens");
        let read = |bytes: &[u8]| {
            write(&real.join("file"), bytes);
            let read = root.read("file").expect("reads");
            assert!(read.size >= bytes.len() as u64);
            read.content
        };
        let most = usize::try_from(FILE_BYTES).expect("fits");
        assert_eq!(read(&vec![b'a'; 3 * 1024 * 1024]), Content::TooLarge);
        assert_eq!(read(&vec![b'a'; most + 1]), Content::TooLarge);
        assert!(matches!(read(&vec![b'a'; most]), Content::Text(_)));
        assert_eq!(read(b"a\0b"), Content::Binary);
        assert_eq!(read(b"\xff\xfe\0b"), Content::Binary);
        assert_eq!(read(b"caf\xe9\n"), Content::NotUtf8);
        let mut late = vec![b'a'; BINARY_LOOK + 1];
        late[BINARY_LOOK - 1] = 0;
        assert_eq!(read(&late), Content::Binary);
        late[BINARY_LOOK - 1] = b'a';
        late[BINARY_LOOK] = 0;
        assert!(matches!(read(&late), Content::Text(_)));
        assert_eq!(read(b""), Content::Text(Text::default()));

        // One that cannot be read is an error, and so is one that is gone.
        fs::set_permissions(real.join("file"), Permissions::from_mode(0o000)).expect("chmod");
        assert_eq!(root.read("file"), Err(Refused::Unreadable));
        assert_eq!(root.read("other"), Err(Refused::NotFound));
    }

    #[test]
    fn a_file_that_is_only_online_is_not_read() {
        let (_dir, real) = temp_dir();
        write(&real.join("file"), "x");
        let mut root = Root::open(&real).expect("opens");
        root.is_online_only = |stat| stat.st_size == 1;
        let read = root.read("file").expect("answers");
        assert_eq!((read.size, read.content), (1, Content::NotDownloaded));
        let opened = root.open_file("file").expect("opens");
        assert_eq!(opened.bytes(9), Err(Refused::NotDownloaded));
    }

    /// The size that the system gives is not to be relied on.
    #[test]
    fn a_file_that_grows_is_read_up_to_the_limit() {
        struct Endless<'a>(&'a Cell<usize>);
        impl Read for Endless<'_> {
            fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
                into.fill(b'a');
                self.0.set(self.0.get() + into.len());
                Ok(into.len())
            }
        }
        let read = Cell::new(0);
        assert_eq!(up_to(Endless(&read), 1000, 10), Ok(None));
        assert_eq!(read.get(), 1001);

        // And one that did so after it was opened.
        let (_dir, real) = temp_dir();
        write(&real.join("file"), "ab");
        let root = Root::open(&real).expect("opens");
        let open = || root.open_file("file").expect("opens");
        let (first, second) = (open(), open());
        write(&real.join("file"), "abcd");
        assert_eq!(first.size, 2);
        assert_eq!(first.bytes(3), Ok(None));
        assert_eq!(second.bytes(4), Ok(Some(b"abcd".to_vec())));
    }

    #[test]
    fn lines_are_those_of_git() {
        for (of, lines) in [
            ("", 0),
            ("a", 1),
            ("a\n", 1),
            ("a\nb", 2),
            ("\n\n", 2),
            ("a\r\nb\r\n", 2),
            ("a\rb\u{2028}c\u{b}d", 1),
        ] {
            let found = text(of);
            assert_eq!((found.lines, &*found.text), (lines, of), "{of:?}");
            assert!(!found.truncated);
        }
        let found = text("a\r\nb\rc\r\n\r\nd\r\r\ne\r");
        assert_eq!(found.lone_cr, [2, 4, 5]);
    }

    #[test]
    fn long_lines_are_pointed_out() {
        let just = "\u{e9}".repeat(LONG_LINE);
        let long = "\u{e9}".repeat(10_000);
        let found = text(&format!("short\n{long}\r\n{just}\n{long}"));
        let wanted = [2, 4].map(|line| LongLine {
            line,
            chars: 10_000,
        });
        assert_eq!(found.long_lines, wanted);
        assert!(found.lone_cr.is_empty());
    }

    #[test]
    fn many_lines_are_cut() {
        let whole = "a\n".repeat(LINES);
        assert_eq!((text(&whole).lines, text(&whole).truncated), (LINES, false));
        let found = text(&format!("{whole}last \r one"));
        assert_eq!((found.lines, found.truncated), (LINES + 1, true));
        assert_eq!(found.text, whole);
        assert!(found.lone_cr.is_empty());
        assert_eq!(text(&"x\n".repeat(60_000)).lines, 60_000);
    }
}
