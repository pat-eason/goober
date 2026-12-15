//! Finding out who a message is for.

use crate::names::{AgentId, Handle, is_handle_byte};

/// An agent that can be mentioned.
#[derive(Debug, Clone)]
pub struct Member {
    pub id: AgentId,
    pub handle: Handle,
}

/// The members that a message mentions as `@handle`, each once, in the order of
/// their first mention. Unknown names are passed over, and so is everything in
/// code, where an at sign is usually part of the code.
pub fn mentions(text: &str, members: &[Member]) -> Vec<AgentId> {
    let mut found: Vec<AgentId> = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut prose = String::with_capacity(text.len());
    for line in text.split(['\n', '\r']) {
        match (fence, fence_mark(line)) {
            (None, Some((mark, length, info))) if mark == b'~' || !info.contains('`') => {
                fence = Some((mark, length));
            }
            (Some((open, length)), Some((mark, closing, rest)))
                if mark == open && closing >= length && rest.trim().is_empty() =>
            {
                fence = None;
            }
            (None, _) => {
                prose.push_str(line);
                prose.push('\n');
            }
            (Some(_), _) => {}
        }
        // Inline code can go over a line end but not over the end of a
        // paragraph or into a fence.
        if fence.is_some() || line.trim().is_empty() {
            collect(&prose, members, &mut found);
            prose.clear();
        }
    }
    collect(&prose, members, &mut found);
    found
}

/// The fence that a line opens or closes: its character, its length, and what
/// comes after it. It can stand in a quote or a list, so the indent is free.
fn fence_mark(line: &str) -> Option<(u8, usize, &str)> {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || c == '>');
    let mark = *line.as_bytes().first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let length = line.bytes().take_while(|b| *b == mark).count();
    (length >= 3).then(|| (mark, length, &line[length..]))
}

/// Reads a piece of text without fences.
fn collect(text: &str, members: &[Member], found: &mut Vec<AgentId>) {
    let bytes = text.as_bytes();
    // Runs of backticks that nothing closes. Remembering them keeps a text of
    // nothing but backticks from being searched again for each of them.
    let mut unclosed: Vec<usize> = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'`' => {
                let length = run(bytes, at, |b| b == b'`');
                at += length;
                if !unclosed.contains(&length) {
                    match closing_run(bytes, at, length) {
                        Some(end) => at = end,
                        None => unclosed.push(length),
                    }
                }
            }
            b'@' if starts_mention(text, at) => {
                let length = run(bytes, at + 1, is_handle_byte);
                let name = &text[at + 1..at + 1 + length];
                at += 1 + length;
                if let Some(member) = member(name, &text[at..], members)
                    && !found.contains(&member.id)
                {
                    found.push(member.id.clone());
                }
            }
            _ => at += 1,
        }
    }
}

fn run(bytes: &[u8], from: usize, is: impl Fn(u8) -> bool) -> usize {
    bytes[from..].iter().take_while(|b| is(**b)).count()
}

/// Where the inline code that a run of backticks opened ends.
fn closing_run(bytes: &[u8], mut at: usize, length: usize) -> Option<usize> {
    while at < bytes.len() {
        if bytes[at] == b'`' {
            let found = run(bytes, at, |b| b == b'`');
            at += found;
            if found == length {
                return Some(at);
            }
        } else {
            at += 1;
        }
    }
    None
}

/// Not in the middle of a word, such as a mail address, and not escaped.
fn starts_mention(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().is_none_or(|c| {
        !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.' | '+' | '/' | '\\' | '@')
    })
}

fn member<'a>(name: &str, rest: &str, members: &'a [Member]) -> Option<&'a Member> {
    // `@scope/package` and `@example.com` are no mentions, `@kim.` is one.
    let mut next = rest.chars();
    match next.next() {
        Some('/' | '@') => return None,
        Some('.') if next.next().is_some_and(char::is_alphanumeric) => return None,
        Some(c) if c.is_alphanumeric() => return None,
        _ => {}
    }
    let find = |name: &str| members.iter().find(|m| m.handle.is(name));
    find(name).or_else(|| find(name.trim_end_matches(['-', '_'])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn members(handles: &[&str]) -> Vec<Member> {
        handles
            .iter()
            .map(|handle| Member {
                id: AgentId::new(format!("id-{handle}")),
                handle: Handle::new(handle).expect("valid"),
            })
            .collect()
    }

    fn found(text: &str) -> Vec<String> {
        mentions(text, &members(&["a", "b", "kim", "plan-2"]))
            .iter()
            .map(|id| id.as_str().trim_start_matches("id-").to_owned())
            .collect()
    }

    #[test]
    fn mentions_in_messages() {
        for (text, expected) in [
            // Order is kept and each counts once.
            ("@a @b", vec!["a", "b"]),
            ("@b then @a, then @b again", vec!["b", "a"]),
            ("@A and @KIM", vec!["a", "kim"]),
            // Unknown handles.
            ("@nobody @b", vec!["b"]),
            ("@kimberly", vec![]),
            ("no mention at all", vec![]),
            // Punctuation around a mention.
            (
                "(@a), \"@b\": @kim's. @plan-2-",
                vec!["a", "b", "kim", "plan-2"],
            ),
            ("Ask @kim.", vec!["kim"]),
            ("**@a** > @b", vec!["a", "b"]),
            // Parts of other things.
            ("mail pat@a, see @a/b and @b.example.com or \\@kim", vec![]),
            ("@k\u{ef}m @a\u{e9}", vec![]),
            // Code.
            ("```\n@a\n```\n@b", vec!["b"]),
            ("```rust\n@a\n@b", vec![]),
            ("~~~\n@a\n```\n@a\n~~~~\n@b", vec!["b"]),
            ("````\n```\n@a\n```\n````\n@b", vec!["b"]),
            ("- item\n\n      ```\n      @a\n      ```\n  @b", vec!["b"]),
            ("> ```\n> @a\n> ```\n> @b", vec!["b"]),
            ("```\r\n@a\r\n```\r\n@b", vec!["b"]),
            ("use `@a` and ``@b ` @b`` but @kim", vec!["kim"]),
            ("one ` tick and @a", vec!["a"]),
            ("```not a fence``` @a", vec!["a"]),
            ("open ` here\n\n@a ` there", vec!["a"]),
        ] {
            assert_eq!(found(text), expected, "{text:?}");
        }
    }

    #[test]
    fn mentions_in_hostile_text_take_reasonable_time() {
        assert!(found(&"` ".repeat(200_000)).is_empty());
        assert!(found(&"@".repeat(400_000)).is_empty());
        assert!(found(&"`` ` ".repeat(100_000)).is_empty());
    }
}
