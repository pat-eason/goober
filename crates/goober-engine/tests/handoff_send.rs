//! A plan for a coding tool that is open already: it gets exactly what the user was
//! shown, now or when it has finished, and no other one ever gets it.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod review;
mod reviewc;
mod workspace;

use std::fs;

use agents::Tool;
use common::wait_for;
use handoff::{Desk, confirmed, ids, sql, start, text, with};
use projws::{files_with, git};
use reviewc::{Bench, got, run};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

const BRIEF: &str = "Add a button that exports the list.";
const ELSEWHERE: &str = "0e0e0e0e-0e0e-4e0e-8e0e-0e0e0e0e0e0e";

/// What `handoff.confirm` takes to send it to this run.
fn to(shown: &Value, run: &str) -> Value {
    with(start(shown), json!({ "send_to": run }))
}

/// The answer, whatever it is.
fn ask(bench: &mut Bench, shown: &Value, run: &str) -> Value {
    let params = to(shown, run);
    bench.desk.app().value("handoff.confirm", params)
}

/// It is sent to this run. Gives the send.
fn send(bench: &mut Bench, shown: &Value, run: &str) -> Value {
    let answer = ask(bench, shown, run);
    assert_eq!(answer["outcome"], "sent", "{answer}");
    assert_eq!(answer["send"]["run_id"], run);
    assert_eq!(answer["run"]["id"], run, "and to no other");
    assert_eq!(answer["send"]["source"], "handoff");
    assert_eq!(answer["send"]["plan_session_id"], bench.desk.session);
    answer
}

/// It goes at once. Gives the id of the send and the tool that has got it.
fn goes(bench: &mut Bench, shown: &Value, run: &str) -> (String, Tool) {
    let answer = send(bench, shown, run);
    assert_eq!(answer["send"]["state"], "sent", "{answer}");
    let tool = Tool::of(&bench.desk.yard, &answer["run"]);
    assert_eq!(got(&tool), text(&shown["text"]), "to the letter");
    (id(&answer["send"]), tool)
}

/// It waits. Gives the id of the send.
fn waits(bench: &mut Bench, shown: &Value, run: &str) -> String {
    let answer = send(bench, shown, run);
    assert_eq!(answer["send"]["state"], "queued", "{answer}");
    id(&answer["send"])
}

/// Nothing is sent, because the run is not what the user was shown.
fn is_not_there(bench: &mut Bench, shown: &Value, run: &str) {
    is_changed(bench, shown, run, "preview_stale", &["open"]);
}

fn is_changed(bench: &mut Bench, shown: &Value, run: &str, code: &str, what: &[&str]) {
    let answer = ask(bench, shown, run);
    let expected = json!({"outcome": "changed", "code": code, "what": what});
    assert_eq!(answer, expected);
    let again = to(shown, run);
    let again = bench.desk.app().code("handoff.confirm", again);
    assert_eq!(again, "preview_over", "and once only");
    nothing_was_sent(bench);
}

fn nothing_was_sent(bench: &mut Bench) {
    for table in [
        "review_send",
        "task_kickoff",
        "task_asked",
        "decision_asked",
    ] {
        assert_eq!(bench.desk.count(table), 0, "{table}");
    }
}

/// How the run is shown beside the text.
fn open(shown: &Value) -> [&Value; 4] {
    ["how", "reason", "by_hand", "can_send"].map(|name| &shown["open"][name])
}

fn can(how: &str) -> [Value; 4] {
    [json!(how), Value::Null, Value::Null, json!(true)]
}

fn sends(bench: &mut Bench) -> Vec<Value> {
    let session = json!({"id": bench.desk.session});
    let sends = bench.desk.app().value("handoff.sends", session);
    sends["items"].as_array().expect("a list").clone()
}

/// What the run has got of the plans, the last one first.
fn sent_later(bench: &mut Bench, run: &str) -> Vec<Value> {
    let of_run = bench.desk.app().value("tasks.of_run", json!({ "id": run }));
    of_run["sent"].as_array().expect("a list").clone()
}

fn is_whole(bench: &mut Bench) {
    assert_eq!(bench.desk.app().call("test.rebuild", json!({})), true);
}

/// The user has made the project with the tool open in it and has not used it yet.
#[test]
fn a_tool_that_was_never_used_begins_with_it() {
    let mut bench = Bench::new("claude");
    let (one, tool) = bench.open();
    let task = bench.desk.add_task("Export");
    let shown = {
        let confirmation = bench.desk.confirm_tasks();
        bench.desk.preview_tasks(BRIEF, &confirmation)
    };
    assert_eq!(shown["open"]["run"]["id"], one.as_str());
    assert_eq!(open(&shown), can("now").each_ref());
    assert_eq!(shown["open"]["begins"], true);
    assert_eq!(shown["open"]["is_one_of_several"], false);
    assert_eq!(shown["running"], Value::Null);
    nothing_was_sent(&mut bench);

    let before = tool.session();
    let (send, next) = goes(&mut bench, &shown, &one);
    let argv = next.argv();
    assert_eq!(argv[2], "--session-id", "there is nothing to go on with");
    assert_ne!(argv[3], before);
    assert_eq!(bench.started(), 2, "in place of the first");
    assert_eq!(bench.desk.count("coding_run"), 1);
    let typed = json!({"id": next.terminal});
    let typed = bench.desk.app().call("test.terminal", typed);
    assert_eq!(typed["input_bytes"], 0, "nobody has typed anything");

    // It was asked for the task, and what it has got can be read.
    assert_eq!(bench.desk.task(&task)["state"], "asked");
    let sent = sent_later(&mut bench, &one);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["send_id"], send.as_str());
    assert_eq!(sent[0]["session_id"], bench.desk.session.as_str());
    let kickoff = &sent[0]["kickoff"];
    assert_eq!(kickoff["text"], shown["text"]);
    assert_eq!(kickoff["start"], "started");
    assert_eq!(ids(&kickoff["tasks"]), [id(&task)]);
    assert_eq!(
        bench.desk.of_run(&one),
        Value::Null,
        "it began with nothing"
    );
    is_whole(&mut bench);
}

/// One that has done something goes on in its conversation. The next plan can go to it
/// as well, and both can be read afterwards.
#[test]
fn a_tool_that_has_nothing_to_do_goes_on_with_it() {
    let mut bench = Bench::new("claude");
    let (one, tool) = bench.done();
    let decision = bench
        .desk
        .ask("Which color?", &["Green like a bean", "Blue"]);
    bench.desk.choose(&decision, 1);
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(open(&shown), can("now").each_ref());
    assert_eq!(shown["open"]["begins"], false);
    let (first, mut next) = goes(&mut bench, &shown, &one);
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), tool.session()]);
    bench.desk.yard.until(&one, "working");
    next.done();
    bench.desk.yard.until(&one, "done");

    let of_run = |bench: &mut Bench| {
        let of_run = json!({ "id": one });
        bench.desk.app().value("decisions.of_run", of_run)
    };
    let decisions = of_run(&mut bench);
    assert_eq!(decisions["decisions"], json!([]), "it began without");
    assert_eq!(decisions["sent"][0]["send_id"], first.as_str());
    assert_eq!(decisions["sent"][0]["start"], "started");
    let given = &decisions["sent"][0]["decisions"];
    assert_eq!(given.as_array().map(Vec::len), Some(1));

    let task = bench.desk.add_task("Import");
    let confirmation = bench.desk.confirm_tasks();
    let again = bench
        .desk
        .preview_tasks("And the other way.", &confirmation);
    let (second, _) = goes(&mut bench, &again, &one);
    let sent = sent_later(&mut bench, &one);
    let order: Vec<_> = sent.iter().map(|it| text(&it["send_id"])).collect();
    assert_eq!(order, [second.clone(), first.clone()], "the last one first");
    let texts: Vec<_> = sent.iter().map(|it| &it["kickoff"]["text"]).collect();
    assert_eq!(texts, [&again["text"], &shown["text"]]);
    let listed: Vec<_> = sends(&mut bench).iter().map(|it| id(&it["send"])).collect();
    assert_eq!(listed, [second.clone(), first]);
    assert_eq!(of_run(&mut bench)["sent"].as_array().map(Vec::len), Some(2));
    assert_eq!(bench.desk.task(&task)["state"], "asked");
    let where_it_was = format!("task_asked WHERE send_id = '{second}'");
    assert_eq!(bench.desk.count(&where_it_was), 1);
    assert_eq!(bench.desk.count("coding_run"), 1);
    is_whole(&mut bench);
}

/// A run that began with a plan and gets another one keeps the first as what it was
/// started with.
#[test]
fn what_it_began_with_stays() {
    let mut bench = Bench::new("claude");
    let shown = bench.desk.preview("The first.");
    let (begun, mut tool) = bench.desk.begin(&shown);
    let one = id(&begun["run"]);
    bench.desk.yard.until(&one, "working");
    tool.done();
    bench.desk.yard.until(&one, "done");
    let again = bench.desk.preview("The second.");
    goes(&mut bench, &again, &one);
    assert_eq!(bench.desk.of_run(&one)["text"], shown["text"]);
    let sent = sent_later(&mut bench, &one);
    assert_eq!(sent[0]["kickoff"]["text"], again["text"]);
    is_whole(&mut bench);
}

/// While it is at work the text waits. Nothing was asked for yet, and it can be taken
/// back.
#[test]
fn it_waits_for_one_that_is_at_work() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    assert_eq!(open(&shown), can("waits").each_ref());
    assert_eq!(shown["running"]["run"]["id"], one.as_str());

    let send = waits(&mut bench, &shown, &one);
    assert_eq!(bench.started(), 1);
    assert_eq!(bench.desk.task(&task)["state"], "open");
    assert_eq!(bench.desk.count("task_asked"), 0);
    assert!(sent_later(&mut bench, &one).is_empty(), "it has nothing");
    let listed = sends(&mut bench);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["send"]["state"], "queued");
    assert_eq!(listed[0]["run"]["id"], one.as_str());
    assert_eq!(listed[0]["plan_changed"], false);
    assert_eq!(listed[0]["text"], shown["text"], "it can be read again");
    let folder = json!({"workspace_id": bench.folder});
    let list = bench.desk.app().value("review.list", folder);
    assert_eq!(id(&list["sends"][0]), send, "and with what waits there");

    // What was agreed to is used, and there is one at a time.
    let tasks = json!({"tasks": confirmed(&confirmation)});
    let params = with(bench.desk.params(BRIEF), tasks);
    let used = bench.desk.preview_refused(params);
    assert_eq!(used, "preview_over");
    let another = json!({"tasks": handoff::without(&[&task])});
    let another = with(bench.desk.params("Another."), another);
    let another = bench.desk.preview_with(another);
    let refused = bench.desk.app().code("handoff.confirm", to(&another, &one));
    assert_eq!(refused, "handoff_waits");
    assert_eq!(bench.desk.count("review_send"), 1);

    tool.done();
    let next = bench.until_sent(&send, &one);
    assert_eq!(got(&next), text(&shown["text"]));
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), tool.session()]);
    wait_for("the task is asked for", || {
        (bench.desk.task(&task)["state"] == "asked").then_some(())
    });
    assert_eq!(sent_later(&mut bench, &one).len(), 1);
    is_whole(&mut bench);
}

/// Nor is a new build started with it, also when there is nothing in it that could be used
/// up: it would be built twice.
#[test]
fn what_waits_is_not_started_as_well() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let shown = bench.desk.preview(BRIEF);
    let send = waits(&mut bench, &shown, &one);
    // It is not at work any more, so that is not what is in the way.
    tool.fire("Interrupt", json!({}));
    bench.until_reason(&send, "interrupted");
    let again = bench.desk.preview(BRIEF);
    assert_eq!(bench.desk.confirm_refused(&again), "handoff_waits");
    assert_eq!(bench.desk.count("coding_run"), 1);
    assert_eq!(bench.started(), 1);
    bench.until_reason(&send, "interrupted");

    bench.cancel(&send);
    let again = bench.desk.preview(BRIEF);
    let (_, next) = bench.desk.begin(&again);
    assert_eq!(got(&next), text(&shown["text"]));
    is_whole(&mut bench);
}

#[test]
fn what_was_taken_back_does_not_go() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    let send = waits(&mut bench, &shown, &one);
    assert_eq!(bench.cancel(&send)["state"], "cancelled");
    assert!(sends(&mut bench).is_empty());
    for table in ["task_kickoff", "task_asked", "decision_asked"] {
        assert_eq!(bench.desk.count(table), 0, "{table}");
    }
    let texts = "content WHERE kind IN ('brief', 'rendered_send') AND body IS NOT NULL";
    assert_eq!(bench.desk.count(texts), 0);
    assert_eq!(bench.desk.task(&task)["state"], "open");

    // The next comment that waits goes first, so this one would have gone.
    let comment = bench.say("a.ts", 1, "x", "One.");
    let later = bench.waits(&[&comment], &run(&one));
    tool.done();
    let mut next = bench.until_sent(&later, &one);
    assert!(got(&next).ends_with("One."));
    bench.desk.yard.until(&one, "working");
    next.done();
    bench.until(&comment, "answered");
    assert_eq!(bench.started(), 2);
    assert_eq!(bench.desk.task(&task)["state"], "open");

    // The tasks have to be confirmed again, and then it can go.
    let confirmation = bench.desk.confirm_tasks();
    bench.desk.yard.until(&one, "done");
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    goes(&mut bench, &shown, &one);
    assert_eq!(bench.desk.task(&task)["state"], "asked");
    is_whole(&mut bench);
}

/// What the user has seen is what goes, also when the plan is another one by then. They
/// are told, and can take it back.
#[test]
fn the_plan_changes_while_it_waits() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    let send = waits(&mut bench, &shown, &one);
    let changed = |bench: &mut Bench| sends(bench)[0]["plan_changed"].clone();
    assert_eq!(changed(&mut bench), false);
    let task = bench.desk.task(&task);
    bench.desk.edit_task(&task, "Export as a table");
    assert_eq!(changed(&mut bench), true);

    tool.done();
    let next = bench.until_sent(&send, &one);
    assert_eq!(got(&next), text(&shown["text"]));
    // It was asked for the task as it was. The one there is now is still open.
    let asked = "task_asked WHERE revision = 1";
    wait_for("it is asked for", || {
        (bench.desk.count(asked) == 1).then_some(())
    });
    assert_eq!(bench.desk.task(&task)["state"], "open");
    assert_eq!(changed(&mut bench), false, "it has gone");
    is_whole(&mut bench);
}

/// Something new counts, and what is not in this plan does not.
#[test]
fn what_counts_as_another_plan() {
    type Change = fn(&mut Bench);
    let changes: [(&str, Change, bool); 4] = [
        (
            "a new task",
            |bench| {
                bench.desk.add_task("Import");
            },
            true,
        ),
        (
            "a new decision",
            |bench| {
                bench.desk.ask("Which color?", &["Green", "Blue"]);
            },
            true,
        ),
        (
            "a task of another plan",
            |bench| {
                let project = bench.desk.project.clone();
                let other = handoff::session(bench.desk.app(), &project);
                let own = std::mem::replace(&mut bench.desk.session, other);
                bench.desk.add_task("Something else");
                bench.desk.session = own;
            },
            false,
        ),
        (
            "a comment",
            |bench| {
                bench.say("a.ts", 1, "x", "One.");
            },
            false,
        ),
    ];
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.at_work();
    for (name, change, counts) in changes {
        let open: Vec<_> = {
            let params = bench.desk.params(BRIEF);
            let answer = bench.desk.ask_preview(params);
            match answer["outcome"] == "tasks_open" {
                true => ids(&answer["open"]),
                false => Vec::new(),
            }
        };
        let tasks = match open.is_empty() {
            true => json!({"kind": "none"}),
            false => json!({"kind": "without_open", "task_ids": open}),
        };
        let params = with(bench.desk.params(BRIEF), json!({ "tasks": tasks }));
        let shown = bench.desk.preview_with(params);
        let send = waits(&mut bench, &shown, &one);
        assert_eq!(sends(&mut bench)[0]["plan_changed"], false, "{name}");
        change(&mut bench);
        assert_eq!(sends(&mut bench)[0]["plan_changed"], counts, "{name}");
        bench.cancel(&send);
    }
}

/// The document that is the brief is written down by its version, and that one goes.
#[test]
fn a_newer_document_while_it_waits() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let params = json!({
        "session_id": bench.desk.session, "title": "Beans", "text": "Water the beans.\n",
    });
    let document = bench.desk.app().value("docs.create", params);
    let source = json!({"kind": "document", "id": document["id"]});
    let params = with(bench.desk.params(""), json!({ "brief_source": source }));
    let shown = bench.desk.preview_with(params);
    let send = waits(&mut bench, &shown, &one);
    let save = json!({"id": document["id"], "base_version": 1, "text": "Water the peas.\n"});
    bench.desk.app().value("docs.save", save);
    assert_eq!(sends(&mut bench)[0]["plan_changed"], true);
    tool.done();
    let next = bench.until_sent(&send, &one);
    assert_eq!(got(&next), text(&shown["text"]));
    let sent = sent_later(&mut bench, &one);
    let kickoff = &sent[0]["kickoff"];
    assert_eq!(kickoff["text"], shown["text"], "it is read as it was");
    assert_eq!(kickoff["document"]["version"], 1);
    is_whole(&mut bench);
}

/// It asks the user something, or something went wrong. They have to see that first.
#[test]
fn nothing_goes_over_a_question() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let before = bench.desk.preview(BRIEF);
    assert_eq!(open(&before), can("waits").each_ref());
    tool.asks("rm x");
    bench.desk.yard.until(&one, "needs_you");
    let shown = bench.desk.preview(BRIEF);
    let expected = [
        &json!("waits"),
        &json!("needs_you"),
        &Value::Null,
        &json!(false),
    ];
    assert_eq!(open(&shown), expected);
    is_not_there(&mut bench, &shown, &one);
    // The question can also come after they have seen the text.
    is_not_there(&mut bench, &before, &one);

    tool.fire("PostToolUse", json!({"tool_name": "Bash"}));
    bench.desk.yard.until(&one, "working");
    tool.fire("StopFailure", json!({"error": "rate_limit"}));
    bench.desk.yard.until(&one, "errored");
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(
        open(&shown)[1..],
        [&json!("errored"), &Value::Null, &json!(false)]
    );
    is_not_there(&mut bench, &shown, &one);
    assert_eq!(bench.started(), 1);

    // Another one can be started beside it, as before.
    let shown = bench.desk.preview(BRIEF);
    bench.desk.begin(&shown);
    assert_eq!(bench.started(), 2);
}

/// The user has broken it off. It has nothing to do, and they are the one who clicks.
#[test]
fn one_that_was_broken_off_gets_it() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    tool.fire("Interrupt", json!({}));
    bench.desk.yard.until(&one, "idle");
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(shown["open"]["can_send"], true);
    assert_eq!(shown["open"]["how"], "now");
    let (_, next) = goes(&mut bench, &shown, &one);
    assert_eq!(next.argv()[2..4], ["--resume".to_owned(), tool.session()]);
}

/// The one that was used last, and while one is at work that one or none.
#[test]
fn of_several_the_one_that_was_used_last() {
    let mut bench = Bench::new("claude");
    let (first, mut one) = bench.done();
    let (second, mut two) = bench.done();
    let offered = |bench: &mut Bench| {
        let shown = bench.desk.preview(BRIEF);
        assert_eq!(shown["open"]["is_one_of_several"], true);
        (text(&shown["open"]["run"]["id"]), shown)
    };
    let (run, stale) = offered(&mut bench);
    assert_eq!(run, second);
    one.prompted();
    bench.desk.yard.until(&first, "working");
    let (run, shown) = offered(&mut bench);
    assert_eq!((&run, open(&shown)), (&first, can("waits").each_ref()));
    // The other one was shown before, and nothing goes while this one writes here.
    let answer = ask(&mut bench, &stale, &second);
    assert_eq!(answer["outcome"], "build_in_progress", "{answer}");
    assert_eq!(answer["run"]["id"], first.as_str());
    nothing_was_sent(&mut bench);
    one.done();
    bench.desk.yard.until(&first, "done");
    let (run, shown) = offered(&mut bench);
    assert_eq!(run, first);

    // An id is taken only when it is the one that was shown.
    is_not_there(&mut bench, &shown, &second);
    let shown = bench.desk.preview(BRIEF);
    is_not_there(&mut bench, &shown, "nothing");

    // One with an error is not offered while another one can take it.
    two.fire("StopFailure", json!({"error": "rate_limit"}));
    bench.desk.yard.until(&second, "errored");
    let (run, shown) = offered(&mut bench);
    assert_eq!(run, first);
    goes(&mut bench, &shown, &first);
    assert_eq!(bench.desk.yard.get(&second)["state"], "errored");
}

/// Only this tool, in exactly this folder of this project.
#[test]
fn others_are_not_offered() {
    let mut bench = Bench::new("claude");
    // In another project.
    let (project, _) = bench.desk.yard.another("other");
    let params = json!({"project_id": project, "cols": 80, "rows": 24});
    let other = bench.desk.app().value("coding_run.start", params);
    bench.desk.yard.until(&id(&other), "idle");
    assert_eq!(bench.desk.preview(BRIEF)["open"], Value::Null);
    // In a part of the folder.
    let part = bench.desk.folder.join("part");
    fs::create_dir(&part).expect("makes it");
    let (inside, mut tool) = bench.desk.yard.start(json!({ "folder": part }));
    bench.desk.yard.until(&inside, "idle");
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(shown["open"], Value::Null);
    is_not_there(&mut bench, &shown, &inside);
    // It writes in the folder, so it is in the way, and still it gets nothing.
    tool.prompted();
    bench.desk.yard.until(&inside, "working");
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(shown["running"]["run"]["id"], inside.as_str());
    assert_eq!(shown["open"], Value::Null);
    is_not_there(&mut bench, &shown, &inside);
}

/// The other tool is open here, and this plan is for this one.
#[test]
fn another_tool_is_not_offered() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let codex = bench.desk.yard.home().join("bin").join("codex");
    codex::install(&codex);
    let params = with(bench.desk.params(BRIEF), json!({"tool": "codex"}));
    let shown = bench.desk.preview_with(params);
    assert_eq!(shown["tool"]["id"], "codex");
    assert_eq!(shown["open"], Value::Null);
    is_not_there(&mut bench, &shown, &one);
}

/// Its program could not go on without what the user did there, so Goober does not end it.
#[test]
fn codex_is_only_shown() {
    let mut bench = Bench::new("codex");
    let (one, _tool) = bench.open();
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(shown["open"]["run"]["id"], one.as_str());
    let expected = [
        &json!("by_hand"),
        &Value::Null,
        &json!("cannot_park"),
        &json!(false),
    ];
    assert_eq!(open(&shown), expected);
    is_not_there(&mut bench, &shown, &one);
    assert_eq!(bench.desk.yard.get(&one)["state"], "idle");
    let shown = bench.desk.preview(BRIEF);
    bench.desk.begin(&shown);
}

fn goes_elsewhere(bench: &mut Bench, run: &str, tool: &mut Tool) {
    tool.order(json!({"session": ELSEWHERE}));
    tool.fire("SessionStart", json!({"source": "clear"}));
    let stored = format!("coding_run WHERE id = '{run}' AND tool_session_id = '{ELSEWHERE}'");
    wait_for("it is in the other one", || {
        (bench.desk.count(&stored) == 1).then_some(())
    });
}

/// What the user was shown is a conversation, and not whatever the tool is in later.
#[test]
fn another_conversation_does_not_get_it() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.done();
    let shown = bench.desk.preview(BRIEF);
    goes_elsewhere(&mut bench, &one, &mut tool);
    is_not_there(&mut bench, &shown, &one);
    assert_eq!(bench.started(), 1);
}

#[test]
fn another_conversation_while_it_waits() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    let send = waits(&mut bench, &shown, &one);
    goes_elsewhere(&mut bench, &one, &mut tool);
    is_returned(&mut bench, &send, "conversation_changed");
    assert_eq!(bench.desk.task(&task)["state"], "open");
    assert_eq!(bench.started(), 1);
    is_whole(&mut bench);
}

/// The path of the project leads to another folder by then. Nothing is started there, and
/// the tool that works in the first one is not ended for it.
#[test]
fn another_folder_while_it_waits() {
    for is_link in [true, false] {
        let mut bench = Bench::new("claude");
        let (one, mut tool) = bench.at_work();
        let task = bench.desk.add_task("Export");
        let confirmation = bench.desk.confirm_tasks();
        let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
        let send = waits(&mut bench, &shown, &one);
        let put_back = bench.replace_folder(is_link);
        tool.done();
        bench.is_not_for_that_folder(&send, &one);
        assert_eq!(bench.desk.task(&task)["state"], "open");
        assert_eq!(bench.desk.count("task_asked"), 0);
        assert_eq!(sends(&mut bench)[0]["send"]["reason"], "folder_changed");

        put_back();
        let gone = bench.go(&send);
        assert_eq!(gone["send"]["state"], "sent", "{gone}");
        let next = Tool::of(&bench.desk.yard, &gone["run"]);
        assert_eq!(got(&next), text(&shown["text"]));
        assert_eq!(next.call["cwd"], json!(bench.desk.folder));
        is_whole(&mut bench);
    }
}

/// The start looks once more, because this is after the tool was found to be in its folder.
#[test]
fn another_folder_while_the_program_ends() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let shown = bench.desk.preview(BRIEF);
    let send = waits(&mut bench, &shown, &one);
    let put_back = bench.replace_folder_at_its_end(&mut tool, false);
    tool.done();
    bench.until_reason(&send, "folder_changed");
    assert_eq!(bench.desk.yard.get(&one)["state"], "parked");
    assert_eq!(bench.started(), 1);
    put_back();
    let gone = bench.go(&send);
    assert_eq!(gone["send"]["state"], "sent", "{gone}");
    let next = Tool::of(&bench.desk.yard, &gone["run"]);
    assert_eq!(got(&next), text(&shown["text"]));
    is_whole(&mut bench);
}

/// It did not go, says why, and nothing is left of it that says that somebody was asked.
fn is_returned(bench: &mut Bench, send: &str, why: &str) {
    let returned = ("returned_to_draft".to_owned(), Some(why.to_owned()));
    wait_for("it comes back", || {
        (bench.stands(send) == returned).then_some(())
    });
    assert_eq!(bench.go_refused(send), "send_is_over");
    for table in ["task_kickoff", "task_asked", "decision_asked"] {
        assert_eq!(bench.desk.count(table), 0, "{table}");
    }
    let texts = "content WHERE kind IN ('brief', 'rendered_send') AND body IS NOT NULL";
    assert_eq!(bench.desk.count(texts), 0, "the app has the user's words");
    let listed = sends(bench);
    assert_eq!(id(&listed[0]["send"]), send);
    assert_eq!(listed[0]["send"]["reason"], why);
    assert_eq!(listed[0]["text"], Value::Null);
    let run = text(&listed[0]["run"]["id"]);
    assert!(sent_later(bench, &run).is_empty());
}

/// Its program has ended since the user was shown it.
#[test]
fn one_that_has_ended_does_not_get_it() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.done();
    let shown = bench.desk.preview(BRIEF);
    bench.desk.quit(&one, &mut tool);
    is_not_there(&mut bench, &shown, &one);
    assert_eq!(bench.desk.preview(BRIEF)["open"], Value::Null);
    assert_eq!(bench.started(), 1);
}

/// It has ended, begun something or finished it between the text and the click. Only
/// the first is in the way.
#[test]
fn what_it_does_only_says_when() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.done();
    let shown = bench.desk.preview(BRIEF);
    tool.prompted();
    bench.desk.yard.until(&one, "working");
    let send = waits(&mut bench, &shown, &one);
    bench.cancel(&send);
    let shown = bench.desk.preview(BRIEF);
    assert_eq!(open(&shown), can("waits").each_ref());
    tool.done();
    bench.desk.yard.until(&one, "done");
    goes(&mut bench, &shown, &one);
}

/// Everything that a start looks at is looked at here as well.
#[test]
fn a_changed_plan_is_not_sent() {
    let desk = Desk::in_checkout("claude");
    let mut bench = Bench::of(desk);
    let (one, _tool) = bench.done();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    bench.desk.edit_task(&task, "Export as a table");
    is_changed(&mut bench, &shown, &one, "tasks_changed", &["tasks"]);

    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    git(&bench.desk.folder.clone(), &["switch", "-q", "-c", "other"]);
    is_changed(&mut bench, &shown, &one, "preview_stale", &["branch"]);

    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    let version = bench.desk.yard.home().join("version");
    fs::write(version, "2.2.0 (Claude Code)\n").expect("writes");
    is_changed(&mut bench, &shown, &one, "preview_stale", &["tool"]);
    assert_eq!(bench.started(), 1);
}

/// The next engine sends nothing by itself, however the last one ended.
#[test]
fn a_yes_ends_with_the_engine() {
    for killed in [false, true] {
        let mut bench = Bench::new("claude");
        let (one, _tool) = bench.at_work();
        let task = bench.desk.add_task("Export");
        let confirmation = bench.desk.confirm_tasks();
        let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
        let send = waits(&mut bench, &shown, &one);
        let mut bench = bench.next_engine(killed);
        is_returned(&mut bench, &send, "engine_restarted");
        assert_eq!(bench.desk.task(&task)["state"], "open");
        assert_eq!(bench.started(), 1);
        is_whole(&mut bench);
    }
}

/// The program could not be started again. The run was ended for it, and the tasks are
/// as they were.
#[test]
fn one_that_cannot_go_on() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    let nothing = json!({"hook": bench.desk.yard.home().join("nothing")});
    bench.desk.app().call("test.agents", nothing);
    bench.desk.app().code("handoff.confirm", to(&shown, &one));
    assert!(
        sends(&mut bench).is_empty(),
        "the user has heard it at once"
    );
    for table in ["task_kickoff", "task_asked"] {
        assert_eq!(bench.desk.count(table), 0, "{table}");
    }
    assert_eq!(bench.desk.task(&task)["state"], "open");
    is_whole(&mut bench);
}

/// The same when it was at work: then it waits until the user says it once more.
#[test]
fn one_that_cannot_go_on_later() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let task = bench.desk.add_task("Export");
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(BRIEF, &confirmation);
    let send = waits(&mut bench, &shown, &one);
    let nothing = json!({"hook": bench.desk.yard.home().join("nothing")});
    bench.desk.app().call("test.agents", nothing);
    tool.done();
    bench.until_reason(&send, "not_taken");
    assert_eq!(bench.desk.count("task_asked"), 0);
    assert_eq!(bench.desk.task(&task)["state"], "open");
    bench.desk.yard.waits(json!({}));
    let gone = bench.go(&send);
    assert_eq!(gone["send"]["state"], "sent", "{gone}");
    let next = Tool::of(&bench.desk.yard, &gone["run"]);
    assert_eq!(got(&next), text(&shown["text"]));
    assert_eq!(bench.desk.task(&task)["state"], "asked");
    is_whole(&mut bench);
}

/// A plan with a document, a task and a decision, each with a word that is nowhere else.
/// Gives the document and the preview.
fn with_words(bench: &mut Bench, [title, document, question]: &[Canary; 3]) -> (Value, Value) {
    let desk = &mut bench.desk;
    desk.add_task(&title.0);
    let decision = desk.ask(&question.0, &["Green", "Blue"]);
    desk.choose(&decision, 1);
    let params = json!({"session_id": desk.session, "title": "Beans", "text": document.0});
    let document = desk.app().value("docs.create", params);
    let tasks = confirmed(&desk.confirm_tasks());
    let source = json!({"kind": "document", "id": document["id"]});
    let more = json!({"brief_source": source, "tasks": tasks});
    let shown = desk.preview_with(with(desk.params(""), more));
    (document["id"].clone(), shown)
}

fn has(bench: &Bench, word: &Canary) -> bool {
    !files_with(&bench.desk.yard.scene.engine, &[word]).is_empty()
}

fn purge(bench: &mut Bench, method: &str, of: &Value) {
    let purged = bench.desk.app().call(method, json!({ "id": of }));
    let finished = purged["value"]["finished"].as_bool();
    assert_ne!(finished, Some(false), "{purged}");
}

/// The text is a copy of the plan. What is deleted from that for good does not go.
#[test]
fn what_was_deleted_does_not_go() {
    for what in ["the document", "the task"] {
        let mut bench = Bench::new("claude");
        let (one, mut tool) = bench.at_work();
        let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
        let (document, shown) = with_words(&mut bench, &all);
        let send = waits(&mut bench, &shown, &one);
        assert!(all.iter().all(|it| has(&bench, it)));
        let [title, words, _] = &all;
        if what == "the document" {
            purge(&mut bench, "docs.purge", &document);
            assert!(has(&bench, title), "the task is still there");
        } else {
            let text = "SELECT title_content_id FROM task_version";
            let text = bench.desk.app().query(text).concat();
            bench.desk.app().call("test.purge", json!({ "ids": text }));
        }
        is_returned(&mut bench, &send, "content_purged");
        assert_eq!(has(&bench, words), what == "the task");
        assert_eq!(has(&bench, title), what == "the document");
        tool.done();
        bench.desk.yard.until(&one, "done");
        assert_eq!(bench.started(), 1);
        is_whole(&mut bench);
    }
}

/// It came back because something was deleted, and never goes: the turn ends, and the
/// tool is given nothing. These words of it are nowhere any more.
fn never_goes(bench: &mut Bench, send: &str, run: &str, tool: &mut Tool, words: &[&Canary]) {
    is_returned(bench, send, "content_purged");
    tool.done();
    bench.desk.yard.until(run, "done");
    assert_eq!(bench.started(), 1);
    let left = files_with(&bench.desk.yard.scene.engine, words);
    assert_eq!(left, Vec::<String>::new());
    is_whole(bench);
}

/// The user's own words can be all that there is in it, and they are what was said in
/// the session once more. The plan can also have tasks and no words, or be a document.
#[test]
fn it_does_not_outlive_its_session() {
    for what in ["words", "tasks", "a document"] {
        let mut bench = Bench::of(Desk::tracing("claude"));
        let (one, mut tool) = bench.at_work();
        let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
        let shown = match what {
            "words" => bench.desk.preview(&all[0].0),
            "tasks" => {
                bench.desk.add_task("Export");
                let confirmation = bench.desk.confirm_tasks();
                bench.desk.preview_tasks("", &confirmation)
            }
            _ => with_words(&mut bench, &all).1,
        };
        let send = waits(&mut bench, &shown, &one);
        assert_eq!(has(&bench, &all[0]), what != "tasks");
        let session = json!(bench.desk.session);
        purge(&mut bench, "session.purge", &session);
        // Tasks and documents stay, in no plan.
        let words = match what {
            "words" => vec![&all[0]],
            _ => Vec::new(),
        };
        never_goes(&mut bench, &send, &one, &mut tool, &words);
        if what == "a document" {
            assert!(all.iter().all(|it| has(&bench, it)));
        }
    }
}

/// Before the click it is only on the screen, and those words can repeat what was said.
/// So the user sees them once more.
#[test]
fn a_preview_ends_with_what_it_can_repeat() {
    for what in ["session.purge", "message.purge"] {
        let mut bench = Bench::new("claude");
        let (one, _tool) = bench.at_work();
        let said = say(&mut bench);
        let of = match what {
            "session.purge" => json!(bench.desk.session),
            _ => json!(said),
        };
        let shown = bench.desk.preview("Paint it blue.");
        purge(&mut bench, what, &of);
        is_changed(&mut bench, &shown, &one, "preview_stale", &["deleted"]);
    }
    // One without the user's own words has nothing to repeat.
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.at_work();
    bench.desk.add_task("Export");
    let said = json!(say(&mut bench));
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks("", &confirmation);
    purge(&mut bench, "message.purge", &said);
    waits(&mut bench, &shown, &one);
}

/// It is on its way already when that is deleted. The program that runs isn't ended for
/// a text that does not go.
#[test]
fn it_is_deleted_on_its_way() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let word = Canary::new();
    let shown = bench.desk.preview(&word.0);
    let send = waits(&mut bench, &shown, &one);
    bench.while_it_looks_for_the_tool(
        |_| tool.done(),
        |bench| {
            let session = json!(bench.desk.session);
            purge(bench, "session.purge", &session);
        },
    );
    is_returned(&mut bench, &send, "content_purged");
    assert!(!has(&bench, &word));
    // It is still there, and takes the next one.
    let shown = bench.desk.preview("Something else.");
    assert_eq!(shown["open"]["run"]["state"], "done");
    assert_eq!(bench.started(), 1);
    goes(&mut bench, &shown, &one);
    is_whole(&mut bench);
}

/// The same for one message. What was written before it can't repeat it, and goes.
#[test]
fn it_does_not_outlive_what_it_can_repeat() {
    for is_before in [false, true] {
        let mut bench = Bench::of(Desk::tracing("claude"));
        let (one, mut tool) = bench.at_work();
        let word = Canary::new();
        let shown = bench.desk.preview(&word.0);
        let (said, send) = if is_before {
            let send = waits(&mut bench, &shown, &one);
            (say(&mut bench), send)
        } else {
            let said = say(&mut bench);
            (said, waits(&mut bench, &shown, &one))
        };
        let purged = json!({ "id": said });
        let purged = bench.desk.app().value("message.purge", purged);
        assert_eq!(purged["finished"], true, "{purged}");
        let copies = purged["copies"].as_array().expect("a list").iter();
        let briefs = copies.filter(|it| it["kind"] == "brief").count();
        assert_eq!(briefs, 0, "nothing stays: {purged}");
        if is_before {
            tool.done();
            let next = bench.until_sent(&send, &one);
            assert_eq!(got(&next), text(&shown["text"]));
        } else {
            never_goes(&mut bench, &send, &one, &mut tool, &[&word]);
        }
    }
}

/// And after it has gone, nothing of it is left but what the tool has.
#[test]
fn what_went_can_be_deleted() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
    let (document, shown) = with_words(&mut bench, &all);
    goes(&mut bench, &shown, &one);
    let rendered = "content WHERE kind = 'rendered_send' AND body IS NOT NULL";
    assert_eq!(bench.desk.count(rendered), 0, "there is no second copy");
    let [title, words, _] = &all;
    purge(&mut bench, "docs.purge", &document);
    assert!(!has(&bench, words) && has(&bench, title));
    let sent = sent_later(&mut bench, &one);
    let kickoff = &sent[0]["kickoff"];
    assert_eq!(kickoff["purged"], true);
    let left = text(&kickoff["text"]);
    assert!(left.contains(&title.0) && left.contains("(This text was deleted.)"));
    is_whole(&mut bench);
}

/// The engine dies when a program has the text and that isn't written down yet. The
/// next one keeps no copy of it, so what is deleted from the plan is gone.
#[test]
fn a_crash_leaves_no_second_copy() {
    let mut bench = Bench::new("claude");
    let (one, _tool) = bench.done();
    let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
    let (document, shown) = with_words(&mut bench, &all);
    let dies = "CREATE TRIGGER dies_here BEFORE UPDATE OF started_seq ON task_kickoff
                BEGIN SELECT RAISE(ABORT, 'this is where it dies'); END";
    sql(&bench.desk.data(), dies);
    let (send, _next) = goes(&mut bench, &shown, &one);
    let rendered = "content WHERE kind = 'rendered_send' AND body IS NOT NULL";
    assert_eq!(bench.desk.count(rendered), 1);

    let Bench { desk, folder } = bench;
    let desk = desk.killed(|data| {
        sql(data, "DROP TRIGGER dies_here");
    });
    let mut bench = Bench { desk, folder };
    assert_eq!(bench.stands(&send).0, "sent", "nobody gives it once more");
    assert_eq!(bench.desk.count(rendered), 0);
    let [title, words, _] = &all;
    let text = "SELECT title_content_id FROM task_version";
    let text = bench.desk.app().query(text).concat();
    bench.desk.app().call("test.purge", json!({ "ids": text }));
    purge(&mut bench, "docs.purge", &document);
    assert!(!has(&bench, title) && !has(&bench, words));
    is_whole(&mut bench);
}

/// The user says something in the session. Gives the message.
fn say(bench: &mut Bench) -> String {
    let off = json!({"burst_ask": "off", "daily_stop": "off"});
    bench.desk.app().call("limits.set", off);
    let said = json!({"session_id": bench.desk.session, "text": "What about the export?"});
    let said = bench.desk.app().value("session.send_message", said);
    // There is no key, so the answer waits for one, and nothing can be deleted then.
    let burst = wait_for("somebody is to answer", || {
        let ids = bench.desk.app().query("SELECT id FROM burst").concat();
        ids.first().cloned()
    });
    let params = json!({ "id": burst });
    bench.desk.app().call("burst.stop", params);
    id(&said)
}

/// What the user wrote can repeat what was said before. Whoever deletes that hears of
/// each text that a run was given since, also of one that it got later. All of it goes
/// with the project.
#[test]
fn a_brief_is_found() {
    let mut bench = Bench::new("claude");
    let said = say(&mut bench);
    let (one, _tool) = bench.done();
    let word = Canary::new();
    let shown = bench.desk.preview(&word.0);
    let (_, mut next) = goes(&mut bench, &shown, &one);
    assert!(has(&bench, &word));
    let purged = json!({ "id": said });
    let purged = bench.desk.app().value("message.purge", purged);
    let copies = purged["copies"].as_array().expect("a list").iter();
    let briefs: Vec<_> = copies.filter(|it| it["kind"] == "brief").collect();
    assert_eq!(briefs.len(), 1, "{purged}");
    let whose = (&briefs[0]["id"], &briefs[0]["session_id"]);
    assert_eq!(whose, (&json!(one), &json!(bench.desk.session)));

    bench.desk.quit(&one, &mut next);
    let project = json!(bench.desk.project);
    bench
        .desk
        .app()
        .call("project.close", json!({"id": project}));
    purge(&mut bench, "project.purge", &project);
    assert!(!has(&bench, &word));
    is_whole(&mut bench);
}

/// It is in no event, no log and no error.
#[test]
fn the_text_is_only_for_the_tool_and_the_app() {
    let mut bench = Bench::of(Desk::tracing("claude"));
    let (one, mut tool) = bench.at_work();
    let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
    let [title, brief, wrong] = &all;
    bench.desk.add_task(&title.0);
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(&brief.0, &confirmation);
    let mut failures = Vec::new();
    for (method, params) in [
        ("handoff.confirm", to(&shown, &wrong.0)),
        (
            "handoff.confirm",
            with(to(&shown, &one), json!({"text": wrong.0})),
        ),
        ("handoff.sends", json!({"id": wrong.0})),
    ] {
        failures.push(bench.desk.app().ask(method, params).to_string());
    }
    let confirmation = bench.desk.confirm_tasks();
    let shown = bench.desk.preview_tasks(&brief.0, &confirmation);
    let send = waits(&mut bench, &shown, &one);
    tool.done();
    let mut next = bench.until_sent(&send, &one);
    assert_eq!(got(&next), text(&shown["text"]));
    bench.desk.quit(&one, &mut next);
    let events = "SELECT kind || entity_id || payload FROM events";
    let events = bench.desk.app().query(events);
    let log = bench.desk.yard.scene.engine.log();
    assert!(log.contains("handoff.confirm"), "the log was on");
    let said = events.iter().flatten().chain(&failures).chain([&log]);
    for said in said {
        for canary in &all {
            assert!(!canary.is_in(said.as_bytes()), "some of it is told");
        }
    }
}

/// A comment and a plan for one run: one after the other, as the user has sent them.
#[test]
fn with_comments_it_keeps_the_order() {
    let mut bench = Bench::new("claude");
    let (one, mut tool) = bench.at_work();
    let comment = bench.say("a.ts", 1, "x", "One.");
    let first = bench.waits(&[&comment], &run(&one));
    let shown = bench.desk.preview(BRIEF);
    let second = waits(&mut bench, &shown, &one);
    tool.done();
    let mut next = bench.until_sent(&first, &one);
    assert!(got(&next).ends_with("One."));
    bench.desk.yard.until(&one, "working");
    assert_eq!(bench.stands(&second).0, "queued");
    next.done();
    let last = bench.until_sent(&second, &one);
    assert_eq!(got(&last), text(&shown["text"]));
    is_whole(&mut bench);
}
