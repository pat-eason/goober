//! Nothing is left of the program that answers for a Claude plan: no process, no
//! file and no reply that nobody counted, however it ends.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;
use std::fs;

use chat::Talk;
use claude_plan::says::{READ, begins, credits, good, good_with, init, piece, stubborn};
use claude_plan::{Stand, lines};
use common::wait_for;
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use workspace::{App, Canary, files_with};

/// Moves another file with the same in it to where the program is.
const SWAPS: &str = "\
p=\"$say/../first/claude\"
/bin/cp -p \"$p\" \"$p.next\" && /bin/mv \"$p.next\" \"$p\"
/bin/cat \"$say/status\"
";

/// It has begun to answer, and goes on for ever, whoever asks it to end.
fn half_an_answer(text: &str) -> Vec<Value> {
    let mut all = vec![init(), json!(READ), begins(), piece(text)];
    all.push(stubborn());
    all
}

fn last(stand: &mut Stand, session: &str) -> String {
    stand.app.lines(session).pop().expect("a message")
}

/// Wait until it has written down the number of what it has started.
fn wait_for_its_child(stand: &Stand) {
    wait_for("what it has started", || {
        (stand.pids().len() > stand.starts().len()).then_some(())
    });
}

/// How it can end, and that it is gone after that with all that it has started.
#[test]
fn stop_leaves_nothing() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.set_up(json!({"grace_ms": 200, "ending_ms": 200, "linger_ms": 200}));

    // The user stops it.
    stand.reply(half_an_answer("Half"));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    wait_for_its_child(&stand);
    stand.stop(&room.session);
    let end = last(&mut stand, &room.session);
    assert_eq!(end, "agent: Half (interrupted: stopped)");
    stand.wait_for_the_end_of_all();
    assert_eq!(stand.counted(), 1, "it was sent");

    // It says that it is done, and then it is not.
    let mut says = good("Whole");
    says.push(stubborn());
    stand.reply(says);
    stand.talk(&room.session, "Hello.");
    let end = last(&mut stand, &room.session);
    assert_eq!(end, "agent: Whole (interrupted: timed_out)");
    stand.wait_for_the_end_of_all();

    // It ends as it should, and leaves something behind.
    let mut says = good("Whole");
    says.push(json!("@sh /bin/sleep 60 & echo $! >>\"$say/pids\"; exit 0"));
    stand.reply(says);
    stand.talk(&room.session, "Hello.");
    assert_eq!(last(&mut stand, &room.session), "agent: Whole");
    stand.wait_for_the_end_of_all();
    assert_eq!(stand.pids().len(), stand.starts().len() + 3);
    assert_eq!(stand.own("running").len(), 0);
    assert_eq!(stand.own("texts").len(), 0);
}

/// The engine is asked to end while it writes.
#[test]
fn the_end_of_the_engine_leaves_nothing() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.set_up(json!({"grace_ms": 200}));
    stand.reply(half_an_answer("Half"));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    wait_for_its_child(&stand);
    stand.engine.signal(Signal::SIGTERM);
    stand.app.wait_for_the_end();
    stand.wait_for_the_end_of_all();
    // It has waited for the program, so nothing had to be left to its own end.
    let log = wait_for("the end of the engine", || {
        Some(stand.engine.log()).filter(|it| it.contains(" stopped"))
    });
    assert!(!log.contains("WARN") && !log.contains("ERROR"), "{log}");
    assert_eq!(stand.own("running").len(), 0);
    assert_eq!(stand.own("texts").len(), 0);
}

/// The program is asked to end, and the engine waits until it has put its own things
/// in order. It would be killed otherwise, in the middle of that.
#[test]
fn the_end_of_the_engine_waits_for_it() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let tidies_up = "@sh trap ': >\"$say/asked\"; until [ -e \"$say/go\" ]; do /bin/sleep 0.02; \
                     done; : >\"$say/tidy\"; exit 0' TERM; \
                     while :; do /bin/sleep 0.02; done";
    stand.reply(good_with("Half", [json!(tidies_up)]));
    stand.app.say(&room.session, "Hello.");
    stand.app.until_text("Half");
    stand.engine.signal(Signal::SIGTERM);
    wait_for("the question to end", || {
        stand.says("asked").exists().then_some(())
    });
    stand.say("go", "");
    stand.app.wait_for_the_end();
    stand.wait_for_the_end_of_all();
    assert!(stand.says("tidy").exists(), "it was killed");
}

/// One that is killed ends nothing itself. The next one does, and what it had
/// written down for the program is gone then.
#[test]
fn a_killed_engine_leaves_nothing() {
    let canary = Canary::new();
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let about = json!({"id": room.agents[0], "persona": canary.0});
    stand.app.call("agent.update", about);
    // It has not said a word, so the text is still there for it.
    stand.reply([stubborn()]);
    stand.app.say(&room.session, "Hello.");
    wait_for_its_child(&stand);
    let [text] = &stand.own("texts")[..] else {
        panic!("one text")
    };
    assert!(canary.is_in(&fs::read(text).expect("is there")));
    // Whatever else is in that folder.
    let folder = text.parent().expect("a parent");
    fs::create_dir(folder.join("more")).expect("creates");
    fs::write(folder.join("more/canary"), &canary.0).expect("writes");

    let mut stand = stand.after_a_crash();
    stand.wait_for_the_end_of_all();
    assert_eq!(stand.own("texts").len(), 0);
    assert_eq!(stand.own("running").len(), 0);
    let own = stand.engine.data_dir().join("claude-plan");
    assert_eq!(files_with(&own, &[&canary]), [""; 0]);
    // It was sent, so it counts, and the next one works as before.
    assert_eq!(stand.counted(), 1);
    stand.app.subscribe(0);
    stand.app.until("burst.interrupted");
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    assert_eq!(last(&mut stand, &room.session), "agent: Yes.");
}

/// An update between the look and the start is another program. That one is looked
/// at and asked like the first. If it goes on like that, nobody starts it.
#[test]
fn tool_found_and_checked_like_gh() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.say(
        "status.sh",
        &format!("if [ -e \"$say/once\" ]; then /bin/cat \"$say/status\"; exit; fi\n: >\"$say/once\"\n{SWAPS}"),
    );
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    assert_eq!(last(&mut stand, &room.session), "agent: Yes.");
    let kinds = |stand: &Stand| {
        let all = stand.starts();
        let kinds = all.iter().map(|it| it.split(' ').next().expect("a word"));
        kinds.map(str::to_owned).collect::<Vec<_>>()
    };
    let expected = ["--version", "auth", "--version", "auth", "-p"];
    assert_eq!(kinds(&stand), expected);

    stand.say("status.sh", SWAPS);
    let code = stand.held(&room.session, "Hello.");
    assert_eq!(code, "plan_tool_not_safe");
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
    // The first question went to the one that was known.
    let after = &kinds(&stand)[expected.len()..];
    assert_eq!(after, ["auth", "--version", "auth"]);
    stand.stop(&room.session);

    // Somebody else has signed in to the new one, or a key pays there.
    stand.forget("once");
    let other = r#"{"loggedIn": true, "authMethod": "api_key"}"#;
    stand.say(
        "status.sh",
        &format!(
            "if [ -e \"$say/once\" ]; then echo '{other}'; exit; fi\n: >\"$say/once\"\n{SWAPS}"
        ),
    );
    let code = stand.held(&room.session, "Hello.");
    assert_eq!(code, "plan_pays_by_key");
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
    stand.stop(&room.session);

    // An update that nobody has signed. Each file is looked at once for that.
    stand.forget("status.sh");
    stand.set_up(json!({"signed": true}));
    stand.install("second");
    let code = stand.held(&room.session, "Hello.");
    assert_eq!(code, "plan_tool_not_original");
    assert_eq!(stand.answered(), 1);
}

/// While an update is looked at another reply shows that credits pay. Then the new
/// one is not started either.
#[test]
fn credits_during_an_update() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let writes = stand.app.session(&room.project);
    let shows = [json!("@wait credits"), credits(Value::Null), piece(" more")];
    stand.reply(good_with("One", shows));
    stand.app.say(&writes, "Hello.");
    stand.app.until_text("One");
    stand.say(
        "status.sh",
        &format!(
            "if [ -e \"$say/once\" ]; then\n: >\"$say/looks\"\n\
             until [ -e \"$say/looked\" ]; do /bin/sleep 0.02; done\n\
             /bin/cat \"$say/status\"; exit; fi\n: >\"$say/once\"\n{SWAPS}"
        ),
    );
    stand.app.say(&room.session, "Hello.");
    wait_for("the second look", || {
        stand.says("looks").exists().then_some(())
    });
    stand.say("credits", "");
    stand.app.until_text(" more");
    stand.say("looked", "");
    assert_eq!(stand.until_held(), "plan_used_up");
    // The next try asks what it is about.
    stand.go_on(&room.session);
    assert_eq!(stand.until_held(), "plan_usage_credits");
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
}

/// Whatever it prints, it ends within the limits, and the next reply works.
#[test]
fn hostile_output_bounds() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana", "ben@openai"]);
    stand.app.no_limits();
    let quick = |name: &str| json!({ name: 300, "grace_ms": 200 });
    let long_line = "@sh /usr/bin/head -c 2097152 /dev/zero | /usr/bin/tr '\\0' x";
    let for_ever = "@sh exec /usr/bin/yes '{\"type\":\"canary\"}'";
    let now_and_then = "@sh for i in 1 2 3 4 5 6 7 8 9; do for k in 1 2 3 4 5 6 7 8 9; do \
                        echo '{}'; /bin/sleep 0.05; done; done";
    for (more, limits, end) in [
        (long_line, json!({"grace_ms": 200}), "bad_response"),
        (for_ever, json!({"grace_ms": 200}), "bad_response"),
        (now_and_then, quick("whole_ms"), "timed_out"),
        // Long enough for the word before it on a Mac that has a lot to do.
        (
            "@sh /bin/sleep 60",
            json!({"silence_ms": 2_000, "grace_ms": 200}),
            "timed_out",
        ),
    ] {
        stand.set_up(limits);
        stand.reply(good_with("Half", [json!(more)]));
        stand.talk(&room.session, "@ana go");
        assert_eq!(
            last(&mut stand, &room.session),
            format!("agent: Half (interrupted: {end})"),
            "{more}"
        );
        stand.wait_for_the_end_of_all();
    }
    // It has the conversation and never says a word.
    stand.set_up(json!({"silence_ms": 300, "grace_ms": 200, "head_start_ms": 0}));
    stand.reply([json!(READ), json!("@sh /bin/sleep 60")]);
    stand.talk(&room.session, "@ana go");
    let end = last(&mut stand, &room.session);
    assert_eq!(end, "agent: - (interrupted: timed_out)");
    stand.wait_for_the_end_of_all();
    // More than any reply has, which is no reason to end it.
    stand.set_up(json!({}));
    let many = json!({"type": "stream_event", "parent_tool_use_id": null, "event": {
        "type": "message_delta", "delta": {}, "usage": {"output_tokens": 1_000_000_000_000_000_000_u64},
    }});
    stand.reply(good_with("Whole", [many]));
    stand.talk(&room.session, "@ana go");
    assert_eq!(last(&mut stand, &room.session), "agent: Whole");
    let tokens = stand
        .app
        .query("SELECT max(output_tokens) FROM usage_event");
    assert!(tokens[0][0] == "null" || tokens[0][0] == "4", "{tokens:?}");
    stand.app.replies(&["Me too."]);
    stand.talk(&room.session, "@ben go");
    assert_eq!(last(&mut stand, &room.session), "agent: Me too.");
}

/// Who the user is, what the program says in words and what was said to it is in
/// nothing that Goober writes, but for the conversation in its own place.
#[test]
fn nothing_of_the_conversation_on_disk() {
    let (said, persona, words) = (Canary::new(), Canary::new(), Canary::new());
    let mut stand = Stand::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let room = stand.room(&["ana"]);
    let about = json!({"id": room.agents[0], "persona": persona.0});
    stand.app.call("agent.update", about);
    let word = &words.0;
    let mut first = init();
    for name in ["cwd", "session_id", "model", "somethingNew", "memory_paths"] {
        first[name] = json!(word);
    }
    first["slash_commands"] = json!([word]);
    let error = json!(format!("@sh echo {word} >&2"));
    let note = json!({"type": "system", "subtype": "status", "status": word});
    let own = json!({
        "type": "assistant", "parent_tool_use_id": null, "error": word,
        "message": {"model": "<synthetic>", "content": [{"type": "text", "text": word}]},
    });
    let mut failed = claude_plan::says::result();
    failed["is_error"] = json!(true);
    failed["result"] = json!(word);
    let whole = |more: Vec<Value>| {
        let mut all = good_with("Yes.", more);
        all[0] = first.clone();
        all
    };
    stand.reply(whole(vec![error.clone(), note]));
    stand.reply(whole(vec![error, own, failed]));
    stand.reply([json!(format!("@sh echo {word}; echo {word} >&2; exit 3"))]);
    for _ in 0..3 {
        stand.talk(&room.session, &said.0);
    }
    stand.wait_for_the_end_of_all();

    // The stand-in had all of it.
    let inputs = lines(&stand.says("inputs")).join("\n");
    assert!(said.is_in(inputs.as_bytes()));
    assert!(persona.is_in(&fs::read(stand.says("system")).expect("is there")));
    for start in stand.starts() {
        let all = [&said, &persona, &words];
        assert!(all.iter().all(|it| !it.is_in(start.as_bytes())), "{start}");
    }
    let page = stand.app.page(&room.session).to_string();
    assert!(said.is_in(page.as_bytes()) && !words.is_in(page.as_bytes()));
    let state = stand.state().to_string();
    assert!(!words.is_in(state.as_bytes()));
    let told = stand.app.pushed_so_far();
    assert!(!words.is_in(json!(told).to_string().as_bytes()));
    let log = stand.engine.log();
    assert!(log.contains("DEBUG"));
    for canary in [&said, &persona, &words] {
        assert!(!canary.is_in(log.as_bytes()));
        for event in stand
            .app
            .query("SELECT kind || entity_id || payload FROM events")
        {
            assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
        }
    }
    let data = stand.engine.data_dir();
    assert_eq!(files_with(&data, &[&words]), [""; 0]);
    // The conversation is in the database, where it was before.
    let files: BTreeSet<_> = files_with(&data, &[&said, &persona]).into_iter().collect();
    assert!(!files.is_empty());
    assert!(files.iter().all(|it| it.contains("goober.db")), "{files:?}");
}
