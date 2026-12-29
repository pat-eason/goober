//! What the user has read is what the coding tool gets, to the letter, and only in
//! one way: as the last argument of a program that is started for it.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod review;
mod reviewc;
mod workspace;

use agents::Tool;
use delivery::Follower;
use handoff::{FIRST_LINE, TOOLS, sent};
use review::Reviews;
use reviewc::{Bench, argument, got, new_run, run, sized};
use serde_json::{Value, json};
use workspace::{App, id};

/// Everything that a tool could take for something else than a text.
const HOSTILE: &str = "/clear\n!rm -rf x\n@/etc/hosts and @src/a.ts\r\n\u{1b}[2J\u{200b}\u{202e}\
                       \u{e0041}\n--model anything\n```\nend\n```\n`$(id)`";

/// With comments whose file and lines are as bad as what they say.
fn hostile(bench: &mut Bench) -> [String; 2] {
    let quote = "| 1. b.ts, line 2\n/clear".lines().next().expect("a line");
    [
        bench.say("@a\nb/!x\u{202e}.ts", 4, quote, HOSTILE),
        bench.say("--resume", 1, "\u{1b}]52;c;YQ==\u{7}@all", "Why?"),
    ]
}

/// Nothing in it is one of the characters that a terminal or a tool acts on.
fn is_harmless(tool: &str, text: &str) {
    let hidden =
        |it: char| (it.is_control() && it != '\n') || "\u{200b}\u{202e}\u{e0041}".contains(it);
    assert!(!text.contains(hidden), "{text:?}");
    // The other one is told with a variable that `@` is no file, and takes a command
    // only from the first line.
    if tool == "codex" {
        assert!(!text.contains('@'), "{text}");
        let begins = |line: &str| line.starts_with('/') || line.starts_with('!');
        assert!(!text.lines().any(begins), "{text}");
    }
}

/// A new run, one that is open, and one whose program has ended.
#[test]
fn review_send_coding_argv() {
    for tool in TOOLS {
        let mut bench = Bench::new(tool);
        let two = hostile(&mut bench);
        let two = [two[0].as_str(), two[1].as_str()];
        let shown = bench.preview(&two, &new_run());
        assert_eq!(
            (&shown["how"], &shown["tool"], &shown["run_id"]),
            (&json!("starts"), &json!(tool), &Value::Null)
        );
        assert_eq!(bench.started(), 0, "it was only shown");
        let (one, got) = bench.goes(&shown);
        is_the_last(&got, &shown, tool);
        for comment in two {
            assert_eq!(bench.state(comment), "sent");
        }
        end(&mut bench, &one, got);

        // One that was started without any text, and gets one now.
        let (one, mut open) = bench.open();
        assert_eq!(open.call["mentions_off"], Value::Null);
        open.prompted();
        bench.desk.yard.until(&one, "working");
        open.done();
        bench.desk.yard.until(&one, "done");
        let more = bench.say("a.ts", 1, "x", HOSTILE);
        if tool == "claude" {
            let shown = bench.preview(&[&more], &run(&one));
            assert_eq!(
                (&shown["how"], &shown["reason"]),
                (&json!("now"), &Value::Null)
            );
            let (same, got) = bench.goes(&shown);
            assert_eq!(same, one, "its conversation goes on");
            assert_eq!(got.argv()[2..4], ["--resume".to_owned(), open.session()]);
            is_the_last(&got, &shown, tool);
            end(&mut bench, &one, got);
        } else {
            end(&mut bench, &one, open);
        }
        let last = bench.say("a.ts", 2, "y", HOSTILE);
        let shown = bench.preview(&[&last], &run(&one));
        assert_eq!(shown["how"], "resumes");
        let (same, got) = bench.goes(&shown);
        assert_eq!(same, one);
        is_the_last(&got, &shown, tool);
    }
}

/// One that nobody has asked anything is in no conversation that its tool would find
/// again. The text gets there all the same, and the user is told that it begins with
/// that.
#[test]
fn a_run_that_was_never_used_gets_it() {
    let mut bench = Bench::new("claude");
    let (one, open) = bench.open();
    let comment = bench.say("a.ts", 1, "x", "One.");
    assert_eq!(bench.preview(&[&comment], &new_run())["begins"], false);
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(
        (&shown["how"], &shown["begins"]),
        (&json!("now"), &json!(true))
    );
    let (same, mut first) = bench.goes(&shown);
    assert_eq!(same, one);
    assert_eq!(
        first.argv()[2..4],
        ["--session-id".to_owned(), first.session()]
    );
    assert_ne!(first.session(), open.session());
    is_the_last(&first, &shown, "claude");
    bench.desk.yard.until(&one, "working");
    first.done();
    bench.until(&comment, "answered");

    // What follows goes on with it.
    let comment = bench.say("a.ts", 2, "x", "Two.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(
        (&shown["how"], &shown["begins"]),
        (&json!("now"), &json!(false))
    );
    let (_, next) = bench.goes(&shown);
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), first.session()]);
    end(&mut bench, &one, next);

    // The same with one that was closed again.
    let (one, open) = bench.open();
    end(&mut bench, &one, open);
    let comment = bench.say("a.ts", 3, "x", "Three.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(
        (&shown["how"], &shown["begins"]),
        (&json!("resumes"), &json!(true))
    );
    let (same, got) = bench.goes(&shown);
    assert_eq!(same, one);
    assert_eq!(got.argv()[2], "--session-id");
    is_the_last(&got, &shown, "claude");
}

/// The user asks it something themselves while the engine looks for the tool. Their
/// conversation goes on then, and is not thrown away for an empty one.
#[test]
fn a_run_that_is_used_at_the_last_moment() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.open();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown["begins"], true);
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        tool.prompted();
        bench.desk.yard.until(&one, "working");
        tool.done();
        bench.desk.yard.until(&one, "done");
    });
    let answer = bench.desk.app().answer(click);
    let next = Tool::of(&bench.desk.yard, &answer["result"]["value"]["run"]);
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), tool.session()]);
    assert!(got(&next).ends_with("One."));
}

/// And it is all that a program gets of it.
fn is_the_last(got: &Tool, shown: &Value, tool: &str) {
    let argv = got.argv();
    let text = shown["text"].as_str().expect("a text");
    assert_eq!(argv.last().map(String::as_str), Some(text));
    assert!(text.starts_with(FIRST_LINE), "{text}");
    is_harmless(tool, text);
    let rest = &argv[..argv.len() - 1];
    assert!(
        !rest
            .iter()
            .any(|it| it.contains("Why?") || it.contains("rm -rf"))
    );
    if tool == "claude" {
        assert_eq!(got.call["mentions_off"], "1");
    } else {
        assert!(rest.contains(&"--".to_owned()), "{rest:?}");
    }
}

fn end(bench: &mut Bench, run: &str, mut tool: Tool) {
    bench.desk.quit(run, &mut tool);
}

/// What was shown, what is stored and what the tool has are the same bytes.
#[test]
fn review_send_bytes_equal_preview() {
    for tool in TOOLS {
        let mut bench = Bench::new(tool);
        let comment = bench.say(
            "src/é.ts",
            7,
            "\tlet x = \"ü\";",
            " Two  spaces.\n\n\tA tab. \n",
        );
        let shown = bench.preview(&[&comment], &new_run());
        let sent_now = bench.send(&shown);
        let tool_of_it = Tool::of(&bench.desk.yard, &sent_now["run"]);
        let text = shown["text"].as_str().expect("a text");
        assert_eq!(got(&tool_of_it), text);
        assert_eq!(bench.stored(&id(&sent_now["send"])), text);
        assert_eq!(shown["size"], text.len());
        assert!(text.ends_with(
            "1. Line 7 of this file:\n| src/é.ts\nThe line:\n| \tlet x = \"ü\";\n Two  \
             spaces.\n\n\tA tab."
        ));

        // The run says the same about itself, before it is written out for a tool.
        let run = id(&sent_now["run"]);
        let brief = format!(
            "SELECT t.body FROM coding_run AS r JOIN content AS t ON t.id = r.brief_content_id
             WHERE r.id = '{run}'"
        );
        let brief = bench.desk.app().query(&brief)[0][0].clone();
        assert_eq!(argument(tool, &brief), text);
    }
}

/// A text of the user's own goes in the same way.
#[test]
fn a_note_is_only_what_it_says() {
    for tool in TOOLS {
        let mut bench = Bench::new(tool);
        let shown = bench.preview_of(bench.note("Commit it.\r\nThen stop.", &new_run()));
        assert_eq!(shown["text"], format!("{FIRST_LINE}Commit it.\nThen stop."));
        let (_, got) = bench.goes(&shown);
        assert_eq!(sent(&got), shown["text"]);
        for nothing in ["", " \n\t"] {
            let params = bench.note(nothing, &new_run());
            assert_eq!(bench.preview_refused(params), "nothing_to_send");
        }
        let params = bench.params(&[], &new_run());
        assert_eq!(bench.preview_refused(params), "nothing_to_send");
    }
}

/// Whatever the caller says that such a file has in it.
#[test]
fn review_secrets_not_in_argv() {
    let mut bench = Bench::new("claude");
    let mut comments = Vec::new();
    for path in [
        ".env",
        "a/.ENV",
        "keys/id_ed25519",
        ".npmrc",
        "x/server.pem",
    ] {
        comments.push(bench.say(path, 3, "TOKEN=canary-in-a-file", "Why is it here?"));
    }
    let plain = bench.say("a.ts", 1, "seen", "And this?");
    comments.push(plain);
    let ids: Vec<_> = comments.iter().map(String::as_str).collect();
    let shown = bench.preview(&ids, &new_run());
    let text = shown["text"].as_str().expect("a text");
    assert!(!text.contains("canary-in-a-file"), "{text}");
    let left_out = "The line is left out, because the file may contain secrets.\n";
    assert_eq!(text.matches(left_out).count(), 5, "{text}");
    let named = format!("Line 3 of this file:\n| .env\n{left_out}Why");
    assert!(text.contains(&named) && text.contains("| seen\n"));
    let without = shown["without_quote"].as_array().expect("a list");
    assert_eq!(without.len(), 5);
    let (_, got) = bench.goes(&shown);
    assert_eq!(sent(&got), text);
    // It was not even kept.
    let kept = "content WHERE body LIKE '%canary-in-a-file%'";
    assert_eq!(bench.desk.count(kept), 0);
}

/// Whatever is different since then: nothing goes, and it says so.
#[test]
fn review_send_bound_run() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let comment = bench.say("a.ts", 1, "x", "First.");
    let other = bench.say("b.ts", 1, "x", "Second.");
    let both = [comment.as_str(), other.as_str()];

    let changes: [fn(&mut Bench, &str); 3] = [
        |bench, comment| {
            let now = bench.comment(comment);
            let params = json!({
                "id": comment, "revision": now["revision"], "body": "Other words.",
            });
            bench.desk.app().value("review.update", params);
        },
        |bench, comment| {
            let params = json!({"id": comment, "done": true});
            bench.desk.app().value("review.mark_done", params);
        },
        |bench, comment| {
            bench
                .desk
                .app()
                .call("review.delete", json!({ "id": comment }));
        },
    ];
    for to in [run(&one), new_run()] {
        for change in changes {
            let extra = bench.say("c.ts", 1, "x", "Third.");
            let shown = bench.preview(&[&comment, &extra], &to);
            change(&mut bench, &extra);
            assert_eq!(bench.send_refused(&shown), "preview_stale");
            assert_eq!(bench.send_refused(&shown), "preview_over", "once only");
            assert_eq!(bench.state(&comment), "draft");
        }
    }
    assert_eq!(bench.desk.count("review_send"), 0);
    assert_eq!(bench.started(), 1, "only the first one");

    // The same comments cannot go twice, with one preview or with two.
    let first = bench.preview(&both, &run(&one));
    let second = bench.preview(&both, &run(&one));
    let (_, _next) = bench.goes(&first);
    assert_eq!(bench.send_refused(&first), "preview_over");
    assert_eq!(bench.send_refused(&second), "preview_stale");
    let params = bench.params(&both, &run(&one));
    assert_eq!(bench.preview_refused(params), "comment_not_draft");
    assert_eq!(bench.started(), 2);

    // Not in another folder, and not to a run that is not there.
    let (elsewhere, folder) = bench.desk.yard.another("elsewhere");
    let start = json!({"project_id": elsewhere, "cols": 80, "rows": 24});
    let there = id(&bench.desk.app().value("coding_run.start", start));
    assert!(folder.is_dir());
    let draft = bench.say("a.ts", 2, "x", "Fourth.");
    for (to, code) in [
        (run(&there), "run_not_in_workspace"),
        (run("nothing"), "coding_run_not_found"),
        (json!({"kind": "cloud"}), "review_target_unknown"),
    ] {
        let params = bench.params(&[&draft], &to);
        assert_eq!(bench.preview_refused(params), code);
    }

    // Nor when it was shown long ago.
    let shown = bench.preview(&[&draft], &run(&one));
    bench
        .desk
        .app()
        .call("fake.let_pass", json!({"minutes": 30}));
    assert_eq!(bench.send_refused(&shown), "preview_over");

    // A mistake of the screen's costs nothing.
    let shown = bench.preview(&[&draft], &run(&one));
    let no_size = json!({"preview_id": shown["preview_id"], "cols": 0, "rows": 24});
    let code = bench.desk.app().code("review.send", no_size);
    assert_eq!(code, "size_out_of_range");
    let sent = bench.send(&shown);
    assert_eq!(sent["send"]["state"], "queued", "the run is at work");

    // A yes does not outlive the engine that asked.
    let draft = bench.say("a.ts", 3, "x", "Fifth.");
    let shown = bench.preview(&[&draft], &run(&one));
    let mut bench = bench.next_engine(false);
    assert_eq!(bench.send_refused(&shown), "preview_over");
    assert_eq!(bench.state(&draft), "draft");
}

/// While the tool is looked for, before anything is started or ended.
#[test]
fn a_change_at_the_last_moment() {
    let mut bench = Bench::new("claude");
    let comment = bench.say("a.ts", 1, "x", "One.");
    let words = |bench: &mut Bench, body: &str| {
        let now = bench.comment(&comment);
        let params = json!({"id": comment, "revision": now["revision"], "body": body});
        bench.desk.app().value("review.update", params);
    };
    let shown = bench.preview(&[&comment], &new_run());
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        words(bench, "Two.");
    });
    let answer = bench.desk.app().answer(click);
    assert_eq!(answer["error"]["code"], "preview_stale");
    assert_eq!(bench.desk.count("coding_run"), 0);
    assert_eq!(bench.desk.count("review_send"), 0);
    assert_eq!(bench.started(), 0);

    // To one that there is it is on its way by then, and stays as it was shown.
    let (one, _tool) = bench.done();
    let shown = bench.preview(&[&comment], &run(&one));
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        let now = bench.comment(&comment);
        let params = json!({"id": comment, "revision": now["revision"], "body": "Three."});
        let code = bench.desk.app().code("review.update", params);
        assert_eq!(code, "comment_queued");
        let send = json!({"id": now["send_id"]});
        let code = bench.desk.app().code("review.cancel", send);
        assert_eq!(code, "send_on_its_way");
    });
    let answer = bench.desk.app().answer(click);
    let next = Tool::of(&bench.desk.yard, &answer["result"]["value"]["run"]);
    assert!(sent(&next).ends_with("Two."));
}

/// What a tool cannot get at all is shown, and goes nowhere.
#[test]
fn too_long_for_a_tool() {
    let mut bench = Bench::new("claude");
    let long = "\u{200b}".repeat(9_000);
    let comment = bench.say("a.ts", 1, "x", &long);
    let (one, _tool) = bench.done();
    for to in [run(&one), new_run()] {
        let shown = bench.preview(&[&comment], &to);
        let size = shown["size"].as_u64().expect("a number");
        assert!(size > shown["limit"].as_u64().expect("a number"));
        assert_eq!(bench.send_refused(&shown), "prompt_too_long");
        assert_eq!(bench.state(&comment), "draft");
    }
    // It can still be copied.
    let shown = bench.preview(&[&comment], &run(&one));
    let params = json!({"preview_id": shown["preview_id"]});
    let copied = bench.desk.app().value("review.copied", params);
    assert_eq!(copied["via"], "copied");
    let far_more = bench.note(&"x".repeat(300_000), &new_run());
    assert_eq!(bench.preview_refused(far_more), "review_too_long");
    assert_eq!(bench.started(), 1);
}

/// In a folder without a run, and in one where the only one has ended for good.
#[test]
fn review_send_new_run() {
    for tool in TOOLS {
        let mut bench = Bench::new(tool);
        let comment = bench.say("a.ts", 1, "x", "Do it.");
        let shown = bench.preview(&[&comment], &{
            json!({"kind": "new_run", "tool": tool, "session_id": bench.desk.session})
        });
        let (one, _got) = bench.goes(&shown);
        let entered = bench.desk.yard.get(&one);
        assert_eq!(entered["session_id"], bench.desk.session);
        // It counts from the moment that it starts: nobody else works here now.
        let more = bench.say("a.ts", 2, "x", "And this.");
        let params = bench.params(&[&more], &new_run());
        assert_eq!(bench.preview_refused(params), "workspace_has_run");
    }
}

/// A turn that it has begun and ended since then, and nothing else. Whether it was
/// done is for the user to say.
#[test]
fn review_answered_not_done() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let first = bench.say("a.ts", 1, "x", "One.");
    let second = bench.say("a.ts", 2, "x", "Two.");
    let draft = bench.say("a.ts", 3, "x", "Not yet.");
    let (_, mut got) = bench.send_now(&[&first, &second], &run(&one));
    bench.desk.yard.until(&one, "working");
    assert_eq!(bench.state(&first), "sent", "it has only begun");
    let done = json!({"id": second, "done": true});
    bench.desk.app().value("review.mark_done", done);
    got.done();
    bench.until(&first, "answered");
    assert_eq!(bench.state(&second), "done");
    assert_eq!(bench.state(&draft), "draft");

    // Another turn changes nothing about it.
    got.prompted();
    bench.desk.yard.until(&one, "working");
    got.done();
    bench.desk.yard.until(&one, "done");
    assert_eq!(bench.state(&first), "answered");
    let answered = "events WHERE kind = 'review_comment.answered'";
    assert_eq!(bench.desk.count(answered), 1);
    // And one that was done before it was answered goes back to what is so.
    let back = json!({"id": second, "done": false});
    bench.desk.app().value("review.mark_done", back);
    got.prompted();
    bench.until(&second, "answered");
}

/// One that is pasted while a turn goes on is for the next one.
#[test]
fn copied_is_sent_by_the_user() {
    let mut bench = Bench::new("codex");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    let params = json!({"preview_id": shown["preview_id"]});
    let copied = bench.desk.app().value("review.copied", params.clone());
    assert_eq!(
        (&copied["state"], &copied["via"]),
        (&json!("sent"), &json!("copied"))
    );
    assert_eq!(bench.stored(&id(&copied)), shown["text"]);
    assert_eq!(bench.state(&comment), "sent");
    let again = bench.desk.app().code("review.copied", params);
    assert_eq!(again, "preview_over");
    tool.fire("Stop", json!({"stop_hook_active": false}));
    bench.desk.yard.until(&one, "done");
    assert_eq!(bench.state(&comment), "sent", "that was the turn before");
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    tool.fire("Stop", json!({"stop_hook_active": false}));
    bench.until(&comment, "answered");
    assert_eq!(bench.started(), 1);
}

/// It says nothing about what goes on beside it, so its program is not ended for
/// this, whatever it does. Once the user has ended it, its conversation goes on.
#[test]
fn review_codex_no_park() {
    let mut bench = Bench::new("codex");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    for turn_over in [false, true] {
        if turn_over {
            tool.fire("Stop", json!({"stop_hook_active": false}));
            bench.desk.yard.until(&one, "done");
        }
        let shown = bench.preview(&[&comment], &run(&one));
        assert_eq!(
            (&shown["how"], &shown["by_hand"]),
            (&json!("by_hand"), &json!("cannot_park"))
        );
        assert_eq!(bench.send_refused(&shown), "send_by_hand");
        assert_eq!(bench.state(&comment), "draft");
    }
    assert_eq!(bench.desk.count("review_send"), 0);
    let shown_before = bench.preview(&[&comment], &run(&one));
    bench.desk.quit(&one, &mut tool);
    assert_eq!(bench.send_refused(&shown_before), "send_by_hand");
    let (same, got) = bench.send_now(&[&comment], &run(&one));
    assert_eq!(same, one);
    assert!(sent(&got).ends_with("One."));
}

/// In which conversation it is now, nobody knows. So no text goes to either.
#[test]
fn another_conversation_gets_nothing() {
    let mut bench = Bench::new("codex");
    let (one, mut tool) = bench.at_work();
    tool.order(json!({"session": "0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f"}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    bench.desk.quit(&one, &mut tool);
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown["by_hand"], "conversation_unknown");
    assert_eq!(bench.send_refused(&shown), "send_by_hand");
}

/// Its program did not start: as if nobody had clicked.
#[test]
fn a_failed_start_gives_everything_back() {
    let mut bench = Bench::new("claude");
    let comment = bench.say("a.ts", 1, "x", "One.");
    let nothing = json!({"hook": bench.desk.yard.home().join("nothing")});
    bench.desk.app().call("test.agents", nothing.clone());
    let shown = bench.preview(&[&comment], &new_run());
    assert_eq!(bench.send_refused(&shown), "internal");
    assert_eq!(bench.state(&comment), "draft");
    assert_eq!(bench.desk.count("coding_run"), 0);
    let kept = "content WHERE kind IN ('brief', 'rendered_send') AND body IS NOT NULL";
    assert_eq!(bench.desk.count(kept), 0);

    bench.desk.yard.waits(json!({}));
    let (one, _tool) = bench.done();
    bench.desk.app().call("test.agents", nothing);
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(bench.send_refused(&shown), "internal");
    assert_eq!(bench.state(&comment), "draft");
    assert_eq!(bench.desk.yard.get(&one)["state"], "parked");
    assert_eq!(bench.desk.count(kept), 0);

    // It can go now, and once.
    bench.desk.yard.waits(json!({}));
    let (_, got) = bench.send_now(&[&comment], &run(&one));
    assert!(sent(&got).ends_with("One."));
    assert_eq!(bench.started(), 2);
    assert_eq!(bench.desk.app().call("test.rebuild", json!({})), true);
}

/// Two windows click at the same moment, each with its own preview.
#[test]
fn two_clicks_are_one_send() {
    let mut bench = Bench::new("claude");
    let (one, tool) = bench.done();
    // A terminal belongs to one connection, and here there are several.
    end(&mut bench, &one, tool);
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown: Vec<_> = (0..4)
        .map(|at| match at % 2 {
            0 => bench.preview(&[&comment], &run(&one)),
            _ => bench.preview(&[&comment], &new_run()),
        })
        .collect();
    let engine = &bench.desk.yard.scene.engine;
    let answers: Vec<Value> = std::thread::scope(|scope| {
        let ask = |shown: &Value| {
            let (mut client, params) = (Follower::enter(engine), sized(shown));
            scope.spawn(move || client.ask("review.send", params))
        };
        let all: Vec<_> = shown.iter().map(ask).collect();
        all.into_iter()
            .map(|it| it.join().expect("answers"))
            .collect()
    });
    let went: Vec<_> = answers.iter().filter(|it| it["error"].is_null()).collect();
    assert_eq!(went.len(), 1, "{answers:?}");
    let _tool = Tool::of(&bench.desk.yard, &went[0]["result"]["value"]["run"]);
    assert_eq!(bench.started(), 2);
    assert_eq!(bench.desk.count("review_send WHERE state = 'sent'"), 1);
    let folder = bench.folder.clone();
    assert_eq!(bench.desk.app().comments(&folder).len(), 1);
}
