//! Reads server-sent events.
//!
//! Written here rather than taken from a crate because of the limits: an event
//! that never ends must not fill the memory.

/// The largest event, and the largest line. Real ones are a few kilobytes.
const MAX_EVENT: usize = 1 << 20;

/// An event or a line is larger than [`MAX_EVENT`].
#[derive(Debug, PartialEq, Eq)]
pub(super) struct TooLarge;

/// Puts events together from pieces of any size.
///
/// Only the data of an event is kept. The providers repeat the event's name
/// inside it, or use no names.
#[derive(Default)]
pub(super) struct Parser {
    /// The bytes of the line so far. Kept as bytes because a piece can end in
    /// the middle of a character.
    line: Vec<u8>,
    data: String,
    has_data: bool,
    /// The last byte was `\r`, so a `\n` now belongs to the same line end.
    after_cr: bool,
    started: bool,
}

impl Parser {
    /// Takes in the next piece and returns the events it completes.
    pub(super) fn push(&mut self, piece: &[u8]) -> Result<Vec<String>, TooLarge> {
        let mut events = Vec::new();
        let mut rest = piece;
        while let Some(&first) = rest.first() {
            if std::mem::take(&mut self.after_cr) && first == b'\n' {
                rest = &rest[1..];
                continue;
            }
            let end = rest.iter().position(|b| matches!(b, b'\n' | b'\r'));
            let part = &rest[..end.unwrap_or(rest.len())];
            if self.line.len() + part.len() > MAX_EVENT {
                return Err(TooLarge);
            }
            self.line.extend_from_slice(part);
            let Some(end) = end else { break };
            self.after_cr = rest[end] == b'\r';
            rest = &rest[end + 1..];
            if let Some(event) = self.end_of_line()? {
                events.push(event);
            }
        }
        Ok(events)
    }

    fn end_of_line(&mut self) -> Result<Option<String>, TooLarge> {
        let bytes = std::mem::take(&mut self.line);
        let mut line = bytes.as_slice();
        if !std::mem::replace(&mut self.started, true) {
            line = line.strip_prefix("\u{feff}".as_bytes()).unwrap_or(line);
        }
        if line.is_empty() {
            let data = std::mem::take(&mut self.data);
            return Ok(std::mem::take(&mut self.has_data).then_some(data));
        }
        // Anything else is a comment, a name, or a field without meaning here.
        let value = match line.strip_prefix(b"data") {
            Some([]) => &[][..],
            Some([b':', b' ', value @ ..] | [b':', value @ ..]) => value,
            _ => return Ok(None),
        };
        if self.data.len() + value.len() >= MAX_EVENT {
            return Err(TooLarge);
        }
        if std::mem::replace(&mut self.has_data, true) {
            self.data.push('\n');
        }
        self.data.push_str(&String::from_utf8_lossy(value));
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(text: &[u8]) -> Vec<String> {
        Parser::default().push(text).expect("small")
    }

    #[test]
    fn sse_fields() {
        for (text, expected) in [
            ("data: a\n\n", vec!["a"]),
            ("data:a\n\n", vec!["a"]),
            ("data:  a\n\n", vec![" a"]),
            ("data: a\r\n\r\n", vec!["a"]),
            ("data: a\r\ndata: b\r\n\r\n", vec!["a\nb"]),
            ("data: a\r\r", vec!["a"]),
            ("data: a\r\n\ndata: b\n\r\n", vec!["a", "b"]),
            ("data: a\ndata: b\n\n", vec!["a\nb"]),
            ("data\n\n", vec![""]),
            ("data:\n\n", vec![""]),
            // Names, comments, other fields and fields that only look like data.
            ("event: x\nid: 7\nretry: 9\ndata: a\n\n", vec!["a"]),
            (": keep going\n\n: more\ndata: a\n:\n\n", vec!["a"]),
            ("database: no\nda: no\nnothing\ndata: a\n\n", vec!["a"]),
            // Without data there is no event, and a blank line too many is fine.
            ("event: ping\n\n\n\ndata: a\n\n", vec!["a"]),
            ("\u{feff}data: a\n\n", vec!["a"]),
            // An event that was not finished does not count.
            ("data: a\n\ndata: b\n", vec!["a"]),
            ("data: a\n\ndata: b", vec!["a"]),
        ] {
            assert_eq!(whole(text.as_bytes()), expected, "{text:?}");
        }
        // What is not UTF-8 is replaced and not refused.
        assert_eq!(whole(b"data: a\xff\n\n"), ["a\u{fffd}"]);
    }

    #[test]
    fn sse_split_anywhere() {
        let text = "\u{feff}: hi\r\nevent: x\r\ndata: gr\u{fc}n \u{1f980}\u{1f468}\u{200d}\u{1f469}\r\n\
                    \r\ndata: two\ndata: lines\n\ndata: \u{4f60}\u{597d}\r\r";
        let expected = whole(text.as_bytes());
        assert_eq!(expected.len(), 3);
        let bytes = text.as_bytes();
        for first in 0..=bytes.len() {
            for second in first..=bytes.len() {
                let mut parser = Parser::default();
                let mut events = Vec::new();
                for piece in [&bytes[..first], &bytes[first..second], &bytes[second..]] {
                    events.extend(parser.push(piece).expect("small"));
                }
                assert_eq!(events, expected, "split at {first} and {second}");
            }
        }
        let mut parser = Parser::default();
        let one_by_one: Vec<_> = bytes
            .iter()
            .flat_map(|byte| parser.push(&[*byte]).expect("small"))
            .collect();
        assert_eq!(one_by_one, expected);
    }

    #[test]
    fn sse_without_an_end_is_bounded() {
        let piece = [b'x'; 64 * 1024];
        // A line that never ends.
        let mut parser = Parser::default();
        let pieces = (0..1_000)
            .take_while(|_| parser.push(&piece).is_ok())
            .count();
        assert!(pieces <= MAX_EVENT / piece.len(), "{pieces} pieces");
        assert!(parser.line.capacity() <= 4 * MAX_EVENT);
        // An event that never ends.
        let line = [b"data: ", &piece[..], b"\n"].concat();
        let mut parser = Parser::default();
        let lines = (0..1_000)
            .take_while(|_| parser.push(&line).is_ok())
            .count();
        assert!(lines <= MAX_EVENT / piece.len(), "{lines} lines");
        // Even one of empty lines of data.
        let mut parser = Parser::default();
        assert!((0..1_000).any(|_| parser.push(&b"data:\n".repeat(4096)).is_err()));
    }
}
