//! Blocks of code in a text: what a fence is, for everybody who has to know
//! whether something is inside of one or has to put one around something.

/// Goes through the lines of a text, one after the other.
#[derive(Debug, Default)]
pub struct Fences {
    /// The character and the length of the fence that is open.
    open: Option<(u8, usize)>,
}

impl Fences {
    /// Whether this line is outside of every block. The lines with the fences
    /// themselves are not.
    pub fn is_outside(&mut self, line: &str) -> bool {
        match (self.open, mark(line)) {
            (None, Some((mark, length, info))) if mark == b'~' || !info.contains('`') => {
                self.open = Some((mark, length));
                false
            }
            (Some((open, length)), Some((mark, closing, rest)))
                if mark == open && closing >= length && rest.trim().is_empty() =>
            {
                self.open = None;
                false
            }
            (open, _) => open.is_none(),
        }
    }

    /// Whether a block goes on after the last line.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

/// The fence that a line opens or closes: its character, its length, and what
/// comes after it. It can stand in a quote or a list, so the indent is free.
fn mark(line: &str) -> Option<(u8, usize, &str)> {
    let line = line.trim_start_matches(|it: char| it.is_whitespace() || it == '>');
    let mark = *line.as_bytes().first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let rest = line.trim_start_matches(char::from(mark));
    let length = line.len() - rest.len();
    (length >= 3).then_some((mark, length, rest))
}

/// A fence that nothing in these texts can close.
pub fn around<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    let runs = texts.into_iter().map(|text| {
        let runs = text.split(|it| it != '`').map(str::len);
        runs.max().unwrap_or(0)
    });
    "`".repeat(runs.max().unwrap_or(0).max(2) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines outside of every block.
    fn outside(text: &str) -> Vec<&str> {
        let mut fences = Fences::default();
        text.split('\n')
            .filter(|line| fences.is_outside(line))
            .collect()
    }

    #[test]
    fn what_is_in_a_block() {
        for (text, expected) in [
            ("a\n```\nb\n```\nc", vec!["a", "c"]),
            ("```rust\na\n\nb", vec![]),
            ("~~~\na\n```\nb\n~~~~\nc", vec!["c"]),
            ("````\n```\na\n```\n````\nb", vec!["b"]),
            ("> ```\n> a\n> ```\n> b", vec!["> b"]),
            ("  ```\n  a\n  ``` \nb", vec!["b"]),
            ("```not a fence``` a", vec!["```not a fence``` a"]),
            ("```\na\n``` b\nc", vec![]),
            ("``\na", vec!["``", "a"]),
        ] {
            assert_eq!(outside(text), expected, "{text:?}");
        }
    }

    #[test]
    fn nothing_closes_the_fence_around_it() {
        for (texts, length) in [
            (vec![], 3),
            (vec!["a"], 3),
            (vec!["a ``` b", "`"], 4),
            (vec!["a", "``````````\n`"], 11),
        ] {
            let fence = around(texts.iter().copied());
            assert_eq!(fence.len(), length, "{texts:?}");
            let mut fences = Fences::default();
            assert!(!fences.is_outside(&fence));
            for line in texts.iter().flat_map(|text| text.split('\n')) {
                assert!(!fences.is_outside(line) && fences.is_open());
            }
        }
    }
}
