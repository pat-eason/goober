//! A send that waits until its run has finished: it goes once and only then, and in
//! every other case it stays, says why, and can be taken back.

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
use common::wait_for;
use handoff::sql;
use reviewc::{Bench, got, new_run, run, sized};
use serde_json::{Value, json};
use workspace::{App, id};

/// A run at work, and a comment that waits for it.
fn waiting(bench: &mut Bench) -> (String, Tool, String, String) {
    let (one, tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let send = bench.waits(&[&comment], &run(&one));
    assert_eq!(bench.state(&comment), "queued");
    (one, tool, comment, send)
}

/// The engine has looked at everything that happened: a send that goes by itself
/// has gone, and a reason that was to be written is there. Only what a later event
/// leads to is certain, so this makes one for another run and waits for that.
fn looked(bench: &mut Bench, other: &mut Other) {
    other.tool.prompted();
    bench.desk.yard.until(&other.run, "working");
    other.tool.done();
    bench.desk.yard.until(&other.run, "done");
    other.count += 1;
    let answered = format!(
        "events WHERE kind = 'review_comment.answered'
         AND json_extract(payload, '$.data.workspace_id') = '{}'",
        other.folder
    );
    wait_for("the engine has looked", || {
        (bench.desk.count(&answered) == other.count).then_some(())
    });
    other.again(bench);
}

/// A run in another project, whose comments are answered once the engine has looked.
struct Other {
    folder: String,
    run: String,
    tool: Tool,
    count: usize,
}

impl Other {
    fn new(bench: &mut Bench) -> Self {
        let (project, _) = bench.desk.yard.another("other");
        let start = json!({"project_id": project, "cols": 80, "rows": 24});
        let run = bench.desk.app().value("coding_run.start", start);
        let folder = format!("SELECT id FROM workspace WHERE project_id = '{project}'");
        let folder = bench.desk.app().query(&folder)[0][0].clone();
        let mut other = Self {
            folder,
            tool: Tool::of(&bench.desk.yard, &run),
            run: id(&run),
            count: 0,
        };
        bench.desk.yard.until(&other.run, "idle");
        other.again(bench);
        other
    }

    /// The user takes one more to it by hand.
    fn again(&mut self, bench: &mut Bench) {
        let own = std::mem::replace(&mut bench.folder, self.folder.clone());
        let comment = bench.say("other.ts", 1, "x", "Look.");
        let shown = bench.preview(&[&comment], &run(&self.run));
        let params = json!({"preview_id": shown["preview_id"]});
        bench.desk.app().value("review.copied", params);
        bench.folder = own;
    }
}

/// While it works, and while it asks. It goes on in its conversation with what was
/// stored at the click, once.
#[test]
fn review_send_waits() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(
        (&shown["how"], &shown["reason"]),
        (&json!("waits"), &Value::Null)
    );
    let sent = bench.send(&shown);
    let send = id(&sent["send"]);
    assert_eq!(bench.stored(&send), shown["text"]);
    // It stays as it was shown.
    let now = bench.comment(&comment);
    for (method, params) in [
        (
            "review.update",
            json!({"id": comment, "revision": now["revision"], "body": "Two."}),
        ),
        ("review.mark_done", json!({"id": comment, "done": true})),
        ("review.delete", json!({"id": comment})),
    ] {
        assert_eq!(bench.desk.app().code(method, params), "comment_queued");
    }

    tool.asks("rm x");
    bench.desk.yard.until(&one, "needs_you");
    bench.until_reason(&send, "needs_you");
    assert_eq!(bench.started(), 1);
    // The user has answered, and it goes on.
    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    bench.desk.yard.until(&one, "working");
    bench.until_reason(&send, "");
    let session = tool.session();
    tool.done();
    let next = bench.until_sent(&send, &one);
    assert_eq!(got(&next), shown["text"]);
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), session]);
    assert_eq!(bench.state(&comment), "sent");
    bench.desk.yard.until(&one, "working");

    // It had one yes, and that was for one time.
    let mut next = next;
    next.done();
    bench.until(&comment, "answered");
    bench.desk.yard.until(&one, "done");
    let mut other = Other::new(&mut bench);
    looked(&mut bench, &mut other);
    assert_eq!(bench.desk.yard.get(&one)["state"], "done");
    let sends = "events WHERE kind = 'review_send.sent' AND actor = 'user'";
    assert_eq!(bench.desk.count(sends), 1 + 2, "and two were copied");
}

/// The comments are drafts again, and nothing goes afterwards.
#[test]
fn a_cancelled_one_does_not_go() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, comment, send) = waiting(&mut bench);
    let cancelled = bench.cancel(&send);
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(bench.state(&comment), "draft");
    let kept = "content WHERE kind = 'rendered_send' AND body LIKE '%One.%'";
    assert_eq!(bench.desk.count(kept), 0);
    assert_eq!(bench.cancel_refused(&send), "send_is_over");
    assert_eq!(bench.go_refused(&send), "send_is_over");
    tool.done();
    bench.desk.yard.until(&one, "done");
    looked(&mut bench, &mut other);
    assert_eq!(bench.desk.yard.get(&one)["state"], "done");
    assert_eq!(bench.started(), 2);

    // It can be changed and sent again.
    let (_, next) = bench.send_now(&[&comment], &run(&one));
    assert!(got(&next).ends_with("One."));
    assert_eq!(bench.cancel_refused("nothing"), "send_not_found");
}

/// The next engine sends nothing by itself, however the last one ended.
#[test]
fn a_yes_ends_with_the_engine() {
    for killed in [false, true] {
        let mut bench = Bench::new("claude");
        let (one, _tool, comment, send) = waiting(&mut bench);
        let note = bench.note("Commit it.", &run(&one));
        let shown = bench.preview_of(note);
        let note = id(&bench.send(&shown)["send"]);
        let started = bench.started();
        let mut bench = bench.next_engine(killed);
        let returned = (
            "returned_to_draft".to_owned(),
            Some("engine_restarted".to_owned()),
        );
        assert_eq!(bench.stands(&send), returned);
        assert_eq!(bench.stands(&note), returned);
        assert_eq!(bench.state(&comment), "draft");
        assert_eq!(bench.go_refused(&send), "send_is_over");
        // Neither when the user goes on with the conversation.
        let mut tool = bench.desk.yard.resume(&one, json!({}));
        bench.desk.yard.until(&one, "idle");
        tool.prompted();
        bench.desk.yard.until(&one, "working");
        tool.done();
        bench.desk.yard.until(&one, "done");
        let mut other = Other::new(&mut bench);
        looked(&mut bench, &mut other);
        assert_eq!(bench.started(), started + 2);
        assert_eq!(bench.desk.yard.get(&one)["state"], "done");

        // The user has the words of the note, until they do not want them.
        let folder = json!({"workspace_id": bench.folder});
        let list = bench.desk.app().value("review.list", folder.clone());
        let sends = list["sends"].as_array().expect("a list");
        let of_note = sends.iter().find(|it| id(it) == note).expect("is there");
        assert_eq!(of_note["note"], "Commit it.");
        bench.cancel(&note);
        let list = bench.desk.app().value("review.list", folder);
        let sends = list["sends"].as_array().expect("a list");
        assert!(!sends.iter().any(|it| id(it) == note));
        let kept = "content WHERE kind = 'brief' AND body LIKE '%Commit it.%'";
        assert_eq!(bench.desk.count(kept), 0);
    }
}

/// Whoever broke it off, or whatever went wrong, has not finished. Only the user
/// says that it goes all the same.
#[test]
fn review_queue_not_after_interrupt() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, comment, send) = waiting(&mut bench);

    tool.fire("StopFailure", json!({"error": "rate_limit"}));
    bench.desk.yard.until(&one, "errored");
    bench.until_reason(&send, "errored");
    // At work again, it waits again. The click of the user goes nowhere else.
    let answer = bench.go(&send);
    assert_eq!(
        (&answer["send"]["state"], &answer["run"]),
        (&json!("queued"), &Value::Null)
    );
    bench.until_reason(&send, "errored");
    tool.prompted();
    bench.until_reason(&send, "");

    tool.fire("Interrupt", json!({}));
    bench.desk.yard.until(&one, "idle");
    bench.until_reason(&send, "interrupted");
    looked(&mut bench, &mut other);
    assert_eq!(bench.desk.yard.get(&one)["state"], "idle");
    assert_eq!(bench.state(&comment), "queued");
    // The user asks it something else, and the end of that is not what it waited for.
    a_turn(&mut bench, &one, &mut tool);
    looked(&mut bench, &mut other);
    bench.until_reason(&send, "interrupted");
    assert_eq!(bench.started(), 2);

    let gone = bench.go(&send);
    assert_eq!(gone["send"]["state"], "sent");
    let next = Tool::of(&bench.desk.yard, &gone["run"]);
    assert!(got(&next).ends_with("One."));
    assert_eq!(bench.started(), 3);
}

/// Whoever breaks a turn off instead of answering a question has stopped it as well.
#[test]
fn a_question_that_was_broken_off_ends_the_click() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, _, send) = waiting(&mut bench);
    tool.asks("rm x");
    bench.until_reason(&send, "needs_you");
    tool.fire("Interrupt", json!({}));
    bench.until_reason(&send, "interrupted");
    a_turn(&mut bench, &one, &mut tool);
    looked(&mut bench, &mut other);
    bench.until_reason(&send, "interrupted");
    assert_eq!(bench.started(), 2);
}

/// One more turn, which ends by itself.
fn a_turn(bench: &mut Bench, run: &str, tool: &mut Tool) {
    tool.prompted();
    bench.desk.yard.until(run, "working");
    tool.done();
    bench.desk.yard.until(run, "done");
}

/// The user has seen the turn that was broken off, but not what came of it when the
/// next one is over before they click.
#[test]
fn a_turn_that_was_broken_off_long_ago() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown["how"], "waits");
    tool.fire("Interrupt", json!({}));
    bench.desk.yard.until(&one, "idle");
    a_turn(&mut bench, &one, &mut tool);
    let sent = bench.send(&shown);
    let expected = (&json!("queued"), &json!("interrupted"));
    assert_eq!((&sent["send"]["state"], &sent["send"]["reason"]), expected);
    assert_eq!(bench.started(), 1);
}

/// To send it now would end that, and then nobody would get what it was for.
#[test]
fn what_goes_on_beside_it_is_not_ended() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, _, send) = waiting(&mut bench);

    // Nobody knows whether there is something.
    tool.fire("Stop", json!({}));
    bench.desk.yard.until(&one, "done");
    bench.until_reason(&send, "background_unknown");
    looked(&mut bench, &mut other);
    bench.until_reason(&send, "background_unknown");
    assert_eq!(bench.started(), 2);

    // There is, and breaking off the turn does not end it.
    tool.prompted();
    bench.until_reason(&send, "");
    let goes_on = json!([{"type": "local_bash", "id": "b1"}]);
    tool.fire(
        "Stop",
        json!({"background_tasks": goes_on, "session_crons": []}),
    );
    bench.until_reason(&send, "background_work");
    tool.prompted();
    bench.until_reason(&send, "");
    tool.fire("Interrupt", json!({}));
    bench.until_reason(&send, "interrupted");
    // Neither the end of that nor another turn says that it was done.
    a_turn(&mut bench, &one, &mut tool);
    looked(&mut bench, &mut other);
    bench.until_reason(&send, "interrupted");
    assert_eq!(bench.started(), 2);

    // The user says so while something goes on once more.
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    tool.fire(
        "Stop",
        json!({"background_tasks": goes_on, "session_crons": []}),
    );
    bench.desk.yard.until(&one, "done");
    let answer = bench.go(&send);
    let expected = (&json!("queued"), &json!("background_work"));
    assert_eq!(
        (&answer["send"]["state"], &answer["send"]["reason"]),
        expected
    );
    assert_eq!(bench.started(), 2);

    // It is over, and so is the turn.
    tool.prompted();
    bench.until_reason(&send, "");
    tool.done();
    let next = bench.until_sent(&send, &one);
    assert!(got(&next).ends_with("One."));
}

/// What the user has seen when they clicked is what happens, and never more.
#[test]
fn a_click_is_for_what_was_shown() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.done();
    let comment = bench.say("a.ts", 1, "x", "One.");
    // Shown as one that goes now, and by then the run is at work, or was broken off.
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown["how"], "now");
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    tool.fire("Interrupt", json!({}));
    bench.desk.yard.until(&one, "idle");
    let sent = bench.send(&shown);
    let expected = (&json!("queued"), &json!("interrupted"));
    assert_eq!((&sent["send"]["state"], &sent["send"]["reason"]), expected);
    bench.cancel(&id(&sent["send"]));

    // Shown as one that was broken off, and that is what the user agrees to.
    let shown = bench.preview(&[&comment], &run(&one));
    let expected = (&json!("now"), &json!("interrupted"));
    assert_eq!((&shown["how"], &shown["reason"]), expected);
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    let shown_at_work = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown_at_work["how"], "waits");
    // One that was to wait, and whose program has ended meanwhile.
    bench.desk.quit(&one, &mut tool);
    let sent = bench.send(&shown_at_work);
    let expected = (&json!("queued"), &json!("run_ended"));
    assert_eq!((&sent["send"]["state"], &sent["send"]["reason"]), expected);
    assert_eq!(bench.started(), 1);
    let gone = bench.go(&id(&sent["send"]));
    assert_eq!(gone["send"]["state"], "sent");
}

/// Goober asks the tool for its version first, and that can take a while. A turn
/// that begins and is broken off in that time was not over either.
#[test]
fn a_turn_at_the_last_moment() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.done();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        tool.prompted();
        bench.desk.yard.until(&one, "working");
        tool.fire("Interrupt", json!({}));
        bench.desk.yard.until(&one, "idle");
    });
    let answer = bench.desk.app().answer(click);
    let send = id(&answer["result"]["value"]["send"]);
    bench.until_reason(&send, "interrupted");
    assert_eq!(bench.desk.yard.get(&one)["state"], "idle");
    assert_eq!(bench.started(), 1);

    // The same with one that ends by itself: that is what it waits for.
    let shown = bench.go(&send);
    let mut next = Tool::of(&bench.desk.yard, &shown["run"]);
    bench.desk.yard.until(&one, "working");
    next.done();
    bench.desk.yard.until(&one, "done");
    let comment = bench.say("a.ts", 2, "x", "Two.");
    let shown = bench.preview(&[&comment], &run(&one));
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        next.prompted();
        bench.desk.yard.until(&one, "working");
    });
    let answer = bench.desk.app().answer(click);
    assert_eq!(answer["result"]["value"]["send"]["state"], "queued");
    let send = id(&answer["result"]["value"]["send"]);
    next.done();
    let last = bench.until_sent(&send, &one);
    assert!(got(&last).ends_with("Two."));
}

/// Its program ends while something waits for it.
#[test]
fn an_ended_run_gets_it_with_a_click() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, _, send) = waiting(&mut bench);
    bench.desk.quit(&one, &mut tool);
    bench.until_reason(&send, "run_ended");
    looked(&mut bench, &mut other);
    assert_eq!(bench.started(), 2);
    let gone = bench.go(&send);
    assert_eq!(gone["run"]["id"], *one);
    let next = Tool::of(&bench.desk.yard, &gone["run"]);
    assert!(got(&next).ends_with("One."));
}

/// The user goes on with it by hand instead. What they have open then is not ended
/// for a text that was meant for the turn before.
#[test]
fn one_that_is_opened_again_is_not_ended() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, comment, send) = waiting(&mut bench);
    bench.desk.quit(&one, &mut tool);
    bench.until_reason(&send, "run_ended");
    let mut tool = bench.desk.yard.resume(&one, json!({}));
    bench.desk.yard.until(&one, "idle");
    bench.until_reason(&send, "reopened");
    looked(&mut bench, &mut other);
    assert_eq!(bench.desk.yard.get(&one)["state"], "idle");
    a_turn(&mut bench, &one, &mut tool);
    looked(&mut bench, &mut other);
    bench.until_reason(&send, "reopened");
    assert_eq!(bench.state(&comment), "queued");
    // Clicked for what was there a moment before.
    for read in [Some("run_ended"), Some("interrupted"), None] {
        let stays = bench.go_after(&send, read);
        assert_eq!(stays["run"], Value::Null);
        assert_eq!(stays["send"]["reason"], "reopened");
    }
    assert_eq!(bench.desk.yard.get(&one)["state"], "done");
    assert_eq!(bench.started(), 3);
    let gone = bench.go(&send);
    assert_eq!(gone["send"]["state"], "sent");

    // The same for one that is shown as not running, and opened before the click.
    let mut tool = Tool::of(&bench.desk.yard, &gone["run"]);
    bench.desk.quit(&one, &mut tool);
    let comment = bench.say("a.ts", 2, "x", "Two.");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown["how"], "resumes");
    let _open = bench.desk.yard.resume(&one, json!({}));
    bench.desk.yard.until(&one, "idle");
    assert_eq!(bench.send_refused(&shown), "preview_stale");
    assert_eq!(bench.state(&comment), "draft");
    assert_eq!(bench.started(), 5);
}

/// The same when it was stopped in another way before that: the last thing that
/// happened is what the user has to know.
#[test]
fn one_that_was_broken_off_and_opened_again_is_not_ended() {
    for fails in [false, true] {
        let mut bench = Bench::new("claude");
        let (one, mut tool, _, send) = waiting(&mut bench);
        if fails {
            let nothing = json!({"hook": bench.desk.yard.home().join("nothing")});
            bench.desk.app().call("test.agents", nothing);
            tool.done();
            bench.until_reason(&send, "not_taken");
            bench.desk.yard.until(&one, "parked");
            bench.desk.yard.waits(json!({}));
        } else {
            tool.fire("Interrupt", json!({}));
            bench.until_reason(&send, "interrupted");
            bench.desk.quit(&one, &mut tool);
            bench.until_reason(&send, "run_ended");
        }
        let _open = bench.desk.yard.resume(&one, json!({}));
        bench.desk.yard.until(&one, "idle");
        bench.until_reason(&send, "reopened");
        assert_eq!(bench.started(), 2);
        let gone = bench.go(&send);
        assert_eq!(gone["send"]["state"], "sent");
        let next = Tool::of(&bench.desk.yard, &gone["run"]);
        assert!(got(&next).ends_with("One."));
    }
}

/// Several for one run: each waits for the end of the turn that the one before it
/// begins, and they go in the order in which the user has sent them.
#[test]
fn one_after_the_other() {
    let mut bench = Bench::new("claude");
    let (one, mut tool, _, first) = waiting(&mut bench);
    let mut sends = vec![first];
    let words = ["One.", "Two.", "Three.", "Four."];
    for word in &words[1..] {
        let comment = bench.say("b.ts", 1, "x", word);
        sends.push(bench.waits(&[&comment], &run(&one)));
    }
    for (at, send) in sends.iter().enumerate() {
        tool.done();
        tool = bench.until_sent(send, &one);
        assert!(got(&tool).ends_with(words[at]));
        bench.desk.yard.until(&one, "working");
        for later in &sends[at + 1..] {
            bench.until_reason(later, "");
        }
        assert_eq!(bench.started(), at + 2);
    }
}

/// The one before it is broken off, and then nobody says what comes next. When it
/// could not even be started, the program is gone for the others as well.
#[test]
fn the_next_one_does_not_go_after_one_that_stopped() {
    for fails in [false, true] {
        let mut bench = Bench::new("claude");
        let mut other = Other::new(&mut bench);
        let (one, mut tool, _, first) = waiting(&mut bench);
        let comment = bench.say("b.ts", 1, "x", "Two.");
        let second = bench.waits(&[&comment], &run(&one));
        if fails {
            let nothing = json!({"hook": bench.desk.yard.home().join("nothing")});
            bench.desk.app().call("test.agents", nothing);
            tool.done();
            bench.until_reason(&first, "not_taken");
            bench.until_reason(&second, "run_ended");
            bench.desk.yard.waits(json!({}));
            looked(&mut bench, &mut other);
            assert_eq!(bench.started(), 2);
        } else {
            tool.done();
            let mut next = bench.until_sent(&first, &one);
            bench.desk.yard.until(&one, "working");
            next.fire("Interrupt", json!({}));
            bench.until_reason(&second, "interrupted");
            a_turn(&mut bench, &one, &mut next);
            looked(&mut bench, &mut other);
            assert_eq!(bench.started(), 3);
        }
        assert_eq!(bench.state(&comment), "queued");
        let gone = bench.go(&second);
        let next = Tool::of(&bench.desk.yard, &gone["run"]);
        assert!(got(&next).ends_with("Two."));
    }
}

const ELSEWHERE: &str = "11111111-2222-4333-8444-555555555555";

/// As when the user empties the conversation, or goes to another one.
fn goes_elsewhere(bench: &mut Bench, run: &str, tool: &mut Tool) {
    tool.order(json!({"session": ELSEWHERE}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    let stored = format!("coding_run WHERE id = '{run}' AND tool_session_id = '{ELSEWHERE}'");
    wait_for("it is in the other one", || {
        (bench.desk.count(&stored) == 1).then_some(())
    });
}

/// The user has sent it to a conversation, and not to whatever the tool is in when
/// its turn is over.
#[test]
fn another_conversation_does_not_get_it() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, comment, send) = waiting(&mut bench);
    let note = bench.note("Commit it.", &run(&one));
    let shown = bench.preview_of(note);
    let note = id(&bench.send(&shown)["send"]);
    // One that has no click any more does not go there either.
    tool.fire("Interrupt", json!({}));
    bench.until_reason(&note, "interrupted");
    let late = bench.say("a.ts", 9, "x", "Late.");
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    let late_send = bench.waits(&[&late], &run(&one));
    goes_elsewhere(&mut bench, &one, &mut tool);
    let returned = (
        "returned_to_draft".to_owned(),
        Some("conversation_changed".to_owned()),
    );
    for send in [&send, &note, &late_send] {
        wait_for("it comes back", || {
            (bench.stands(send) == returned).then_some(())
        });
        assert_eq!(bench.go_refused(send), "send_is_over");
    }
    a_turn(&mut bench, &one, &mut tool);
    looked(&mut bench, &mut other);
    for comment in [&comment, &late] {
        assert_eq!(bench.state(comment), "draft");
    }
    assert_eq!(bench.started(), 2);
    // The user has the words of the note.
    let folder = json!({"workspace_id": bench.folder});
    let list = bench.desk.app().value("review.list", folder);
    let sends = list["sends"].as_array().expect("a list");
    let of_note = sends.iter().find(|it| id(it) == note).expect("is there");
    assert_eq!(of_note["note"], "Commit it.");

    // Shown for the one that it is in now, and gone from there before the click.
    let shown = bench.preview(&[&comment], &run(&one));
    tool.order(json!({"session": "0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f"}));
    tool.fire("SessionStart", json!({"source": "resume"}));
    bench.desk.yard.until(&one, "idle");
    assert_eq!(bench.send_refused(&shown), "conversation_changed");
    assert_eq!(bench.state(&comment), "draft");
    let again = bench.preview(&[&comment], &run(&one));
    assert_ne!(again["conversation"], shown["conversation"]);
    let (_, next) = bench.goes(&again);
    let argv = next.argv();
    assert_eq!(argv[3], "0f0f0f0f-0f0f-4f0f-8f0f-0f0f0f0f0f0f");
    assert_eq!(bench.started(), 3);
}

/// Goober asks the tool for its version first, and it goes elsewhere in that time.
#[test]
fn another_conversation_at_the_last_moment() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.done();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        goes_elsewhere(bench, &one, &mut tool);
    });
    let answer = bench.desk.app().answer(click);
    assert_eq!(answer["error"]["code"], "conversation_changed");
    assert_eq!(bench.state(&comment), "draft");
    assert_eq!(bench.desk.yard.get(&one)["state"], "idle");
    assert_eq!(bench.started(), 1);
}

/// The path of the project leads to another folder by then, so nothing is started there.
/// The tool that works in the first one is not ended for that.
#[test]
fn another_folder_gets_nothing() {
    for is_link in [true, false] {
        let mut bench = Bench::new("claude");
        let (one, mut tool, comment, send) = waiting(&mut bench);
        let put_back = bench.replace_folder(is_link);
        tool.done();
        bench.is_not_for_that_folder(&send, &one);
        put_back();
        assert_eq!(bench.state(&comment), "queued");
        let gone = bench.go(&send);
        assert_eq!(gone["send"]["state"], "sent", "{gone}");
        let next = Tool::of(&bench.desk.yard, &gone["run"]);
        assert!(got(&next).ends_with("One."));
        assert_eq!(next.call["cwd"], json!(bench.desk.folder));
    }
}

/// Goober asks the tool for its version first, and the folder is replaced in that time.
#[test]
fn another_folder_at_the_last_moment() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&comment], &run(&one));
    let mut put_back = None;
    let click = bench.while_it_is_looked_for("review.send", sized(&shown), |bench| {
        put_back = Some(bench.replace_folder(true));
    });
    let answer = bench.desk.app().answer(click);
    assert_eq!(answer["error"]["code"], "folder_changed", "{answer}");
    put_back.expect("was replaced")();
    assert_eq!(bench.state(&comment), "draft");
    assert_eq!(bench.desk.yard.get(&one)["state"], "done");
    assert_eq!(bench.started(), 1);
}

/// It is replaced once nothing but the start can notice, so that one looks too.
#[test]
fn another_folder_while_the_program_ends() {
    for is_link in [true, false] {
        let mut bench = Bench::new("claude");
        let (one, mut tool) = bench.done();
        let comment = bench.say("a.ts", 1, "x", "One.");
        let shown = bench.preview(&[&comment], &run(&one));
        let put_back = bench.replace_folder_at_its_end(&mut tool, is_link);
        assert_eq!(bench.send_refused(&shown), "folder_changed");
        assert_eq!(bench.desk.yard.get(&one)["state"], "parked");
        assert_eq!(bench.started(), 1);
        assert_eq!(bench.state(&comment), "draft");
        put_back();
        let shown = bench.preview(&[&comment], &run(&one));
        let sent = bench.send(&shown);
        let next = Tool::of(&bench.desk.yard, &sent["run"]);
        assert!(got(&next).ends_with("One."));
    }
}

/// A command in its terminal says that it is another conversation, so nobody is
/// certain any more which one it is. No text waits for whichever is named next.
#[test]
fn a_lost_conversation_gets_nothing() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let shown_before = bench.preview(&[&comment], &run(&one));
    assert_eq!(shown_before["how"], "waits");
    let report = json!({"source": "compact", "session_id": ELSEWHERE});
    tool.fire_as(
        json!({"fire": "SessionStart", "input": report, "wait": true, "from_a_child": true}),
    );
    wait_for("nobody knows its conversation", || {
        (bench.desk.yard.get(&one)["can_resume"] == false).then_some(())
    });
    assert_eq!(bench.desk.yard.get(&one)["state"], "working");
    let shown = bench.preview(&[&comment], &run(&one));
    assert_eq!(
        (&shown["how"], &shown["by_hand"]),
        (&json!("by_hand"), &json!("conversation_unknown"))
    );
    assert_eq!(bench.send_refused(&shown), "send_by_hand");
    assert_eq!(bench.desk.count("review_send"), 0);
    assert_eq!(bench.send_refused(&shown_before), "conversation_changed");
    assert_eq!(bench.state(&comment), "draft");

    // The tool says itself which one it is in, and that is the one that is shown.
    tool.fire("SessionStart", json!({"source": "compact"}));
    wait_for("it is certain again", || {
        (bench.desk.yard.get(&one)["can_resume"] == true).then_some(())
    });
    let send = bench.waits(&[&comment], &run(&one));
    tool.done();
    let next = bench.until_sent(&send, &one);
    assert_eq!(next.session(), tool.session());
    assert!(got(&next).ends_with("One."));
}

/// A tool that starts has not said yet which conversation it is in. That one is not
/// lost, so what is sent to it waits and gets there.
#[test]
fn one_that_starts_gets_it_after_its_first_turn() {
    let mut bench = Bench::new("claude");
    std::fs::write(bench.desk.yard.home().join("quiet"), "").expect("writes");
    let first = bench.say("a.ts", 1, "x", "One.");
    let shown = bench.preview(&[&first], &new_run());
    let (one, mut tool) = bench.goes(&shown);
    let second = bench.say("a.ts", 2, "x", "Two.");
    let shown = bench.preview(&[&second], &run(&one));
    assert_eq!(
        (&shown["how"], &shown["conversation"]),
        (&json!("waits"), &Value::Null)
    );
    let send = id(&bench.send(&shown)["send"]);
    tool.fire("SessionStart", json!({"source": "startup"}));
    a_turn(&mut bench, &one, &mut tool);
    let next = bench.until_sent(&send, &one);
    assert_eq!(next.session(), tool.session());
    assert!(got(&next).ends_with("Two."));
}

/// Its program could not be started when its turn came. The click was used, so it
/// does not try again by itself.
#[test]
fn a_failed_one_needs_a_new_click() {
    let mut bench = Bench::new("claude");
    let mut other = Other::new(&mut bench);
    let (one, mut tool, comment, send) = waiting(&mut bench);
    let nothing = json!({"hook": bench.desk.yard.home().join("nothing")});
    bench.desk.app().call("test.agents", nothing);
    tool.done();
    bench.until_reason(&send, "not_taken");
    bench.desk.yard.until(&one, "parked");
    assert_eq!(bench.state(&comment), "queued");
    bench.desk.yard.waits(json!({}));
    looked(&mut bench, &mut other);
    bench.until_reason(&send, "not_taken");
    assert_eq!(bench.started(), 2);
    let gone = bench.go(&send);
    assert_eq!(gone["send"]["state"], "sent");
    assert_eq!(bench.go_refused(&send), "send_is_over");
}

/// The engine dies between the moment at which the run has the text in the database
/// and the start of its program. Both are written down at once, and the terminal
/// comes right before the program, so without one nobody got it.
#[test]
fn nothing_is_lost_and_nothing_goes_twice() {
    for (is_new, had_terminal) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut bench = Bench::new("claude");
        let comment = bench.say("a.ts", 1, "x", "One.");
        let to = match is_new {
            true => new_run(),
            false => run(&bench.done().0),
        };
        let shown = bench.preview(&[&comment], &to);
        let sent = bench.send(&shown);
        let (one, send) = (id(&sent["run"]), id(&sent["send"]));
        let _tool = Tool::of(&bench.desk.yard, &sent["run"]);
        let folder = bench.folder.clone();
        let desk = bench.desk.killed(|data| {
            // As it would be if nothing had been said about the run since then.
            let last = format!(
                "SELECT max(seq) FROM events WHERE entity_id = '{one}'
                 AND kind = 'coding_run.starting'"
            );
            let mut undo = format!(
                "DROP TRIGGER IF EXISTS events_no_delete;
                 DELETE FROM events WHERE entity_id = '{one}' AND seq > ({last});
                 UPDATE coding_run SET state = 'starting', updated_seq = ({last})
                 WHERE id = '{one}';"
            );
            if is_new {
                undo +=
                    &format!("UPDATE coding_run SET tool_session_id = NULL WHERE id = '{one}';");
            }
            if !had_terminal {
                undo += &format!(
                    "DELETE FROM terminal WHERE coding_run_id = '{one}' AND created_seq > ({last});"
                );
            }
            sql(data, &undo);
        });
        let mut bench = Bench { desk, folder };
        let started = bench.started();
        if had_terminal {
            // It may have begun, so it is not sent again. The user is told that nobody
            // knows, and can have the comments back.
            assert_eq!(bench.state(&comment), "sent", "new: {is_new}");
            let unheard = ("sent".to_owned(), Some("run_ended".to_owned()));
            assert_eq!(bench.stands(&send), unheard);
            bench.cancel(&send);
        } else {
            let reason = Some("engine_restarted".to_owned());
            assert_eq!(
                bench.stands(&send),
                ("returned_to_draft".to_owned(), reason)
            );
            assert_eq!(bench.desk.count("coding_run"), usize::from(!is_new));
        }
        assert_eq!(bench.state(&comment), "draft", "new: {is_new}");
        assert_eq!(bench.started(), started);
        let to = match is_new {
            true => new_run(),
            false => run(&one),
        };
        let (_, next) = bench.send_now(&[&comment], &to);
        assert!(got(&next).ends_with("One."));
    }
}

/// A program that ends at once has got the text. Whether it has read it, nobody
/// knows.
#[test]
fn one_that_ended_without_a_word() {
    let mut bench = Bench::new("claude");
    std::fs::write(bench.desk.yard.home().join("quiet"), "").expect("writes");
    let comment = bench.say("a.ts", 1, "x", "One.");
    let (one, mut tool) = bench.send_now(&[&comment], &new_run());
    let send = bench.comment(&comment)["send_id"].clone();
    let send = send.as_str().expect("an id").to_owned();
    assert_eq!(bench.cancel_refused(&send), "send_is_over");
    bench.desk.quit(&one, &mut tool);
    let unheard = ("sent".to_owned(), Some("run_ended".to_owned()));
    wait_for("it says so", || {
        (bench.stands(&send) == unheard).then_some(())
    });
    assert_eq!(bench.state(&comment), "sent");
    bench.cancel(&send);
    assert_eq!(bench.state(&comment), "draft");
}
