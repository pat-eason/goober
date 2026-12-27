use super::super::testing::{Chance, seed, slow_save as slow};
use super::*;

/// The lines after a save, for texts whose lines are named by letters. `U` is a
/// line of version 9, which is the save.
fn saved(old: &str, written: &[u32], new: &str) -> Vec<u32> {
    Lines(written.to_vec()).after_save(old, new, 9).0
}

#[test]
fn a_text_is_its_lines() {
    for (text, many) in [
        ("", 0),
        ("\n", 1),
        ("a", 1),
        ("a\n", 1),
        ("a\nb", 2),
        ("a\n\n", 2),
        ("\n\n\n", 3),
        // None of these ends a line.
        ("a\rb\u{85}c\u{2028}d\u{2029}e\u{b}f\u{c}g", 1),
    ] {
        assert_eq!(lines(text).count(), many, "{text:?}");
        assert_eq!(lines(text).collect::<String>(), text);
        assert_eq!(Lines::all_of(text, 3).0, vec![3; many]);
    }
}

#[test]
fn runs_are_the_lines() {
    let run = |from_line, lines, written_in| Run {
        from_line,
        lines,
        written_in,
    };
    let lines = Lines(vec![1, 1, 4, 1, 2, 2, 2]);
    let runs = vec![run(1, 2, 1), run(3, 1, 4), run(4, 1, 1), run(5, 3, 2)];
    assert_eq!(lines.runs(), runs);
    assert_eq!(Lines::from_runs(&runs), lines);
    assert_eq!(Lines(Vec::new()).runs(), []);
}

#[test]
fn what_the_user_left_alone_stays_with_its_writer() {
    // Nothing is different.
    assert_eq!(saved("a\nb\n", &[1, 2], "a\nb\n"), [1, 2]);
    assert_eq!(
        saved("\n\na\na\n", &[1, 2, 3, 4], "\n\na\na\n"),
        [1, 2, 3, 4]
    );
    // A word in one line, one more, and one less.
    assert_eq!(saved("a\nb\nc\n", &[1, 2, 3], "a\nB\nc\n"), [1, 9, 3]);
    assert_eq!(saved("a\nb\n", &[1, 2], "a\nx\nb\n"), [1, 9, 2]);
    assert_eq!(saved("a\nb\nc\n", &[1, 2, 3], "a\nc\n"), [1, 3]);
    // A line that is split, and two that are joined.
    assert_eq!(saved("a\nb b\n", &[1, 2], "a\nb\n b\n"), [1, 9, 9]);
    assert_eq!(saved("a\nb\nc\n", &[1, 2, 3], "a\nb c\n"), [1, 9]);
    // All of it.
    assert_eq!(saved("a\nb\n", &[1, 2], ""), [0u32; 0]);
    assert_eq!(saved("", &[], "a\nb\n"), [9, 9]);
}

#[test]
fn what_nobody_can_be_sure_of_is_the_users() {
    // Which of them is the new one?
    assert_eq!(saved("a\nx\n", &[1, 2], "a\na\nx\n"), [9, 9, 2]);
    // The blank lines beside a change. Those further off are where they were.
    let old = "a\n\nb\n\nc\n\nd\n";
    let new = "a\n\nb\n\nC\n\nd\n";
    assert_eq!(saved(old, &[1; 7], new), [1, 1, 1, 9, 9, 9, 1]);
    // Of a line that moved nobody can say what moved and what stayed. It is only
    // ever a line that somebody else wrote and that the user gets.
    assert_eq!(saved("a\nb\nc\n", &[1, 2, 3], "c\na\nb\n"), [9, 1, 2]);
}

/// The review's example, with the user's save in place of the agent's edit: a
/// copy of the user's lines stands above them, and the user changes something
/// else. No line gets another writer.
#[test]
fn a_copy_above_takes_nothing_away() {
    let old = "Never push.\nAsk Pat first.\nfrom the agent\nNever push.\nAsk Pat first.\nend\n";
    let written = [2, 2, 2, 1, 1, 2];
    let new = format!("{old}one more\n");
    assert_eq!(saved(old, &written, &new), [2, 2, 2, 1, 1, 2, 9]);
    // Once the user has touched something there, all of them are the user's.
    let new = old.replace("from the agent\n", "");
    assert_eq!(saved(old, &written, &new), [9, 9, 9, 9, 2]);
}

/// The last line gets or loses its line break with what comes after it.
#[test]
fn the_last_line_break_changes_no_writer() {
    assert_eq!(saved("a\nb", &[1, 2], "a\nb\n"), [1, 2]);
    assert_eq!(saved("a\nb\n", &[1, 2], "a\nb"), [1, 2]);
    assert_eq!(saved("a\nb", &[1, 2], "a\nb\nc"), [1, 2, 9]);
    assert_eq!(saved("a", &[1], "a\n\n"), [1, 9]);
}

#[test]
fn a_save_is_what_the_slow_rule_says() {
    const WORDS: [&str; 9] = ["", "", "a", "b", "c", "d", "- [ ] x", "```", "e\u{301}"];
    let seed = seed("a_save_is_what_the_slow_rule_says");
    let mut chance = Chance(seed);
    let mut stayed = 0;
    for round in 0..4_000 {
        let line = |chance: &mut Chance| match chance.one_in(2) {
            true => format!("{}\n", chance.of(&WORDS)),
            false => format!("line {}\n", chance.below(40)),
        };
        let old: Vec<String> = (0..chance.below(14)).map(|_| line(&mut chance)).collect();
        let mut new = old.clone();
        for _ in 0..chance.below(4) {
            let at = chance.below(new.len() + 1);
            match chance.below(3) {
                0 => new.insert(at, line(&mut chance)),
                1 if at < new.len() => drop(new.remove(at)),
                _ if at < new.len() => {
                    let moved = new.remove(at);
                    new.insert(chance.below(new.len() + 1), moved);
                }
                _ => {}
            }
        }
        let (mut old, mut new) = (old.concat(), new.concat());
        for text in [&mut old, &mut new] {
            if chance.one_in(3) {
                text.pop();
            }
        }
        let written: Vec<u32> = lines(&old).map(|_| 1 + chance.below(5) as u32).collect();
        let fast = Lines(written.clone()).after_save(&old, &new, 9).0;
        assert_eq!(
            fast,
            slow(&old, &written, &new, 9),
            "GOOBER_TEST_SEED={seed}, round {round}: {written:?} {old:?} to {new:?}"
        );
        stayed += fast.iter().filter(|it| **it != 9).count();
    }
    assert!(stayed > 4_000, "{stayed} lines stayed, which proves little");
}

/// A document with as many lines as there can be, all in the other order.
#[test]
fn a_long_text_with_nothing_in_its_place() {
    let old: String = (0..4_000).map(|it| format!("{it}\n")).collect();
    let new: String = (0..4_000).rev().map(|it| format!("{it}\n")).collect();
    let saved = saved(&old, &[1; 4_000], &new);
    assert_eq!(saved.iter().filter(|it| **it == 1).count(), 1);
}
