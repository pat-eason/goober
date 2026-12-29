//! What a skill says about itself.
//!
//! The file can begin with a few settings between two lines of dashes, written in
//! YAML. Three of them matter here, and each is one text, so this reads only as much
//! of YAML as a text can be: on one line, in quotes, or on lines of its own below.
//! Everything else in there is for the tools. It isn't looked at, and nothing in it
//! is ever done.

/// Longer ones say more than fits in a line of a list. In characters.
const DESCRIPTION: usize = 300;
const HINT: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// In one line. Without one of its own it is the first line of the text.
    pub description: Option<String>,
    /// What to write behind the name.
    pub hint: Option<String>,
    /// Not so for one that only the tools themselves use.
    pub is_offered: bool,
}

impl About {
    /// `text` is a whole file, or its start.
    pub fn of(text: &str) -> Self {
        let (settings, rest) = apart(text);
        let find = |key: &str| value(settings, key).filter(|it| !it.is_empty());
        let first = || {
            let mut lines = rest.lines().map(|it| it.trim_start_matches('#').trim());
            lines.find(|it| !it.is_empty()).map(str::to_owned)
        };
        let short = |text: String, most| in_short(&text, most);
        Self {
            description: find("description")
                .or_else(first)
                .map(|it| short(it, DESCRIPTION)),
            hint: find("argument-hint").map(|it| short(it, HINT)),
            is_offered: !find("user-invocable").is_some_and(|it| {
                ["false", "no", "off"].contains(&it.to_ascii_lowercase().as_str())
            }),
        }
    }
}

/// The settings at the start and what comes after them. Both without the dashes.
pub fn apart(text: &str) -> (&str, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let is_dashes = |line: &str| line.trim_end() == "---";
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|it| is_dashes(it)) else {
        return ("", text);
    };
    let mut at = first.len();
    for line in lines {
        if is_dashes(line) {
            return (&text[first.len()..at], &text[at + line.len()..]);
        }
        at += line.len();
    }
    // It goes on after what there is here, or nobody has closed it.
    (&text[first.len()..], "")
}

/// The text that a setting has, in one line.
fn value(settings: &str, key: &str) -> Option<String> {
    let mut lines = settings.lines();
    let first = lines.find_map(|it| it.strip_prefix(key)?.trim_start().strip_prefix(':'))?;
    // `:` is only the end of a key with a blank behind it.
    if first.starts_with(|it: char| !it.is_whitespace()) {
        return None;
    }
    let first = first.trim();
    // It goes on for as long as the lines are set in.
    let more = lines.take_while(|it| it.trim().is_empty() || it.starts_with([' ', '\t']));
    let more = more.map(str::trim);
    let is_block = first.starts_with(['|', '>'])
        && first[1..]
            .chars()
            .all(|it| matches!(it, '-' | '+' | '0'..='9'));
    let all: Vec<_> = match is_block {
        true => more.collect(),
        false => std::iter::once(first).chain(more).collect(),
    };
    let all = all.join(" ");
    Some(match is_block {
        true => all,
        false => plain(&all),
    })
}

/// A text without its quotes, or without the comment behind it.
fn plain(text: &str) -> String {
    let text = text.trim();
    let mut rest = text.chars();
    match rest.next() {
        Some('\'') => {
            let mut inner = String::new();
            let mut rest = rest.peekable();
            while let Some(it) = rest.next() {
                // Two of them stand for one.
                if it == '\'' && rest.next_if_eq(&'\'').is_none() {
                    break;
                }
                inner.push(it);
            }
            inner
        }
        Some('"') => {
            let mut inner = String::new();
            while let Some(it) = rest.next() {
                match it {
                    '"' => break,
                    '\\' => match rest.next() {
                        Some('n' | 't' | 'r') => inner.push(' '),
                        Some(it) => inner.push(it),
                        None => break,
                    },
                    it => inner.push(it),
                }
            }
            inner
        }
        _ => {
            let comment = text.find(" #").unwrap_or(text.len());
            text[..comment].trim_end().to_owned()
        }
    }
}

/// With one blank between the words, and cut where it is too long.
fn in_short(text: &str, most: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}\u{2026}", text[..at].trim_end()),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(text: &str) -> (Option<String>, Option<String>, bool) {
        let About {
            description,
            hint,
            is_offered,
        } = About::of(text);
        (description, hint, is_offered)
    }

    fn description(settings: &str) -> Option<String> {
        About::of(&format!("---\n{settings}\n---\nThe text.\n")).description
    }

    #[test]
    fn what_a_skill_says_about_itself() {
        let all = "---\nname: plan\ndescription: Make a plan: first look, then ask # not this\n\
                   argument-hint: [what] [how far]\nallowed-tools: Bash(rm *)\n---\n# Plan\n";
        let found = about(all);
        assert_eq!(
            found.0.as_deref(),
            Some("Make a plan: first look, then ask")
        );
        assert_eq!(found.1.as_deref(), Some("[what] [how far]"));
        assert!(found.2);
        // Without settings it is what the text begins with.
        let bare = about("\n\n## Fix the *build*\n\nRun it.\n");
        assert_eq!(bare, (Some("Fix the *build*".into()), None, true));
        assert_eq!(about(""), (None, None, true));
        assert_eq!(about("---\n---\n"), (None, None, true));
        for (word, is_offered) in [
            ("false", false),
            ("False", false),
            ("\"false\"", false),
            ("no", false),
            ("true", true),
            ("maybe", true),
        ] {
            let text = format!("---\nuser-invocable: {word}\n---\nx\n");
            assert_eq!(About::of(&text).is_offered, is_offered, "{word}");
        }
    }

    #[test]
    fn every_way_to_write_a_text() {
        for (settings, wanted) in [
            ("description: plain", "plain"),
            ("description:   far off  ", "far off"),
            ("description: \"in: quotes # all\"", "in: quotes # all"),
            (r#"description: "say \"hi\"\nnow""#, "say \"hi\" now"),
            ("description: 'it''s one'", "it's one"),
            ("description: >-\n  folded\n  text\nname: x", "folded text"),
            ("description: |\n  kept\n\n  lines\nname: x", "kept lines"),
            ("description: goes\n  on here\nname: x", "goes on here"),
            ("name: x\r\ndescription: windows\r", "windows"),
        ] {
            assert_eq!(description(settings).as_deref(), Some(wanted), "{settings}");
        }
        // Not its key, or nothing in it: then it is the first line.
        for settings in [
            "descriptions: x",
            "  description: x",
            "description:x",
            "description:",
            "description: \"\"",
        ] {
            assert_eq!(
                description(settings).as_deref(),
                Some("The text."),
                "{settings}"
            );
        }
        let long = description(&format!("description: {}", "ab ".repeat(500)));
        let long = long.expect("there is one");
        assert!(long.ends_with('\u{2026}') && long.chars().count() <= DESCRIPTION + 1);
    }

    #[test]
    fn where_the_settings_end() {
        assert_eq!(apart("---\na: b\n---\nrest"), ("a: b\n", "rest"));
        assert_eq!(apart("\u{feff}---\r\na: b\r\n---\r\nx"), ("a: b\r\n", "x"));
        assert_eq!(apart("no\n---\nx\n---\n"), ("", "no\n---\nx\n---\n"));
        assert_eq!(apart("---\na: b\n"), ("a: b\n", ""));
        assert_eq!(apart("----\na\n"), ("", "----\na\n"));
    }
}
