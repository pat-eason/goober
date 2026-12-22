//! The question at the end of a message.
//!
//! ```text
//! Both would work, so this one is yours.
//!
//! DECISION: What do we plant in the shade?
//! - Beans, two rows
//! - Ferns | by @moss
//! take: 1 | because: beans can be eaten
//! ```
//!
//! It is read whole or not at all. With one line that is not in the form there is
//! no question, because half of one can ask for the opposite of the whole. So
//! nothing is ever left out, counted anew, cut or repaired.
//!
//! The caller has made sure that the message came to its end by itself, and has
//! to look up whether each `by` names an agent that is there.

use goober_text::alike;

use crate::block::{Headers, ends_a_line, part};
use crate::limits;

/// Begins the line with the question.
pub const HEADER: &str = "DECISION:";

const ANSWER: &str = "- ";
const TAKE: &str = "take:";
const BECAUSE: &str = "because:";
const BY: &str = "by @";

/// A question that an agent brings to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub question: String,
    /// Two to four, and no two of them are the same to a person.
    pub answers: Vec<Answer>,
    pub opinion: Option<Opinion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    /// Whose idea it is, as the author says, without the `@`. This is only what
    /// they say.
    pub by: Option<String>,
}

/// Which answer the author would take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opinion {
    /// From 1 on.
    pub take: usize,
    pub why: String,
}

/// What stands at the end of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Block(Block),
    /// The author asks something, and not in the form.
    Unreadable,
    /// There is a list of tasks as well. Then neither of the two is read.
    TwoKinds,
}

/// The question of a message. None when its author asks nothing: also when they
/// only show such lines in a quote or in code.
pub fn read(message: &str) -> Option<Found> {
    let seen = Headers::of(message);
    let is_meant = seen.decisions.own > 0 || seen.tasks.own > 0;
    if !is_meant || seen.decisions.all == 0 {
        return None;
    }
    if seen.tasks.all > 0 {
        return Some(Found::TwoKinds);
    }
    let block = match seen.decisions.all {
        1 => block(message),
        // Nobody can say which of them is meant.
        _ => None,
    };
    Some(block.map_or(Found::Unreadable, Found::Block))
}

/// What a message says before its question, and all of it when it has none that
/// can be read. Whoever is named in the question is not spoken to.
pub fn before(message: &str) -> &str {
    let Some(Found::Block(_)) = read(message) else {
        return message;
    };
    let mut start = 0;
    for line in message.split_inclusive('\n') {
        if line.starts_with(HEADER) {
            break;
        }
        start += line.len();
    }
    &message[..start]
}

/// The same for two texts that say the same to a person: without capitals,
/// spaces and which of two letters that look alike was used.
pub fn key(text: &str) -> String {
    alike::looks(text)
}

/// A question that comes in parts and not at the end of a message. It has the same
/// rules: it is one that a message could ask, to the letter. None for any other.
/// Nobody is named in it, because there is no conversation that they are in.
pub fn checked(question: &str, answers: &[String], opinion: Option<Opinion>) -> Option<Block> {
    let block = Block {
        question: question.to_owned(),
        answers: answers
            .iter()
            .map(|text| Answer {
                text: text.clone(),
                by: None,
            })
            .collect(),
        opinion,
    };
    let mut message = format!("{HEADER} {question}");
    for answer in answers {
        message += &format!("\n{ANSWER}{answer}");
    }
    if let Some(Opinion { take, why }) = &block.opinion {
        message += &format!("\n{TAKE} {take} | {BECAUSE} {why}");
    }
    (read(&message)? == Found::Block(block.clone())).then_some(block)
}

/// The one block of a message that has one header.
fn block(message: &str) -> Option<Block> {
    let mut lines = message.split('\n');
    let question = lines.find_map(|line| line.strip_prefix(HEADER))?;
    let question = text(question, limits::QUESTION)?;
    let mut answers = Vec::new();
    let mut opinion = None;
    let mut over = false;
    for line in lines {
        if line.trim().is_empty() {
            over = true;
        } else if over || opinion.is_some() || line.contains(ends_a_line) {
            return None;
        } else if let Some(line) = line.strip_prefix(ANSWER) {
            if answers.len() == limits::ANSWERS {
                return None;
            }
            answers.push(answer(line)?);
        } else {
            opinion = Some(take(line.strip_prefix(TAKE)?)?);
        }
    }
    let is_there = |it: &Opinion| (1..=answers.len()).contains(&it.take);
    if answers.len() < 2 || !opinion.as_ref().is_none_or(is_there) {
        return None;
    }
    let keys: Vec<_> = answers.iter().map(|it: &Answer| key(&it.text)).collect();
    let again = |(at, it): (usize, &String)| keys[..at].contains(it);
    if keys.iter().enumerate().any(again) {
        return None;
    }
    Some(Block {
        question,
        answers,
        opinion,
    })
}

/// `text`, or `text | by @handle`. There is no other bar in it: an answer is one
/// text, and what stands behind it would not be shown with it.
fn answer(line: &str) -> Option<Answer> {
    let (says, by) = match line.rsplit_once('|') {
        Some((says, by)) => (says, Some(by.trim().strip_prefix(BY)?)),
        None => (line, None),
    };
    let is_name = |it: &str| !it.is_empty() && !it.contains(char::is_whitespace);
    if says.contains('|') || !by.is_none_or(is_name) {
        return None;
    }
    Some(Answer {
        text: text(says, limits::ANSWER)?,
        by: by.map(str::to_owned),
    })
}

/// `number | because: why`. The reason can have more bars in it.
fn take(line: &str) -> Option<Opinion> {
    let (number, why) = line.split_once('|')?;
    let take = match number.trim().as_bytes() {
        [digit @ b'1'..=b'9'] => usize::from(digit - b'0'),
        _ => return None,
    };
    let why = why.trim_start().strip_prefix(BECAUSE)?;
    Some(Opinion {
        take,
        why: text(why, limits::WHY)?,
    })
}

/// A part of a line that has something to read in it.
fn text(line: &str, most: usize) -> Option<String> {
    part(line, most).filter(|text| !key(text).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block as tasks;

    const GOOD: &str = "DECISION: Which color?\n- Red\n- Blue";
    const LIST: &str = "TASKS:\n- Plant it | Two rows | done when: it grows";

    fn plain(answers: &[&str]) -> Block {
        let answer = |text: &&str| Answer {
            text: (*text).to_owned(),
            by: None,
        };
        Block {
            question: "Which color?".to_owned(),
            answers: answers.iter().map(answer).collect(),
            opinion: None,
        }
    }

    #[track_caller]
    fn is(message: &str, expected: Option<Found>) {
        assert_eq!(read(message), expected, "{message:?}");
    }

    #[test]
    fn a_question_at_the_end() {
        for message in [
            GOOD.to_owned(),
            format!("Your turn.\n\n{GOOD}\n \n\n"),
            format!("```\ncode\n```\n{GOOD}"),
            format!("> a quote\n\n{GOOD}"),
            format!("The line `DECISION:` begins one.\n{GOOD}"),
            format!("  DECISION: is not one here.\n{GOOD}"),
            format!("The DECISION: is yours.\n{GOOD}"),
            GOOD.replace("DECISION: ", "DECISION:"),
            GOOD.replace("- Red", "-   Red  "),
        ] {
            is(&message, Some(Found::Block(plain(&["Red", "Blue"]))));
        }
        let four = format!("{GOOD}\n- Green\n- Black");
        let all = plain(&["Red", "Blue", "Green", "Black"]);
        is(&four, Some(Found::Block(all)));
    }

    #[test]
    fn who_and_why() {
        let message = "DECISION: Which color?\n- Red | by @moss\n- Blue\n\
                       take: 2 | because: it is calm | and cheap";
        let mut expected = plain(&["Red", "Blue"]);
        expected.answers[0].by = Some("moss".to_owned());
        expected.opinion = Some(Opinion {
            take: 2,
            why: "it is calm | and cheap".to_owned(),
        });
        is(message, Some(Found::Block(expected)));
    }

    #[test]
    fn what_stands_before() {
        let asks = format!("{GOOD} | by @moss\n\n");
        assert_eq!(before(&asks), "");
        assert_eq!(before(&format!("@reed, see.\n\n{asks}")), "@reed, see.\n\n");
        for message in ["", "@reed?", &format!("{asks}@reed?"), &format!("> {asks}")] {
            assert_eq!(before(message), message);
        }
    }

    #[test]
    fn nobody_asks() {
        for message in [
            String::new(),
            "- Red\n- Blue".to_owned(),
            format!(" {GOOD}"),
            format!("\t{GOOD}"),
            GOOD.replace("DECISION", "Decision"),
            GOOD.replace("DECISION", "**DECISION**"),
            GOOD.replace("DECISION", "\u{200b}DECISION"),
            GOOD.replace("DECISION", "DE\u{421}ISION"),
            GOOD.replace("DECISION:", "DECISION :"),
            // Shown and not meant.
            format!("```\n{GOOD}\n```"),
            format!("```\n{GOOD}"),
            format!("~~~\n```\n{GOOD}"),
            format!("> {}", GOOD.replace('\n', "\n> ")),
            format!("> somebody wrote\n{GOOD}"),
            format!("> somebody wrote\nand so on\n{GOOD}"),
            format!("> {LIST}\n\n```\n{GOOD}\n```"),
            // A list of tasks alone is for somebody else.
            LIST.to_owned(),
        ] {
            is(&message, None);
        }
    }

    /// One line that is wrong, wherever it is, and there is no question.
    #[test]
    fn a_line_that_is_wrong() {
        let take = "take: 1 | because: it is warm";
        let long = |count: usize| "\u{e9}".repeat(count);
        let good = format!("{GOOD}\n- Green\n{take}");
        assert!(matches!(read(&good), Some(Found::Block(_))));
        let lines: Vec<_> = good.split('\n').collect();
        for wrong in [
            "Red",
            "* Red",
            "-Red",
            " - Red",
            "1. Red",
            "- ",
            "- \u{200b}\u{202e}",
            "- Red | warm",
            "- Red | by moss",
            "- Red | by @",
            "- Red | by @moss and @pat",
            "- Red | by @moss | by @pat",
            "- Red | warm | by @moss",
            "- Red | By @moss",
            "- Red\r",
            "- Red | by @moss\r",
            "- Red\u{2028}- Pink",
            "",
            "take: 1 | because: it is first",
            "That is all.",
            "```",
        ] {
            for at in 1..=3 {
                let mut lines = lines.clone();
                lines[at] = wrong;
                is(&lines.join("\n"), Some(Found::Unreadable));
                lines[at] = "- Pink";
                lines.insert(at, wrong);
                is(&lines.join("\n"), Some(Found::Unreadable));
            }
        }
        for wrong in [
            "take: 0 | because: x",
            "take: 4 | because: x",
            "take: 5 | because: x",
            "take: 10 | because: x",
            "take: -1 | because: x",
            "take: +1 | because: x",
            "take: 1. | because: x",
            "take: \u{661} | because: x",
            "take: one | because: x",
            "take: Red | because: x",
            "take: 1, 2 | because: x",
            "take: | because: x",
            "take: 1",
            "take: 1 |",
            "take: 1 | because:",
            "take: 1 | because: \u{200b}",
            "take: 1 | x",
            "take: 1 | why: x",
            "Take: 1 | because: x",
            "- take: 1 | because: x",
            &format!("take: 1 | because: {}", long(301)),
            "take: 1 | because: x\r",
            "take: 1\r | because: x",
            "take: 1 | because: x\n\nThat is all.",
            "take: 1 | because: x\ntake: 1 | because: x",
            "take: 1 | because: x\n- Pink",
        ] {
            is(&good.replace(take, wrong), Some(Found::Unreadable));
        }
        for question in [
            "",
            " ",
            "\u{200b}",
            "Which\rcolor?",
            "Which\u{85}color?",
            &long(201),
        ] {
            is(
                &GOOD.replace("Which color?", question),
                Some(Found::Unreadable),
            );
        }
    }

    #[test]
    fn how_many_and_how_long() {
        let of = |count: usize| {
            let answers = (0..count).map(|at| format!("\n- Answer {at}"));
            format!("DECISION: Which?{}", answers.collect::<String>())
        };
        for count in [0, 1, 5, 6, 1_000] {
            is(&of(count), Some(Found::Unreadable));
        }
        for count in 2..=4 {
            assert!(matches!(read(&of(count)), Some(Found::Block(_))));
        }
        let long = |count: usize| "\u{e9}".repeat(count);
        let with = |question: usize, answer: usize, why: usize| {
            let (question, answer, why) = (long(question), long(answer), long(why));
            read(&format!(
                "DECISION: {question}\n- {answer} | by @moss\n- b\ntake: 1 | because: {why}"
            ))
        };
        let Some(Found::Block(block)) = with(200, 200, 300) else {
            panic!("as long as they can be");
        };
        assert_eq!(block.question, long(200), "nothing is cut");
        for (question, answer, why) in [(201, 1, 1), (1, 201, 1), (1, 1, 301)] {
            assert_eq!(with(question, answer, why), Some(Found::Unreadable));
        }
    }

    #[test]
    fn a_question_in_parts() {
        let ask = |question: &str, answers: &[&str], opinion: Option<(usize, &str)>| {
            let answers: Vec<_> = answers.iter().map(|it| (*it).to_owned()).collect();
            let opinion = opinion.map(|(take, why)| Opinion {
                take,
                why: why.to_owned(),
            });
            checked(question, &answers, opinion)
        };
        let good = ask("Which color?", &["Red", "Blue"], Some((2, "calm | cheap")));
        let good = good.expect("in the form");
        assert_eq!(good.answers, plain(&["Red", "Blue"]).answers);
        assert_eq!(good.opinion.map(|it| it.take), Some(2));
        assert!(ask("Which color?", &["Red", "Blue"], None).is_some());
        for (question, answers, opinion) in [
            ("", &["Red", "Blue"][..], None),
            (" Which color?", &["Red", "Blue"], None),
            ("Which color?\n- Green", &["Red", "Blue"], None),
            ("Which color?\nTASKS:", &["Red", "Blue"], None),
            ("Which color?", &["Red"], None),
            ("Which color?", &["Red", "Red"], None),
            ("Which color?", &["Red", "Blue\n- Green"], None),
            ("Which color?", &["Red", "Blue | by @moss"], None),
            ("Which color?", &["Red", "Blue", "a", "b", "c"], None),
            ("Which color?", &["Red", "Blue\n\n"], None),
            ("Which color?", &["Red", "Blue"], Some((3, "x"))),
            ("Which color?", &["Red", "Blue"], Some((1, ""))),
            ("Which color?", &["Red", "Blue"], Some((1, "x\n\n"))),
        ] {
            let found = ask(question, answers, opinion);
            assert_eq!(found, None, "{question:?} {answers:?} {opinion:?}");
        }
    }

    #[test]
    fn answers_that_are_the_same() {
        for (one, other) in [
            ("Red", "Red"),
            ("Red", "  RED"),
            ("Use the cache", "use the\u{a0}cache"),
            ("Pay", "P\u{430}y"),
            ("Red", "R\u{200b}ed"),
            ("Red | by @moss", "red"),
        ] {
            let ask = |answers: &str| format!("DECISION: Which?\n{answers}");
            for answers in [
                format!("- {one}\n- {other}"),
                format!("- {one}\n- Blue\n- {other}"),
                format!("- Blue\n- {one}\n- Green\n- {other}"),
            ] {
                is(&ask(&answers), Some(Found::Unreadable));
            }
        }
    }

    /// Two of them, wherever the other one is.
    #[test]
    fn a_second_header() {
        for other in [
            GOOD.to_owned(),
            "DECISION: x".to_owned(),
            "DECISION:".to_owned(),
            "```\nDECISION: x\n```".to_owned(),
            format!("```\n{GOOD}\n```"),
            format!("> {}", GOOD.replace('\n', "\n> ")),
            "> > DECISION: x".to_owned(),
            ">   DECISION: x".to_owned(),
            "> She wrote:\nDECISION: x".to_owned(),
            "One line\rDECISION: x".to_owned(),
            "One line\u{2028}DECISION: x".to_owned(),
        ] {
            is(&format!("{other}\n\n{GOOD}"), Some(Found::Unreadable));
            is(&format!("{GOOD}\n\n{other}"), Some(Found::Unreadable));
            is(&format!("{GOOD}\n{other}"), Some(Found::Unreadable));
        }
    }

    /// With a list of tasks in the same message neither of the two is read.
    #[test]
    fn both_kinds() {
        for message in [
            format!("{LIST}\n\n{GOOD}"),
            format!("{GOOD}\n\n{LIST}"),
            format!("{GOOD}\n{LIST}"),
            format!("```\nTASKS:\n```\n{GOOD}"),
            format!("> TASKS:\n> - x\n\n{GOOD}"),
            format!("```\nDECISION: x\n```\n{LIST}"),
            format!("> DECISION: x\n\n{LIST}"),
            format!("DECISION: we use CSV.\n\n{LIST}"),
        ] {
            is(&message, Some(Found::TwoKinds));
            assert_eq!(tasks::read(&message), None, "{message:?}");
        }
        // Words about it are no header, and nothing changes for tasks.
        let message = format!("The DECISION: is made.\n\n{LIST}");
        is(&message, None);
        assert_eq!(tasks::read(&message).map(|it| it.tasks.len()), Some(1));
    }

    /// Pieces of blocks in any order, against a second reading that is slow and
    /// as plain as the rules are.
    #[test]
    fn decisions_whatever_the_text_is() {
        const PIECES: [&str; 26] = [
            "DECISION:",
            "DECISION: a",
            "DECISION: Which?\n- a\n- b",
            "\nDECISION: Which?\n- a\n- b\ntake: 2 | because: c",
            "TASKS:",
            "\nTASKS:\n",
            "- ",
            "\n- a",
            "\n- b",
            "\n- A",
            "\n- \u{430}",
            " | by @moss",
            " | ",
            "\ntake: 1 | because: c",
            "\ntake: 3 | because: c",
            "take:",
            "\n",
            "\n",
            "\n",
            "\n```\n",
            "\n~~~~\n",
            "\n> ",
            "\r",
            " ",
            "\u{202e}",
            "\u{e9}",
        ];
        let mut state = 7u64;
        let mut below = |limit: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as usize % limit
        };
        let (mut blocks, mut bad, mut both, mut none) = (0, 0, 0, 0);
        for _ in 0..150_000 {
            let text: String = (0..below(12))
                .map(|_| PIECES[below(PIECES.len())])
                .collect();
            let found = read(&text);
            assert_eq!(found, slowly(&text), "{text:?}");
            // Of one message there is a question or tasks, and never both.
            assert!(found.is_none() || tasks::read(&text).is_none(), "{text:?}");
            match found {
                Some(Found::Block(_)) => blocks += 1,
                Some(Found::Unreadable) => bad += 1,
                Some(Found::TwoKinds) => both += 1,
                None => none += 1,
            }
        }
        for count in [blocks, bad, both, none] {
            assert!(count > 1_000, "{blocks} {bad} {both} {none}");
        }
    }

    /// What the rules say, one after the other.
    fn slowly(message: &str) -> Option<Found> {
        let lines: Vec<&str> = message.split('\n').collect();
        // Where code and quotes are.
        let mut fence: Option<(char, usize)> = None;
        let mut in_quote = false;
        let mut outside = Vec::new();
        for line in &lines {
            let bare = line.trim_start_matches(|it: char| it == '>' || it.is_whitespace());
            let mark = bare.chars().next().filter(|it| ['`', '~'].contains(it));
            let run = mark.map_or(0, |mark| bare.chars().take_while(|it| *it == mark).count());
            let rest = &bare[run..];
            let mut plain = fence.is_none();
            match (fence, mark) {
                (None, Some(mark)) if run >= 3 && (mark == '~' || !rest.contains('`')) => {
                    fence = Some((mark, run));
                    plain = false;
                }
                (Some((open, length)), Some(mark))
                    if mark == open && run >= length && rest.trim().is_empty() =>
                {
                    fence = None;
                }
                _ => {}
            }
            if line.trim_start().starts_with('>') {
                in_quote = true;
            } else if line.trim().is_empty() {
                in_quote = false;
            }
            outside.push(plain && !in_quote);
        }
        let shows = |is: &dyn Fn(&str) -> bool| {
            let ends = [
                '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
            ];
            let pieces = message.split(ends);
            let quoted = |it: &str| {
                let it = it.trim_start();
                it.starts_with('>')
                    && is(it.trim_start_matches(|it: char| it == '>' || it.is_whitespace()))
            };
            pieces.filter(|it| is(it) || quoted(it)).count()
        };
        let asks = |it: &str| it.starts_with("DECISION:");
        let lists = |it: &str| it == "TASKS:";
        let own = |is: &dyn Fn(&str) -> bool| {
            let all = lines.iter().zip(&outside);
            all.filter(|(line, outside)| **outside && is(line)).count()
        };
        if shows(&asks) == 0 || own(&asks) + own(&lists) == 0 {
            return None;
        }
        if shows(&lists) > 0 {
            return Some(Found::TwoKinds);
        }
        if shows(&asks) != 1 {
            return Some(Found::Unreadable);
        }
        let at = lines.iter().position(|it| asks(it)).expect("there is one");
        let mut rest: Vec<&str> = lines[at + 1..].to_vec();
        while rest.last().is_some_and(|it| it.trim().is_empty()) {
            rest.pop();
        }
        let ends_a_line = |it: &&str| it.contains(['\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}']);
        if rest.iter().any(ends_a_line) || ends_a_line(&lines[at]) {
            return Some(Found::Unreadable);
        }
        let mut block = Block {
            question: lines[at]["DECISION:".len()..].trim().to_owned(),
            answers: Vec::new(),
            opinion: None,
        };
        let last = rest.last().filter(|it| it.starts_with("take:")).copied();
        if last.is_some() {
            rest.pop();
        }
        for line in rest {
            let Some(line) = line.strip_prefix("- ") else {
                return Some(Found::Unreadable);
            };
            let parts: Vec<_> = line.split('|').map(str::trim).collect();
            let by = match parts[..] {
                [_] => None,
                [_, by] if by.starts_with("by @") && by.len() > 4 && !by[4..].contains(' ') => {
                    Some(by[4..].to_owned())
                }
                _ => return Some(Found::Unreadable),
            };
            block.answers.push(Answer {
                text: parts[0].to_owned(),
                by,
            });
        }
        if let Some(last) = last {
            let parts: Vec<_> = last["take:".len()..]
                .splitn(2, '|')
                .map(str::trim)
                .collect();
            let take = (1..=4).find(|at| parts[0] == at.to_string());
            let why = parts.get(1).and_then(|it| it.strip_prefix("because:"));
            match (take, why.map(str::trim)) {
                (Some(take), Some(why)) if !key(why).is_empty() && take <= block.answers.len() => {
                    block.opinion = Some(Opinion {
                        take,
                        why: why.to_owned(),
                    });
                }
                _ => return Some(Found::Unreadable),
            }
        }
        let mut said: Vec<_> = block.answers.iter().map(|it| key(&it.text)).collect();
        let many = said.len();
        let empty = said.iter().any(String::is_empty) || key(&block.question).is_empty();
        said.sort();
        said.dedup();
        if empty || said.len() != many || !(2..=4).contains(&many) {
            return Some(Found::Unreadable);
        }
        Some(Found::Block(block))
    }
}
