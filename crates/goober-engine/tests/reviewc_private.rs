//! What is sent back to a coding tool is for that tool and for the app. It is in no
//! event, no log and no error, and all of it can be deleted.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod review;
mod reviewc;
mod workspace;

use common::wait_for;
use handoff::{Desk, TOOLS, sent, with};
use projws::files_with;
use review::Reviews;
use reviewc::{Bench, new_run, run, sized};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

fn comments(bench: &mut Bench) -> Vec<Value> {
    let folder = bench.folder.clone();
    bench.desk.app().comments(&folder)
}

/// Neither when it goes, nor when it waits, nor when it is refused.
#[test]
fn review_send_ids_only() {
    for tool in TOOLS {
        let mut bench = Bench::of(Desk::tracing(tool));
        let all: [Canary; 5] = std::array::from_fn(|_| Canary::new());
        let [path, line, body, note, other] = &all;
        let word = &body.0;
        let first = bench.say(&path.0, 1, &line.0, word);
        let shown = bench.preview(&[&first], &new_run());

        let mut failures = Vec::new();
        let mut fails = |bench: &mut Bench, method: &str, params: Value| {
            let answer = bench.desk.app().ask(method, params);
            assert!(!answer["error"].is_null(), "{method}: {answer}");
            failures.push(answer["error"].to_string());
        };
        let params = bench.params(&[&first], &new_run());
        for wrong in [
            json!({ "workspace_id": word }),
            json!({ "what": word }),
            json!({"what": {"kind": word}}),
            json!({"what": {"kind": "comments", "ids": [word]}}),
            json!({"what": {"kind": "note", "text": word, "more": word}}),
            json!({"what": {"kind": "note", "text": word.repeat(20_000)}}),
            json!({ "to": word }),
            json!({"to": {"kind": word, "more": word}}),
            json!({"to": {"kind": "run", "run_id": word}}),
            json!({"to": {"kind": "new_run", "tool": word}}),
            json!({ "more": word }),
        ] {
            fails(&mut bench, "review.preview", with(params.clone(), wrong));
        }
        for method in ["review.send", "review.copied"] {
            for wrong in [json!({ "preview_id": word }), json!({ "text": word })] {
                let whole = with(sized(&shown), wrong);
                fails(&mut bench, method, whole);
            }
        }
        for method in ["review.send_now", "review.cancel"] {
            fails(
                &mut bench,
                method,
                json!({"id": word, "cols": 80, "rows": 24}),
            );
            fails(&mut bench, method, json!({ "id": word }));
        }
        for failure in &failures {
            assert!(!failure.contains("\"internal\""), "{failure}");
            for canary in &all {
                assert!(!canary.is_in(failure.as_bytes()), "{failure}");
            }
        }

        // One that goes, one that waits, and one that is copied.
        let (one, mut got) = bench.goes(&shown);
        for canary in [path, line, body] {
            assert!(canary.is_in(sent(&got).as_bytes()), "the tool is told");
        }
        if tool == "claude" {
            bench.desk.yard.until(&one, "working");
            let waits = bench.note(&note.0, &run(&one));
            let waits = bench.preview_of(waits);
            let answer = bench.send(&waits);
            assert_eq!(answer["send"]["note"], note.0.as_str(), "its user has it");
            bench.cancel(&id(&answer["send"]));
        }
        let second = bench.say("a.ts", 1, "x", &other.0);
        let shown = bench.preview(&[&second], &run(&one));
        let copied = json!({"preview_id": shown["preview_id"]});
        bench.desk.app().value("review.copied", copied);
        bench.desk.quit(&one, &mut got);

        let events = "SELECT kind || entity_id || payload FROM events";
        for event in bench.desk.app().query(events).iter().flatten() {
            for canary in &all {
                assert!(!canary.is_in(event.as_bytes()), "{event}");
            }
        }
        let log = bench.desk.yard.scene.engine.log();
        assert!(log.contains("review.send"), "the log was on");
        for canary in &all {
            assert!(!canary.is_in(log.as_bytes()), "the log has some of it");
        }
    }
}

/// With a comment goes every text in which it was sent, to a new run and to one that
/// there was. Who got it still has it.
#[test]
fn review_purge_brief() {
    let mut bench = Bench::new("claude");
    let all: [Canary; 5] = std::array::from_fn(|_| Canary::new());
    let [path, line, body, other, later] = &all;
    let first = bench.say(&path.0, 1, &line.0, &body.0);
    let second = bench.say("b.ts", 1, "x", &other.0);
    let (one, mut got) = bench.send_now(&[&first, &second], &new_run());
    bench.desk.yard.until(&one, "working");
    got.done();
    bench.until(&first, "answered");
    let third = bench.say("c.ts", 1, "x", &later.0);
    let (_, _next) = bench.send_now(&[&third], &run(&one));

    let purge = |bench: &mut Bench, comment: &str| {
        let purged = json!({ "id": comment });
        let purged = bench.desk.app().value("review.delete", purged);
        assert_eq!(purged["finished"], true, "{purged}");
    };
    let has = |bench: &Bench, words: &[&Canary]| {
        !files_with(&bench.desk.yard.scene.engine, words).is_empty()
    };
    assert!(has(&bench, &[path]) && has(&bench, &[later]));
    purge(&mut bench, &first);
    assert!(!has(&bench, &[path, line, body]));
    assert!(has(&bench, &[other]), "a comment of its own");
    purge(&mut bench, &third);
    assert!(!has(&bench, &[later]));
    let left = comments(&mut bench);
    assert_eq!(review::bodies(&left), [other.0.as_str()]);
    assert_eq!(left[0]["state"], "answered");
    assert_eq!(bench.desk.app().call("test.rebuild", json!({})), true);
}

/// What was sent of a comment stays until that is deleted. That finds it also when the
/// engine has died right after it had started a program with it.
#[test]
fn review_purge_after_a_crash() {
    let mut bench = Bench::new("claude");
    let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
    let [path, line, body] = &all;
    let (one, _tool) = bench.done();
    let comment = bench.say(&path.0, 1, &line.0, &body.0);
    bench.send_now(&[&comment], &run(&one));
    let mut bench = bench.next_engine(true);
    assert_eq!(bench.state(&comment), "sent");
    let every: Vec<_> = all.iter().collect();
    assert!(!files_with(&bench.desk.yard.scene.engine, &every).is_empty());
    let purged = json!({ "id": comment });
    let purged = bench.desk.app().value("review.delete", purged);
    assert_eq!(purged["finished"], true, "{purged}");
    assert_eq!(files_with(&bench.desk.yard.scene.engine, &every), [""; 0]);
}

/// Everything goes with the project: what was sent, what came back and what waits,
/// and that does not go to its tool any more.
#[test]
fn review_purge_with_what_waits() {
    let mut bench = Bench::new("claude");
    let all: [Canary; 5] = std::array::from_fn(|_| Canary::new());
    let [body, note, returned, waits, line] = &all;
    // A note that a new run began with, and one that came back from the last engine.
    let params = bench.note(&note.0, &new_run());
    let shown = bench.preview_of(params);
    let (one, _got) = bench.goes(&shown);
    bench.desk.yard.until(&one, "working");
    let params = bench.note(&returned.0, &run(&one));
    let shown = bench.preview_of(params);
    bench.send(&shown);
    let mut bench = bench.next_engine(true);
    let mut tool = bench.desk.yard.resume(&one, json!({}));
    bench.desk.yard.until(&one, "idle");
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    let first = bench.say("a.ts", 1, &line.0, &body.0);
    let second = bench.say("a.ts", 2, "x", &waits.0);
    let shown = bench.preview(&[&first], &run(&one));
    let copied = json!({"preview_id": shown["preview_id"]});
    bench.desk.app().value("review.copied", copied);
    let send = bench.waits(&[&second], &run(&one));

    let project = json!({"id": bench.desk.project});
    let started = bench.started();
    bench.desk.app().value("project.close", project.clone());
    let purged = bench.desk.app().value("project.purge", project);
    assert_eq!(purged["finished"], true, "{purged}");
    wait_for("nothing waits any more", || {
        (bench.stands(&send).0 == "cancelled").then_some(())
    });
    tool.done();
    bench.desk.yard.until(&one, "done");
    let every: Vec<_> = all.iter().collect();
    assert_eq!(files_with(&bench.desk.yard.scene.engine, &every), [""; 0]);
    assert_eq!(bench.started(), started);
    assert_eq!(bench.desk.yard.get(&one)["state"], "done");
}

/// A project that is closed meanwhile gets nothing that would start its tool again.
#[test]
fn a_closed_project_gets_nothing() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let send = bench.waits(&[&comment], &run(&one));
    let project = json!({"id": bench.desk.project});
    bench.desk.app().value("project.close", project.clone());
    tool.done();
    bench.desk.yard.until(&one, "done");
    bench.until_reason(&send, "not_taken");
    assert_eq!(bench.started(), 1);
    assert_eq!(bench.state(&comment), "queued");
    let params = bench.params(&[&comment], &run(&one));
    bench.cancel(&send);
    let shown = bench.preview_of(params);
    assert_eq!(bench.send_refused(&shown), "project_closed");
    assert_eq!(bench.state(&comment), "draft");
}
