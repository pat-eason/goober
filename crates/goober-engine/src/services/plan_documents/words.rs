//! The one form in which a document keeps its text, and how long it can be.
//!
//! Every line break is stored as LF, whoever wrote it and whatever they sent.
//! What the user types stays as it is otherwise. In the text of everybody else a
//! character that nobody sees is written out before it is stored. So what they
//! read later is what is stored, to the letter, and what they repeat of it is
//! found again.

use std::borrow::Cow;

use goober_protocol::plan_documents::PlanDocumentLimits as Limits;
use goober_text::visible;

use super::DocumentError;
use super::keys::{has_private_key, masked};
use super::lines::lines;
use crate::services::workspace::short;

/// What stays as it is in a text with several lines.
const KEPT: &str = "\n\t";

/// The text with LF for every line break.
pub(super) fn with_line_feeds(text: String) -> String {
    match text.contains('\r') {
        true => text.replace("\r\n", "\n").replace('\r', "\n"),
        false => text,
    }
}

/// Text as somebody gets to read it: what nobody would see is written out. It has
/// the same lines.
pub(super) fn written_out(text: &str) -> Cow<'_, str> {
    visible(text, KEPT)
}

/// Text of the user as everybody else gets it: without what looks like a key, and
/// with hidden characters written out. Text of theirs is the same as before,
/// because it was stored like that.
pub(in crate::services) fn for_others(text: &str) -> Cow<'_, str> {
    match masked(text) {
        Cow::Borrowed(text) => written_out(text),
        Cow::Owned(text) => Cow::Owned(written_out(&text).into_owned()),
    }
}

/// What somebody else than the user writes, as it is stored, and whether
/// something in it was a key.
pub(super) fn clean(text: String) -> Result<(String, bool), DocumentError> {
    let text = with_line_feeds(text);
    if has_private_key(&text) {
        // Nothing of it is stored, so that whoever wrote it notices.
        return Err(DocumentError::refused(
            "private_key",
            "there is a private key in this text, so nothing of it was written",
        ));
    }
    let without = masked(&text);
    let keys = matches!(without, Cow::Owned(_));
    let clean = written_out(&without).into_owned();
    Ok((clean, keys))
}

/// A title: one line, with nothing hidden in it. That is the same for everybody,
/// because it stands in lists and in what an agent is told.
pub(super) fn title(text: &str) -> Result<String, DocumentError> {
    short("title", text, Limits::TITLE)?
        .ok_or_else(|| DocumentError::refused("name_empty", "title: there has to be one"))
}

/// The same of somebody else than the user, and whether something in it was a key.
pub(super) fn title_of_others(text: &str) -> Result<(String, bool), DocumentError> {
    let without = masked(text);
    let keys = matches!(without, Cow::Owned(_));
    Ok((title(&without)?, keys))
}

/// That a document has room for this.
pub(super) fn check_length(text: &str) -> Result<(), DocumentError> {
    if text.len() > Limits::BYTES {
        return Err(DocumentError::refused(
            "document_too_long",
            format!(
                "a document has at most {} bytes, and this has {}",
                Limits::BYTES,
                text.len()
            ),
        ));
    }
    let many = lines(text).count();
    if many > Limits::LINES {
        return Err(DocumentError::refused(
            "document_too_many_lines",
            format!(
                "a document has at most {} lines, and this has {many}",
                Limits::LINES
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(checked: Result<(), DocumentError>) -> Option<String> {
        checked.err().map(|err| err.code().to_owned())
    }

    #[test]
    fn every_line_break_is_one() {
        for (text, stored) in [
            ("a\r\nb\rc\n", "a\nb\nc\n"),
            ("\r\r\n\n\r", "\n\n\n\n"),
            ("\r", "\n"),
            ("none", "none"),
        ] {
            assert_eq!(with_line_feeds(text.to_owned()), stored, "{text:?}");
        }
    }

    #[test]
    fn what_is_written_out_has_the_same_lines() {
        let text = "a\tb\u{202e}c\0\n\u{e0041}\n\u{2028}\n<!-- x -->\n";
        let shown = written_out(text);
        assert_eq!(
            shown,
            "a\tb<U+202E>c<U+0000>\n<U+E0041>\n<U+2028>\n<!-- x -->\n"
        );
        assert_eq!(lines(&shown).count(), lines(text).count());
        // Once is enough.
        assert_eq!(written_out(&shown), shown);
        // One line at a time gives the same.
        let each: String = lines(text)
            .map(|line| written_out(line).into_owned())
            .collect();
        assert_eq!(each, shown);
    }

    #[test]
    fn a_document_is_as_long_as_it_can_be() {
        assert_eq!(code(check_length(&"x".repeat(65_536))), None);
        let one_more = "x".repeat(65_537);
        assert_eq!(
            code(check_length(&one_more)).as_deref(),
            Some("document_too_long")
        );
        // Bytes, and not characters.
        let wide = "\u{e4}".repeat(40_000);
        assert_eq!(
            code(check_length(&wide)).as_deref(),
            Some("document_too_long")
        );
        assert_eq!(code(check_length(&"\n".repeat(4_000))), None);
        assert_eq!(
            code(check_length(&"\n".repeat(4_001))).as_deref(),
            Some("document_too_many_lines")
        );
        let last_without_a_break = format!("{}x", "\n".repeat(4_000));
        assert_eq!(
            code(check_length(&last_without_a_break)).as_deref(),
            Some("document_too_many_lines")
        );
    }

    #[test]
    fn a_title_is_one_line() {
        assert_eq!(title("  The plan ").expect("fine"), "The plan");
        assert_eq!(
            title(&"x".repeat(120)).expect("fine").len(),
            120,
            "as long as it can be"
        );
        for (text, code) in [
            ("", "name_empty"),
            (" \t ", "name_empty"),
            ("one\ntwo", "name_characters"),
            ("one\rtwo", "name_characters"),
            ("one\u{2028}two", "name_characters"),
            ("\u{202e}one", "name_characters"),
            ("one\u{e0041}", "name_characters"),
            (&"x".repeat(121), "text_too_long"),
        ] {
            assert_eq!(title(text).expect_err("refused").code(), code, "{text:?}");
        }
    }
}
