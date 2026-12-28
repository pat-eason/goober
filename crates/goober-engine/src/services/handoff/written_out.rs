//! Which characters stand written out in a text for a coding tool.
//!
//! The text itself is what is looked at, and not the many texts that it was made
//! of: what the user is told has to be true of what is sent.

use std::collections::BTreeSet;

use goober_agents::prompt::Guard;
use goober_protocol::handoff::{WhyWrittenOut, WrittenOut};

const BEGINS: &str = "<U+";

/// Each of them once, the hidden ones first. What somebody has typed in this form
/// themselves was never a character. `brief` is all that was typed.
pub(super) fn written_out(text: &str, brief: &[&str], guard: Guard) -> Vec<WrittenOut> {
    let typed: BTreeSet<_> = brief.iter().flat_map(|it| marks(it)).collect();
    let was_there = |it: char| brief.iter().any(|part| part.contains(it));
    let found: BTreeSet<_> = marks(text)
        .filter(|it| !typed.contains(it) || was_there(*it))
        .filter_map(|it| Some((why(it, guard)?, it)))
        .map(|(why, it)| (why == WhyWrittenOut::ToolCommand, it))
        .collect();
    let shown = found.into_iter().map(|(is_command, it)| WrittenOut {
        shown: format!("{BEGINS}{:04X}>", u32::from(it)),
        why: match is_command {
            true => WhyWrittenOut::ToolCommand,
            false => WhyWrittenOut::Hidden,
        },
    });
    shown.collect()
}

/// None for one that nobody would write out.
fn why(it: char, guard: Guard) -> Option<WhyWrittenOut> {
    if it.is_control() || goober_text::is_hidden(it) {
        return Some(WhyWrittenOut::Hidden);
    }
    let named = guard.anywhere.contains(&it) || guard.line_start.contains(&it);
    named.then_some(WhyWrittenOut::ToolCommand)
}

/// The characters that stand there as `<U+202E>`.
fn marks(text: &str) -> impl Iterator<Item = char> {
    text.split(BEGINS).skip(1).filter_map(|rest| {
        let (digits, _) = rest.split_once('>')?;
        let is_hex = |it: u8| it.is_ascii_digit() || (b'A'..=b'F').contains(&it);
        let fits = (4..=6).contains(&digits.len()) && digits.bytes().all(is_hex);
        let it = u32::from_str_radix(digits, 16).ok().filter(|_| fits)?;
        char::from_u32(it)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUARD: Guard = Guard {
        anywhere: &['@', '$'],
        line_start: &['/', '!'],
    };

    fn of(text: &str, brief: &[&str], guard: Guard) -> Vec<String> {
        let found = written_out(text, brief, guard).into_iter();
        found
            .map(|it| format!("{:?} {}", it.why, it.shown))
            .collect()
    }

    #[test]
    fn each_once_and_why() {
        let text = "a<U+0040>b<U+202E>\n<U+0021>c<U+0040><U+E0041><U+0000>";
        assert_eq!(
            of(text, &[], GUARD),
            [
                "Hidden <U+0000>",
                "Hidden <U+202E>",
                "Hidden <U+E0041>",
                "ToolCommand <U+0021>",
                "ToolCommand <U+0040>",
            ]
        );
        assert_eq!(of("a@b and nothing else", &[], GUARD), [""; 0]);
        // Not in a form that the engine writes, or of no such character.
        let others = "<U+40> <U+202e> <U+D800> <U+0000040> <U+0041> <U+202E <U+>";
        assert_eq!(of(others, &[], GUARD), [""; 0]);
        // For another tool it was somebody who wrote it like this.
        assert_eq!(of("a<U+0040>b", &[], Guard::NONE), [""; 0]);
    }

    #[test]
    fn what_somebody_typed_was_no_character() {
        let brief = "Write <U+202E> for it";
        assert_eq!(of(brief, &[brief], GUARD), [""; 0]);
        let brief = "Write <U+202E> for \u{202e}";
        let text = "Write <U+202E> for <U+202E>";
        assert_eq!(of(text, &[brief], GUARD), ["Hidden <U+202E>"]);
        // The title of a document counts too.
        let title = "What <U+0040> is";
        let text = "What <U+0040> is\nWrite <U+202E> for <U+202E>";
        assert_eq!(of(text, &[title, brief], GUARD), ["Hidden <U+202E>"]);
    }
}
