//! What a client may call things, and how much it may say about them.
//!
//! Longer texts are kept exactly as they were given. Names are trimmed, and a
//! name that does not look like what it is gets refused: somebody has to be
//! able to tell two of them apart, and to read what a question on screen is
//! about.

use goober_chat::{Handle, HandleError};
use goober_protocol::workspace::{Color, Icon, Limits};
use goober_store::{StoreError, Value};
pub(crate) use goober_text::has_hidden;

use super::{Rows, WorkspaceError};

/// A name that has to be there. `field` is what the client calls it.
pub(in crate::services) fn name(field: &'static str, text: &str) -> Result<String, WorkspaceError> {
    short(field, text, Limits::NAME)?.ok_or_else(|| {
        WorkspaceError::refused("name_empty", format!("{field}: there has to be one"))
    })
}

/// One line of text without anything hidden in it. None when it is empty.
pub(crate) fn short(
    field: &'static str,
    text: &str,
    most: usize,
) -> Result<Option<String>, WorkspaceError> {
    let text = text.trim();
    within(field, text, most)?;
    if has_hidden(text) {
        return Err(WorkspaceError::refused(
            "name_characters",
            format!(
                "{field}: line breaks, control characters and characters that hide or \
                 reorder text are not allowed"
            ),
        ));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// Text that is kept as it is. None when it is empty.
pub(crate) fn long(
    field: &'static str,
    text: String,
    most: usize,
) -> Result<Option<String>, WorkspaceError> {
    within(field, &text, most)?;
    Ok((!text.is_empty()).then_some(text))
}

/// Text that a shell will run, which is kept as it is. It can have several
/// lines, but none may hide anything: the user is asked to trust what they see.
/// None when there is nothing in it.
pub(in crate::services) fn command(
    field: &'static str,
    text: String,
    most: usize,
) -> Result<Option<String>, WorkspaceError> {
    within(field, &text, most)?;
    if text
        .split('\n')
        .any(|line| has_hidden(&line.replace('\t', " ")))
    {
        return Err(WorkspaceError::refused(
            "command_characters",
            format!(
                "{field}: control characters and characters that hide or reorder text are not \
                 allowed"
            ),
        ));
    }
    Ok((!text.trim().is_empty()).then_some(text))
}

fn within(field: &'static str, text: &str, most: usize) -> Result<(), WorkspaceError> {
    // Counting stops early on a text that is far too long.
    if text.chars().nth(most).is_some() {
        return Err(WorkspaceError::refused(
            "text_too_long",
            format!("{field}: at most {most} characters"),
        ));
    }
    Ok(())
}

/// How a text begins, on one line: as many whole words as fit, and a sign that
/// there is more. None when there are no words in it. What is hidden in it stays,
/// so whoever shows it has to show that.
pub(super) fn first(text: &str) -> Option<String> {
    on_one_line(text.split_whitespace())
}

/// The same for what was said in a thread, without the agents that it is for. The
/// app begins a message there with one of them, so all threads that branched from
/// answers of one agent would look alike. When nothing else was said it is that.
/// `handles` are those of all agents, and any other word with an `@` stays.
pub(in crate::services) fn first_in_thread(text: &str, handles: &[String]) -> Option<String> {
    let is_agent = |word: &&str| {
        let name = word.strip_prefix('@').unwrap_or_default();
        let name = name.trim_end_matches([',', ':', '.', '!', '?']);
        handles.iter().any(|it| it.eq_ignore_ascii_case(name))
    };
    on_one_line(text.split_whitespace().skip_while(is_agent)).or_else(|| first(text))
}

fn on_one_line<'a>(words: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut line = String::new();
    let mut length = 0;
    for word in words {
        let space = usize::from(!line.is_empty());
        let longer = length + space + word.chars().count();
        if longer > Limits::FIRST_WORDS {
            if line.is_empty() {
                // One endless word, such as an address.
                line = word.chars().take(Limits::FIRST_WORDS).collect();
            }
            line.push('\u{2026}');
            break;
        }
        if space == 1 {
            line.push(' ');
        }
        line.push_str(word);
        length = longer;
    }
    (!line.is_empty()).then_some(line)
}

/// The name an agent is mentioned by. Stricter than what the chat can handle,
/// and the chat is asked as well: it knows which names are its own.
pub(super) fn handle(text: &str) -> Result<String, WorkspaceError> {
    let shape = (2..=32).contains(&text.len())
        && text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .bytes()
            .all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || b"-_".contains(&it));
    match Handle::new(text) {
        Ok(_) if shape => Ok(text.to_owned()),
        Err(HandleError::Reserved) if shape => Err(WorkspaceError::refused(
            "handle_reserved",
            "handle: the app itself speaks under this name",
        )),
        _ => Err(WorkspaceError::refused(
            "handle_invalid",
            "handle: 2 to 32 of a-z, 0-9, - and _, the first a letter",
        )),
    }
}

/// A provider's id of a model. It goes into the event log, where it stays, so
/// it has to look like one. A key pasted into the wrong field does not.
pub(crate) fn model(text: &str) -> Result<Value, WorkspaceError> {
    let allowed = |it: u8| it.is_ascii_alphanumeric() || b"._:/@-".contains(&it);
    let start = text.get(..3).unwrap_or_default().to_ascii_lowercase();
    let is_key = ["sk-", "fw_", "fw-"].contains(&start.as_str());
    let refused = || {
        WorkspaceError::refused(
            "model_invalid",
            format!(
                "model: at most {} of a-z, A-Z, 0-9 and . _ : / @ -, and not an API key",
                Limits::MODEL
            ),
        )
    };
    if is_key || text.len() > Limits::MODEL || !text.bytes().all(allowed) {
        return Err(refused());
    }
    Value::token(text).map_err(|_| refused())
}

/// The colour and icon of something, where the client chose them.
pub(super) struct Look {
    color: Option<Color>,
    icon: Option<Icon>,
}

impl Look {
    pub(super) fn parse(color: Option<&str>, icon: Option<&str>) -> Result<Self, WorkspaceError> {
        let unknown = |field: &str| {
            WorkspaceError::refused(
                "identifier_unknown",
                format!("{field}: not one of the names there are"),
            )
        };
        let color = color.map(|it| Color::from_name(it).ok_or_else(|| unknown("color")));
        let icon = icon.map(|it| Icon::from_name(it).ok_or_else(|| unknown("icon")));
        Ok(Self {
            color: color.transpose()?,
            icon: icon.transpose()?,
        })
    }

    /// What the client chose.
    pub(super) fn names(&self) -> (Option<&'static str>, Option<&'static str>) {
        (self.color.map(Color::as_str), self.icon.map(Icon::as_str))
    }

    /// Fill in what is left open: the n-th channel gets the n-th colour and the
    /// n-th icon, and both start again at the end of their list. `table` is
    /// `channel` or `project`.
    pub(super) fn or_next(
        &self,
        db: &impl Rows,
        table: &'static str,
    ) -> Result<(&'static str, &'static str), StoreError> {
        let sql = format!("SELECT count(*) FROM {table}");
        let count = db.one(&sql, [], |row| row.get::<_, i64>(0))?.unwrap_or(0);
        let count = usize::try_from(count).unwrap_or(0);
        let color = self.color.unwrap_or(Color::ALL[count % Color::ALL.len()]);
        let icon = self.icon.unwrap_or(Icon::ALL[count % Icon::ALL.len()]);
        Ok((color.as_str(), icon.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_trimmed_and_otherwise_kept() {
        for (given, kept) in [
            ("  Garden \t", "Garden"),
            ("a  b", "a  b"),
            ("\u{a0}Caf\u{e9}\u{2003}", "Caf\u{e9}"),
            // A decomposed letter stays decomposed.
            ("Cafe\u{301}", "Cafe\u{301}"),
            ("\u{1F469}\u{200D}\u{1F4BB}", "\u{1F469}\u{200D}\u{1F4BB}"),
            // A heart on fire: a joiner may follow a selector.
            (
                "\u{2764}\u{FE0F}\u{200D}\u{1F525}",
                "\u{2764}\u{FE0F}\u{200D}\u{1F525}",
            ),
            (
                "\u{2764}\u{FE0F} 1\u{FE0F}\u{20E3}",
                "\u{2764}\u{FE0F} 1\u{FE0F}\u{20E3}",
            ),
            // Persian, which needs the non-joiner.
            (
                "\u{645}\u{6CC}\u{200C}\u{62E}",
                "\u{645}\u{6CC}\u{200C}\u{62E}",
            ),
            (
                "\u{5E9}\u{5DC}\u{5D5}\u{5DD}",
                "\u{5E9}\u{5DC}\u{5D5}\u{5DD}",
            ),
        ] {
            assert_eq!(name("name", given).expect("a name"), kept, "{given:?}");
        }
    }

    #[test]
    fn names_show_what_they_are() {
        for bad in [
            "two\nlines",
            "tab\there",
            "nul\0",
            "esc\u{1b}[31m",
            "rtl\u{202E}fdp.exe",
            "isolate\u{2066}x",
            "mark\u{200F}x",
            "zero\u{200B}width",
            "bom\u{FEFF}x",
            "soft\u{AD}hyphen",
            "tag\u{E0041}x",
            "filler\u{3164}x",
            "line\u{2028}x",
            "a\u{200D}b",
            "\u{1F469}\u{200D}",
            "a\u{FE0F}",
            // One emoji can carry a whole sentence behind it.
            "\u{1F469}\u{E0162}\u{E0165}\u{E015E}",
            "\u{2764}\u{FE0F}\u{FE0F}",
            "\u{1F469}\u{200D}\u{FE0F}\u{1F4BB}",
            "\u{645}\u{200C}\u{200C}\u{62E}",
            "\u{1F469}\u{200D}\u{200C}\u{200D}\u{1F4BB}",
            "blank\u{2800}x",
        ] {
            let refused = name("name", bad).expect_err("refused");
            assert_eq!(refused.code(), "name_characters", "{bad:?}");
        }
        for empty in ["", "  ", "\n\t"] {
            let refused = name("name", empty).expect_err("refused");
            assert_eq!(refused.code(), "name_empty", "{empty:?}");
        }
    }

    #[test]
    fn lengths_are_counted_in_characters() {
        let most = "\u{1F469}".repeat(Limits::NAME);
        assert_eq!(name("name", &most).expect("fits"), most);
        let refused = name("name", &format!("{most}x")).expect_err("refused");
        assert_eq!(refused.code(), "text_too_long");
        assert_eq!(
            refused.to_string(),
            "text_too_long: name: at most 100 characters"
        );
        // Spaces around a name do not count.
        assert!(name("name", &format!(" {most} ")).is_ok());
    }

    #[test]
    fn long_text_is_kept_as_it_is() {
        let text = "  # Rules\r\n\t- be kind\u{200B}\0 \n".to_owned();
        let kept = long("persona", text.clone(), 100).expect("fits");
        assert_eq!(kept, Some(text));
        assert_eq!(long("persona", String::new(), 100).expect("fits"), None);
        assert!(long("persona", "x".repeat(101), 100).is_err());
    }

    #[test]
    fn the_first_words_are_whole_ones_on_one_line() {
        assert_eq!(first(" \n\t "), None);
        assert_eq!(
            first("  Why is\n\n the   cart slow? ").as_deref(),
            Some("Why is the cart slow?")
        );
        let fits = format!("{} {}", "a".repeat(29), "b".repeat(30));
        assert_eq!(first(&fits), Some(fits.clone()));
        assert_eq!(first(&format!("{fits} c")), Some(format!("{fits}\u{2026}")));
        let endless = "\u{1F469}".repeat(Limits::FIRST_WORDS + 1);
        let cut = "\u{1F469}".repeat(Limits::FIRST_WORDS);
        assert_eq!(first(&endless), Some(format!("{cut}\u{2026}")));
        // Whoever shows it says what is in it.
        assert_eq!(first("a\u{202E}b").as_deref(), Some("a\u{202E}b"));
    }

    #[test]
    fn a_thread_is_not_known_by_the_agent_it_begins_with() {
        let handles = ["finch", "margo"].map(str::to_owned);
        for (text, expected) in [
            ("@finch what about refunds?", "what about refunds?"),
            ("@Finch, @margo: which one?", "which one?"),
            ("Ask @finch about it", "Ask @finch about it"),
            // Not one of them.
            ("@finches fly south", "@finches fly south"),
            ("@media print is broken", "@media print is broken"),
            ("finch is a bird", "finch is a bird"),
            // There is nothing else.
            (" @finch \n", "@finch"),
        ] {
            assert_eq!(
                first_in_thread(text, &handles).as_deref(),
                Some(expected),
                "{text:?}"
            );
        }
        assert_eq!(first_in_thread(" \n", &handles), None);
    }

    /// Everything this accepts can also be spoken under in a chat.
    #[test]
    fn a_handle_is_one_for_the_chat_too() {
        // Every byte in every place that matters, and the lengths around the
        // limits.
        let mut tried: Vec<String> = (0..=255u8)
            .flat_map(|byte| {
                let it = char::from(byte);
                [
                    format!("{it}"),
                    format!("{it}a"),
                    format!("a{it}"),
                    format!("a{it}b"),
                ]
            })
            .collect();
        tried.extend((0..40).map(|length| "a".repeat(length)));
        tried.extend(["goober", "Goober", "GOOBER", "goobers", "sage"].map(str::to_owned));
        let mut accepted = 0;
        for text in tried {
            if handle(&text).is_ok() {
                accepted += 1;
                assert!(Handle::new(&text).is_ok(), "{text:?}");
            }
        }
        // 26 + 2 * (26 + 10 + 2) from the bytes, 31 lengths, and two words.
        assert_eq!(accepted, 26 + 2 * 38 + 31 + 2);
    }

    #[test]
    fn a_model_is_not_a_key() {
        for good in [
            "claude-opus-5",
            "gpt-5.1",
            "ft:gpt-4o:acme::abc123",
            "accounts/fireworks/models/kimi-k2",
        ] {
            assert!(model(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "two words",
            "caf\u{e9}",
            "sk-ant-not-a-real-key",
            "SK-x",
            "fw_not-a-real-key",
            &"x".repeat(129),
            &"0a".repeat(20),
        ] {
            let refused = model(bad).expect_err("refused");
            assert_eq!(refused.code(), "model_invalid", "{bad}");
        }
    }
}
