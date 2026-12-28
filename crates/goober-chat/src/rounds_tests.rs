use super::*;
use crate::tools::ReadFile;

const FILE: &str = r#"{"path":"beans.md"}"#;

fn read(path: &str) -> Arguments {
    Arguments::ReadFile(ReadFile {
        repository: None,
        path: path.to_owned(),
        from_line: None,
        lines: None,
    })
}

fn gathering(strict: bool) -> Gathering {
    Gathering::new(Some(ToolSet::files()), strict)
}

/// What came of a stream with these calls: id, name and arguments.
fn end(mut gathering: Gathering, calls: &[(&str, &str, &str)], reason: StopReason) -> Vec<Chunk> {
    for (id, name, arguments) in calls {
        let begun = gathering.call(name).and_then(|at| {
            gathering.id(at, id)?;
            gathering.arguments(at, arguments)
        });
        if let Err(refused) = begun {
            return vec![refused.into()];
        }
    }
    gathering.complete_all();
    gathering.end(reason)
}

fn asked(chunks: Vec<Chunk>) -> Asked {
    match <[Chunk; 2]>::try_from(chunks) {
        Ok([Chunk::Asks(asked), Chunk::Done(StopReason::ToolUse)]) => asked,
        other => panic!("it asks: {other:?}"),
    }
}

fn ids(asked: &Asked) -> Vec<&str> {
    calls(&asked.steps).map(|call| call.id.as_str()).collect()
}

const BAD: [Chunk; 1] = [Chunk::Error(ProviderError::BadResponse)];

/// A model that got something wrong hears about it and can try again. Only what
/// makes sense is handed on, and at most so many at once.
#[test]
fn calls_that_are_not_done_have_an_answer() {
    let calls = [
        ("a", "read_file", FILE),
        ("b", "read_file", r#"{"path":"#),
        ("c", "read_file", r#"{"path":"x","command":"rm -rf"}"#),
        ("d", "list_files", ""),
        ("e", "read_file", r#"{"path":"3"}"#),
        ("f", "read_file", r#"{"path":"4"}"#),
        ("g", "read_file", r#"{"path":"5"}"#),
    ];
    let asked = asked(end(gathering(true), &calls, StopReason::ToolUse));
    let wanted: Vec<_> = asked.calls().cloned().collect();
    assert_eq!(wanted.len(), CALLS_PER_ROUND);
    assert_eq!(wanted[0], read("beans.md"));
    assert_eq!(wanted[3], read("4"));

    // One answer is missing, and one is empty.
    let answers = ["The beans.", "", "Three."].map(Answer::new);
    let round = asked.answered(answers.into());
    let told: Vec<_> = round.calls().map(|(_, it)| it.text.as_str()).collect();
    assert_eq!(
        told,
        [
            "The beans.",
            DOES_NOT_FIT,
            DOES_NOT_FIT,
            NOTHING,
            "Three.",
            NOT_DONE,
            TOO_MANY
        ]
    );
    let failed: Vec<_> = round.calls().map(|(_, it)| it.failed).collect();
    assert_eq!(failed, [false, true, true, false, false, true, true]);
    // What did not fit is not said again, to nobody.
    let back: Vec<_> = round.calls().map(|(it, _)| it.arguments()).collect();
    assert_eq!(back[1], json!({}));
    assert_eq!(back[2], json!({}));
    assert_eq!(back[4], json!({"path": "3"}));
    // Only what a tool brought counts for how much a reply may read.
    let brought = "The beans.".len() + NOTHING.len() + "Three.".len() + NOT_DONE.len();
    assert_eq!(round.text(), brought + 2 * 7);
    assert!(round.answers() <= round.text() as u64 + Round::MOST_OF_OURS);
}

/// When a request is too long, what was read goes first, the last of it before
/// the rest. What the agent wrote is never left out: it would write it again.
#[test]
fn a_round_that_wrote_stays() {
    const WRITE: (&str, &str) = ("create_document", r#"{"title":"Beans","text":"Rows."}"#);
    let round = |calls: &[(&str, &str)], answers: &[&str]| {
        let asked = Asked::scripted("Let me see.", calls).expect("calls");
        asked.answered(answers.iter().copied().map(Answer::new).collect())
    };
    let file = ("read_file", FILE);
    let first = round(&[file], &["one"]);
    let both = round(&[file, WRITE], &["two", "applied"]);
    let wrote = round(&[WRITE], &["applied again"]);
    let last = round(&[file], &["three"]);
    let all = [&first, &both, &wrote, &last];
    let request = crate::context::Render::default().request("a-model");
    let request = all
        .iter()
        .fold(request, |it, round| it.after((*round).clone()));
    let said = |request: &ProviderRequest| -> Vec<Vec<String>> {
        let answers = |round: &Round| round.calls().map(|(_, it)| it.text.clone()).collect();
        request.rounds.iter().map(answers).collect()
    };

    assert!(request.has_written());
    let shorter = request.clone().without_the_last_read().expect("a file");
    assert_eq!(shorter.rounds, [first.clone(), both.clone(), wrote.clone()]);
    let shorter = shorter.without_the_last_read().expect("another");
    let kept = vec![GONE.to_owned(), "applied".to_owned()];
    let written = vec!["applied again".to_owned()];
    assert_eq!(
        said(&shorter),
        [vec!["one".to_owned()], kept.clone(), written.clone()]
    );
    // Each call still has its answer, and the model its own words.
    assert!(shorter.rounds[1].steps == both.steps);
    let shorter = shorter.without_the_last_read().expect("the first");
    assert_eq!(said(&shorter), [kept, written]);
    assert!(shorter.clone().without_the_last_read().is_none());
    assert_eq!(request.without_all_read().rounds, shorter.rounds);

    // One that was refused is no different: the agent has to know that too.
    let refused = Asked::scripted("", &[("edit_document", r#"{"id":7}"#)]).expect("a call");
    assert!(refused.answered(Vec::new()).without_read().is_some());
    assert!(first.without_read().is_none());
}

#[test]
fn nothing_but_the_offered_tools() {
    for strict in [true, false] {
        for name in ["", "bash", "Read_File", "read_file\n", "web_search"] {
            let all = [("a", "read_file", FILE), ("b", name, FILE)];
            let chunks = end(gathering(strict), &all, StopReason::ToolUse);
            assert_eq!(chunks, BAD, "{name:?}");
        }
        let long = format!(r#"{{"path":"{}"}}"#, "a".repeat(2 * 1024));
        let chunks = end(
            gathering(strict),
            &[("a", "read_file", &long)],
            StopReason::ToolUse,
        );
        assert_eq!(chunks, BAD, "too long");
        let many = vec![("", "read_file", FILE); MOST_CALLS + 1];
        let chunks = end(gathering(strict), &many, StopReason::ToolUse);
        assert_eq!(chunks, BAD, "too many");
    }
    // One that is not complete.
    let mut half = gathering(true);
    let at = half.call("read_file").expect("offered");
    half.arguments(at, r#"{"path":"a"}"#).expect("short");
    assert_eq!(half.end(StopReason::ToolUse), BAD);
}

/// What an id is good for is up to whoever made it. So it goes back as it was,
/// or not at all.
#[test]
fn ids_are_taken_or_made_up() {
    let long = "x".repeat(LONGEST_ID);
    for id in ["toolu_01", "call_1__thought__Ab+/=", "0", &long] {
        for strict in [true, false] {
            let calls = [(id, "read_file", FILE)];
            let asked = asked(end(gathering(strict), &calls, StopReason::ToolUse));
            assert_eq!(ids(&asked), [id]);
        }
    }
    let too_long = "x".repeat(LONGEST_ID + 1);
    for id in ["", "a b", "a\nb", "\u{7f}", "\u{e9}", &too_long] {
        let calls = [(id, "read_file", FILE)];
        let chunks = end(gathering(true), &calls, StopReason::ToolUse);
        assert_eq!(chunks, BAD, "a company has better ones");
        let asked = asked(end(gathering(false), &calls, StopReason::ToolUse));
        assert_eq!(ids(&asked), ["goober001"]);
    }
    let twice = [("a", "read_file", FILE), ("a", "read_file", FILE)];
    let chunks = end(gathering(true), &twice, StopReason::ToolUse);
    assert_eq!(chunks, BAD);
    let asked_twice = asked(end(gathering(false), &twice, StopReason::ToolUse));
    assert_eq!(ids(&asked_twice), ["a", "goober001"]);

    // A later round can't have one of an earlier round, whoever it is from.
    for strict in [true, false] {
        let mut later = gathering(strict);
        later.taken = ["a", "goober001"].map(str::to_owned).into();
        let asked = asked(end(later, &twice[..1], StopReason::ToolUse));
        assert_eq!(ids(&asked), ["goober002"]);
    }
}

/// The reason and what is there can disagree. What is there counts, unless the
/// answer was cut off.
#[test]
fn the_end_goes_by_what_is_there() {
    use StopReason::*;
    let calls = [("a", "read_file", FILE)];
    for reason in [EndTurn, ToolUse, Other] {
        let asked = asked(end(gathering(true), &calls, reason));
        assert_eq!(asked.calls().count(), 1, "{reason:?}");
    }
    for reason in [MaxTokens, ContextWindow, Refusal] {
        let chunks = end(gathering(true), &calls, reason);
        assert_eq!(chunks, [Chunk::Done(reason)]);
    }
    let without = |text: &str, set, reason| {
        let mut gathering = Gathering::new(set, true);
        gathering.text(text).expect("short");
        gathering.end(reason)
    };
    let files = Some(ToolSet::files());
    for set in [None, files] {
        assert_eq!(without("Hi.", set, EndTurn), [Chunk::Done(EndTurn)]);
        assert_eq!(without("", set, EndTurn), [Chunk::Done(EndTurn)]);
        assert_eq!(without("Hi.", set, ToolUse), [Chunk::Done(EndTurn)]);
        assert_eq!(without(" \n", set, ToolUse), [Chunk::Done(Other)]);
    }
    // Nobody offered it anything, or not any more. An answer is an answer.
    for (text, last) in [
        ("Hi.", Chunk::Done(EndTurn)),
        (" ", Chunk::Error(ProviderError::BadResponse)),
        ("", Chunk::Error(ProviderError::BadResponse)),
    ] {
        let mut gathering = Gathering::new(None, true);
        gathering.text(text).expect("short");
        let at = gathering.call("read_file").expect("it is left out");
        gathering.id(at, "a").expect("short");
        gathering.arguments(at, FILE).expect("short");
        gathering.complete(at);
        assert_eq!(gathering.end(ToolUse), [last], "{text:?}");
    }
}

/// What goes back has the order in which it came. Pieces that a provider would
/// refuse are left out.
#[test]
fn steps_keep_their_order() {
    let mut it = gathering(true);
    it.signed("Beans", "").expect("short");
    it.signed(" or peas?", "").expect("short");
    it.signed("", "c2lnbmVk").expect("short");
    it.close();
    it.hidden("aGlkZGVu").expect("short");
    it.close();
    it.signed("", "bm8gdGV4dA==").expect("short");
    it.close();
    it.signed("without a signature", "").expect("short");
    it.close();
    it.text("\n").expect("short");
    it.close();
    it.text("Let me ").expect("short");
    it.text("look.").expect("short");
    let at = it.call("read_file").expect("offered");
    it.id(at, "a").expect("short");
    it.arguments(at, FILE).expect("short");
    it.complete(at);
    it.text("And then?").expect("short");
    let asked = asked(it.end(StopReason::ToolUse));
    let signed = |text: &str, signature: &str| {
        Step::Thinking(Thinking::Signed {
            text: text.to_owned(),
            signature: signature.to_owned(),
        })
    };
    let expected = [
        signed("Beans or peas?", "c2lnbmVk"),
        Step::Thinking(Thinking::Hidden("aGlkZGVu".to_owned())),
        signed("", "bm8gdGV4dA=="),
        Step::Text("Let me look.".to_owned(), None),
        Step::Call(Call {
            id: "a".to_owned(),
            tool: Tool::ReadFile,
            asks: Ok(read("beans.md")),
        }),
        Step::Text("And then?".to_owned(), None),
    ];
    assert!(asked.steps == expected);
}

/// Nobody can fill the memory with an answer that never ends.
#[test]
fn only_so_much_is_kept() {
    let piece = "x".repeat(MOST_KEPT / 4);
    let four = |add: &dyn Fn(&mut Gathering) -> Result<(), Refused>| {
        let mut gathering = gathering(false);
        for _ in 0..4 {
            assert_eq!(add(&mut gathering), Ok(()));
        }
        add(&mut gathering)
    };
    assert_eq!(four(&|it| it.text(&piece)), Err(Refused));
    assert_eq!(four(&|it| it.signed(&piece, "")), Err(Refused));
    assert_eq!(four(&|it| it.signed("", &piece)), Err(Refused));
    assert_eq!(four(&|it| it.hidden(&piece)), Err(Refused));
    assert_eq!(four(&|it| it.named("x", &piece[1..])), Err(Refused));
    assert_eq!(four(&|it| it.named(&piece[1..], "x")), Err(Refused));
    assert_eq!(four(&|it| it.plain(&piece)), Err(Refused));
    assert_eq!(four(&|it| it.id(0, &piece)), Err(Refused));
    // Without tools nothing is kept at all, so there is nothing to limit.
    let mut plain = Gathering::new(None, true);
    for _ in 0..8 {
        assert_eq!(plain.text(&piece), Ok(()));
        assert_eq!(plain.signed(&piece, ""), Ok(()));
        assert_eq!(plain.hidden(&piece), Ok(()));
        assert_eq!(plain.named("x", &piece), Ok(()));
        assert_eq!(plain.plain(&piece), Ok(()));
    }
    assert_eq!(plain.kept, 0);
    assert!(plain.steps.is_empty());
}

/// What the user has in their files, and what a model thought, is in no log.
#[test]
fn nothing_in_here_can_be_printed() {
    let mut it = gathering(false);
    it.plain("canary").expect("short");
    it.text("canary").expect("short");
    let at = it.call("read_file").expect("offered");
    it.id(at, "canary").expect("short");
    let path = r#"{"path":"canary"}"#;
    it.arguments(at, path).expect("short");
    it.complete(at);
    let chunks = it.end(StopReason::ToolUse);
    assert_eq!(
        format!("{chunks:?}"),
        "[Asks(Asked(1 calls)), Done(ToolUse)]"
    );
    let answer = Answer::new("canary");
    assert_eq!(format!("{answer:?}"), "Answer(6 bytes)");
    let round = asked(chunks).answered(vec![answer]);
    assert_eq!(format!("{round:?}"), "Round(1 calls)");
}
