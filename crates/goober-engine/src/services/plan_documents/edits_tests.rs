use super::*;

fn replacing(old: &str, new: &str) -> PlanDocumentEdit {
    replace(old.to_owned(), new.to_owned())
}

fn adding(text: &str) -> PlanDocumentEdit {
    append(text.to_owned())
}

/// What a text becomes, with the version of each line. All of it was written in
/// version 1, and this is version 2.
fn edited(text: &str, edits: Vec<PlanDocumentEdit>) -> Result<(String, Vec<u32>), String> {
    let shown = Shown::to_others(text);
    let written = Lines::all_of(text, 1);
    let edits = Edits::by_others(edits).map_err(|err| err.code().to_owned())?;
    let applied = edits.apply(text, &written, &shown, 2);
    let applied = applied.map_err(|err| err.code().to_owned())?;
    assert_eq!(applied.lines.0.len(), lines(&applied.text).count());
    for (line, version) in applied.lines.0.iter().enumerate() {
        assert!(*version == 1 || *version == 2, "line {line}");
    }
    let stay = applied.lines.0.iter().filter(|it| **it == 1).count();
    let is = lines(text).count();
    assert_eq!(
        stay + applied.touched.len(),
        is,
        "each line stays or is touched"
    );
    Ok((applied.text, applied.lines.0))
}

fn code(text: &str, edits: Vec<PlanDocumentEdit>) -> String {
    edited(text, edits).expect_err("is refused")
}

#[test]
fn an_edit_touches_each_line_that_it_is_in() {
    const TEXT: &str = "one\ntwo\nthree\nfour\n";
    for (old, new, text, written) in [
        // In the middle of a line, and all of it.
        ("w", "W", "one\ntWo\nthree\nfour\n", vec![1, 2, 1, 1]),
        ("two", "2", "one\n2\nthree\nfour\n", vec![1, 2, 1, 1]),
        ("two\n", "2\n", "one\n2\nthree\nfour\n", vec![1, 2, 1, 1]),
        // From the end of one into the next.
        ("e\nt", "e\nT", "one\nTwo\nthree\nfour\n", vec![2, 2, 1, 1]),
        // One line becomes three, and two become one.
        (
            "two",
            "2\n\n2b",
            "one\n2\n\n2b\nthree\nfour\n",
            vec![1, 2, 2, 2, 1, 1],
        ),
        ("two\nthree", "2 3", "one\n2 3\nfour\n", vec![1, 2, 1]),
        // A line goes away, and nothing else is touched.
        ("two\n", "", "one\nthree\nfour\n", vec![1, 1, 1]),
        ("two", "", "one\n\nthree\nfour\n", vec![1, 2, 1, 1]),
        // Without its line break it runs into the next one.
        ("two\n", "2 ", "one\n2 three\nfour\n", vec![1, 2, 1]),
        ("wo\n", "", "one\ntthree\nfour\n", vec![1, 2, 1]),
        // The end of the text.
        ("four\n", "4", "one\ntwo\nthree\n4", vec![1, 1, 1, 2]),
        ("four\n", "", "one\ntwo\nthree\n", vec![1, 1, 1]),
        (TEXT, "", "", vec![]),
        (TEXT, "x", "x", vec![2]),
    ] {
        let done = edited(TEXT, vec![replacing(old, new)]);
        assert_eq!(done, Ok((text.to_owned(), written)), "{old:?} to {new:?}");
    }
}

#[test]
fn what_is_added_begins_on_a_line_of_its_own() {
    for (text, more, whole, written) in [
        ("a\n", "b", "a\nb", vec![1, 2]),
        ("a", "b\n", "a\nb\n", vec![1, 2]),
        ("", "b", "b", vec![2]),
        ("a\n\n", "\n", "a\n\n\n", vec![1, 1, 2]),
        ("a", "\n", "a\n\n", vec![1, 2]),
    ] {
        let done = edited(text, vec![adding(more)]);
        assert_eq!(
            done,
            Ok((whole.to_owned(), written)),
            "{text:?} and {more:?}"
        );
    }
    // Two of them, in order, and with a change before them.
    let edits = vec![adding("b"), replacing("a", "A"), adding("c")];
    let done = edited("a", edits);
    assert_eq!(done, Ok(("A\nb\nc".to_owned(), vec![2, 2, 2])));
}

#[test]
fn edits_are_all_found_in_the_text_before() {
    // The second one would find what the first one wrote.
    let edits = vec![replacing("a", "b"), replacing("b", "c")];
    assert_eq!(
        edited("a\nb\n", edits),
        Ok(("b\nc\n".to_owned(), vec![2, 2]))
    );
    // In one line, in the wrong order, and side by side.
    let edits = vec![replacing("cd", "2"), replacing("ab", "1")];
    assert_eq!(edited("abcd\n", edits), Ok(("12\n".to_owned(), vec![2])));
    // The first one runs into the line of the second.
    let edits = vec![replacing("a\n", "a"), replacing("b", "B")];
    let done = edited("a\nb\nc\n", edits);
    assert_eq!(done, Ok(("aB\nc\n".to_owned(), vec![2, 1])));
}

#[test]
fn a_passage_is_there_once() {
    assert_eq!(code("a b\n", vec![replacing("c", "d")]), "no_match");
    assert_eq!(code("a a\n", vec![replacing("a", "d")]), "several_matches");
    // Also when they share letters.
    assert_eq!(code("aaa\n", vec![replacing("aa", "d")]), "several_matches");
    let many = "a\n".repeat(400);
    assert_eq!(code(&many, vec![replacing("a", "d")]), "several_matches");
    // One that is there and one that is not: neither happens.
    let edits = vec![replacing("a", "A"), replacing("c", "C")];
    assert_eq!(code("a b\n", edits), "no_match");
    for (one, other) in [("ab", "bc"), ("abc", "b"), ("abc", "abc")] {
        let edits = vec![replacing(one, "1"), replacing(other, "2")];
        assert_eq!(
            code("abc\n", edits),
            "overlapping_edits",
            "{one} and {other}"
        );
    }
    // What says how often it is there says so in a sentence.
    let edits = Edits::by_others(vec![replacing("a", "b")]).expect("fine");
    let text = "a a a\n";
    let done = edits.apply(text, &Lines::all_of(text, 1), &Shown::to_others(text), 2);
    let says = done.err().expect("is refused").to_string();
    assert!(says.contains("3 times"), "{says}");
}

#[test]
fn a_call_has_an_end() {
    assert_eq!(code("a", vec![]), "no_edits");
    assert_eq!(code("a", vec![replacing("", "x")]), "edit_empty");
    assert_eq!(code("a", vec![adding("")]), "edit_empty");
    let many = |many: usize| (0..many).map(|_| adding("x")).collect::<Vec<_>>();
    assert_eq!(code("a", many(Limits::EDITS + 1)), "too_many_edits");
    assert!(edited("a", many(Limits::EDITS)).is_ok());
    let half = "x".repeat(Limits::EDITS_BYTES / 2);
    let most = vec![adding(&half), adding(&half)];
    assert!(edited("a", most.clone()).is_ok());
    let more = [most, vec![adding("x")]].concat();
    assert_eq!(code("a", more), "edits_too_long");
    // It is as long as what is stored of it.
    let hides = vec![adding(&"\0".repeat(Limits::EDITS_BYTES / 2))];
    let refused = Edits::by_others(hides).expect_err("gets longer");
    assert_eq!(refused.code(), "edits_too_long");
}

/// Whoever isn't the user finds a passage as they read it, and can't change what
/// they don't see.
#[test]
fn a_line_with_something_hidden_is_fixed() {
    let key = ["gh", "p_", &"0123456789".repeat(4)].concat();
    for hidden in ["a\u{202e}b", "tag \u{e0041}", &key, "nul \0"] {
        let text = format!("one\n{hidden}\nthree\n");
        let shown = Shown::to_others(&text);
        assert_eq!(shown.fixed_lines(), [2]);
        let line = lines(shown.text()).nth(1).expect("a line").trim_end();
        assert_ne!(line, hidden);
        // As they see it, with a line around it, and joined to it.
        for (old, new) in [(line, "x"), (line, line), ("one\n", "one"), ("\nthree", "")] {
            assert_eq!(
                code(&text, vec![replacing(old, new)]),
                "passage_fixed",
                "{old:?}"
            );
        }
        // As it is nobody finds it, so nobody finds out by trying.
        if hidden == key {
            assert_eq!(code(&text, vec![replacing(&hidden[..12], "x")]), "no_match");
        }
        // Around it everything can change.
        let edits = vec![
            replacing("one", "1"),
            replacing("three\n", "3"),
            adding("4"),
        ];
        let done = edited(&text, edits).expect("fine");
        assert_eq!(done, (format!("1\n{hidden}\n3\n4"), vec![2, 1, 2, 2]));
        // The user can change it.
        let edits = Edits::by_the_user(vec![replacing(hidden, "x")]).expect("fine");
        let of_the_user = Shown::to_the_user(&text);
        let done = edits.apply(&text, &Lines::all_of(&text, 1), &of_the_user, 2);
        assert_eq!(done.expect("fine").text, "one\nx\nthree\n");
    }
}

/// What is written is stored in the form in which it is read, so what somebody
/// repeats of it is found.
#[test]
fn what_others_write_is_written_out() {
    let edits = vec![replacing("b", "x\r\ny\u{200b}"), adding("z\rnul\0")];
    let done = edited("a\nb\nc\n", edits).expect("fine");
    assert_eq!(done.0, "a\nx\ny<U+200B>\nc\nz\nnul<U+0000>");
    let shown = Shown::to_others(&done.0);
    assert_eq!(shown.fixed_lines(), [] as [u32; 0]);
    let again = edited(&done.0, vec![replacing("y<U+200B>\nc", "y")]).expect("is found");
    assert_eq!(again.0, "a\nx\ny\nz\nnul<U+0000>");
    // It can be repeated as the character too.
    let again = edited(&done.0, vec![replacing("y\u{200b}\r\nc", "y")]).expect("is found");
    assert_eq!(again.0, "a\nx\ny\nz\nnul<U+0000>");
}

#[test]
fn a_key_is_never_put_together() {
    let (first, second) = (["gh", "p_01234"].concat(), "56789".repeat(8));
    let text = format!("key {first}-\n");
    // Neither half is one.
    let done = edited(&text, vec![replacing("-", &second)]).expect("fine");
    assert_eq!(done.0, format!("key {}\n", super::super::keys::LEFT_OUT));
    let edits = Edits::by_others(vec![adding(&[&first[..], &second[..]].concat())]);
    assert!(edits.expect("fine").keys_left_out);
    // Of a private key nothing is stored.
    let body = "MIIB0123456789abcdefghij+/".repeat(3);
    let key = format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n");
    assert_eq!(code("a", vec![adding(&key)]), "private_key");
    assert_eq!(code("a", vec![replacing("a", &key)]), "private_key");
}

#[test]
fn edits_are_stored_as_they_are() {
    let edits = vec![replacing("a\n\"", ""), adding("\u{1f600}\n")];
    let edits = Edits::by_others(edits).expect("fine");
    let stored = edits.to_stored().expect("is written");
    let again = Edits::from_stored(&stored).expect("is read");
    assert_eq!(again.all, edits.all);
    assert!(Edits::from_stored("{}").is_err());
}
