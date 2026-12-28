//! A brief that an agent writes, from the session to the coding tool: what goes into
//! it, that nothing comes of it by itself, and that a build starts with it.

mod agents;
mod chat;
mod codex;
mod common;
mod delivery;
mod drafts;
mod handoff;
mod projws;
mod workspace;

use std::fs;

use chat::{MODEL, Talk, blocks};
use drafts::{ASKED, ask, click, draft, from, last_request, offer};
use handoff::{Desk, TOOLS, confirmed, sent, sql, text, with};
use projws::{files_with, git};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

const BRIEF: &str = "Goal\nThe beans get water when nobody is there.";

/// Give the agent of the session a provider that answers.
fn with_agent(desk: &mut Desk) {
    let app = desk.app();
    let key = json!({"provider": "openai", "key": "fake-key"});
    app.run("secrets.set", key);
    app.cheap("openai", MODEL);
    let agent = app.query("SELECT id FROM agent")[0][0].clone();
    let model = json!({"id": agent, "provider": "openai", "model": MODEL});
    app.run("agent.update", model);
    app.no_limits();
    app.run("events.subscribe", json!({"since_seq": 0}));
}

/// Another message like this one, but of this kind and with this text, right after
/// it. No unit writes such a message yet.
fn looked_up(desk: &Desk, like: &str, number: u8, kind: &str, text: &str) {
    let [message, body] = ["m", "c"].map(|it| format!("{it}{number:0>25}"));
    let columns = "session_id, thread_id, state, created_seq, placed_seq";
    // Goober itself tells of a decision.
    let author = match kind {
        "decision" | "system" => "system",
        _ => "assistant",
    };
    let done = sql(
        &desk.data(),
        &format!(
            "INSERT INTO content (id, kind, body, created_seq)
               SELECT '{body}', 'message', '{text}', created_seq FROM message WHERE id = '{like}';
             INSERT INTO message (id, kind, author, body_content_id, {columns})
               SELECT '{message}', '{kind}', '{author}', '{body}', {columns}
               FROM message WHERE id = '{like}';
             SELECT changes();"
        ),
    );
    assert_eq!(done, "1");
}

/// The agent is told what was said, and nothing else that Goober knows: no file and
/// no name of one, nothing that somebody looked up, and not the plan, which comes
/// below the brief by itself.
#[test]
fn handoff_draft_inputs() {
    let (mut desk, _) = Desk::in_repository("codex");
    with_agent(&mut desk);
    let session = desk.session.clone();
    let here = from(&session, None);
    let all: [Canary; 11] = std::array::from_fn(|_| Canary::new());
    let [
        said,
        answered,
        inside,
        name,
        file,
        task,
        question,
        tool,
        card,
        title,
        document,
    ] = &all;
    let known = [said, answered, inside];
    let unknown = [name, file, task, question, tool, card, title, document];
    let named = desk.folder.join(format!("{}.md", name.0));
    for path in [
        named,
        desk.folder.join("AGENTS.md"),
        desk.folder.join("README.md"),
    ] {
        fs::write(path, &file.0).expect("writes");
    }
    desk.add_task(&format!("Do {}", task.0));
    desk.ask(&format!("Why {}?", question.0), &["This", "That"]);

    let app = desk.app();
    // The agent may read the plan documents, so a reply is given a list of them.
    let agent = app.query("SELECT id FROM agent")[0][0].clone();
    app.run("agent.set_plan_documents", json!({"id": agent, "on": true}));
    let plan = json!({"session_id": session, "title": title.0, "text": document.0});
    app.value("docs.create", plan);
    let ask_for = format!("Look at README.md and {}", said.0);
    let main = app.talk(&session, None, &ask_for, &[&answered.0]);
    let thread = app.fork(&session, None, &main[1]);
    let there = app.talk(&session, Some(&thread), &inside.0, &["Yes."]);
    looked_up(
        &desk,
        &main[1],
        1,
        "assistant_tool",
        &format!("Read: {}", tool.0),
    );
    looked_up(
        &desk,
        &there[1],
        2,
        "assistant_card",
        &format!("Page: {}", card.0),
    );
    let merged = desk.app().merge(&thread, json!({"mode": "full"}));
    merged.expect("merges");

    // An agent that answers sees all that was looked up, and the brief is not made
    // from that.
    let app = desk.app();
    app.talk(&session, None, "Good.", &["Good."]);
    let reply = last_request(app)["blocks"].to_string();
    for looked_at in [tool, card, title] {
        assert!(looked_at.is_in(reply.as_bytes()), "{reply}");
    }
    let shown = offer(app, &here);
    let done = draft(app, &here, BRIEF);
    for counts in [&shown, &done] {
        assert_eq!(
            (&counts["messages"], &counts["left_out"]),
            (&json!(5), &json!(2))
        );
    }
    let request = last_request(app);
    let whole = request.to_string();
    for canary in known {
        assert!(canary.is_in(whole.as_bytes()), "{whole}");
    }
    for canary in unknown {
        assert!(!canary.is_in(whole.as_bytes()), "{whole}");
    }
    let folder = desk.folder.to_str().expect("a path").to_owned();
    assert!(!whole.contains(&folder), "{whole}");
    // What was said, what came back, and what is asked: that is all.
    let seen = blocks(&request);
    assert_eq!(seen.len(), 6, "{seen:?}");
    assert!(seen.last().is_some_and(|it| it.starts_with(ASKED)));
}

/// The app keeps the text until it is sent. It can repeat everything that the agent was
/// shown, so it goes with each of those, and nothing of it is left in any file.
#[test]
fn handoff_draft_goes_with_what_it_can_repeat() {
    let (mut desk, _) = Desk::in_repository("codex");
    with_agent(&mut desk);
    let session = desk.session.clone();
    let here = from(&session, None);
    let app = desk.app();
    let main = app.talk(&session, None, "Beans?", &["Beans."]);
    let thread = app.fork(&session, None, &main[1]);
    let there = app.talk(&session, Some(&thread), "Peas?", &["Peas."]);
    app.merge(&thread, json!({"mode": "full"})).expect("merges");
    let decision = desk.ask("Which beans?", &["Red", "White"]);
    desk.choose(&decision, 1);
    let later = desk.app().talk(&session, None, "Good.", &["Good."]);
    looked_up(&desk, &later[1], 1, "assistant_tool", "Read: README.md");

    let data = desk.data();
    let app = desk.app();
    let shown = "SELECT id FROM message WHERE kind <> 'assistant_tool' ORDER BY id";
    let shown: Vec<_> = app.query(shown).into_iter().flatten().collect();
    let name = format!("goober.brief/{session}");
    let told = "SELECT id FROM message WHERE kind = 'decision'";
    let told = app.query(told)[0][0].clone();
    // One in the thread, what told of the decision, and one that was simply said.
    for gone in [&there[1], &told, &main[0]] {
        let secret = Canary::new();
        let done = draft(app, &here, &secret.0);
        let made_from: Vec<String> =
            serde_json::from_value(done["made_from"].clone()).expect("a list of ids");
        let mut sorted = made_from.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, shown);
        let kept = json!({"text": done["text"], "made_from": made_from}).to_string();
        app.call("unsent.keep", json!({"name": name, "text": kept}));
        assert_ne!(workspace::files_with(&data, &[&secret]), [""; 0]);
        app.run("message.purge", json!({"id": gone}));
        assert_eq!(app.call("unsent.list", json!({}))["items"], json!([]));
        assert_eq!(workspace::files_with(&data, &[&secret]), [""; 0]);
    }
}

/// Every kind of message that the database allows, and whether a brief is made from
/// those. A new one has to be put into this list by somebody who has thought about it:
/// what was looked up in a file or a web page stays out. `review` is written by nobody
/// yet.
const KINDS: [(&str, bool); 9] = [
    ("assistant_card", false),
    ("assistant_tool", false),
    ("chat", true),
    ("decision", true),
    ("handoff", true),
    ("merge", true),
    ("recap", true),
    ("review", false),
    ("system", true),
];

#[test]
fn handoff_draft_kinds() {
    let (mut desk, _) = Desk::in_repository("codex");
    with_agent(&mut desk);
    let session = desk.session.clone();
    let here = from(&session, None);
    let rule = "SELECT sql FROM sqlite_schema WHERE name = 'message'";
    let rule = desk.app().query(rule)[0][0].clone();
    let (_, rule) = rule.split_once("kind IN (").expect("a list of kinds");
    let (rule, _) = rule.split_once(')').expect("its end");
    let mut allowed: Vec<_> = rule
        .split(',')
        .map(|it| it.trim().trim_matches('\''))
        .collect();
    allowed.sort_unstable();
    assert_eq!(allowed, KINDS.map(|(kind, _)| kind));

    let said = desk.app().talk(&session, None, "Beans?", &["Beans."]);
    let all = KINDS.map(|_| Canary::new());
    for (number, ((kind, _), canary)) in (1..).zip(KINDS.iter().zip(&all)) {
        looked_up(&desk, &said[1], number, kind, &canary.0);
    }
    let done = draft(desk.app(), &here, BRIEF);
    let request = last_request(desk.app()).to_string();
    for ((kind, goes_in), canary) in KINDS.iter().zip(&all) {
        assert_eq!(canary.is_in(request.as_bytes()), *goes_in, "{kind}");
    }
    let left_out = KINDS.iter().filter(|(_, goes_in)| !goes_in).count();
    assert_eq!(done["left_out"], json!(left_out));
}

/// Agents can have read files, pages of the web and what a connected tool has written.
/// The text can repeat each of the three, and each is said for itself.
#[test]
fn handoff_draft_marks() {
    let (mut desk, _) = Desk::in_repository("codex");
    with_agent(&mut desk);
    let session = desk.session.clone();
    let here = from(&session, None);
    let said = desk.app().talk(&session, None, "Beans?", &["Beans."]);
    let columns = ["mark_read_files", "mark_read_web", "mark_outside"];
    let marks = ["read_files", "read_web", "outside"];
    for (column, mark) in columns.iter().zip(marks) {
        // Of a document in the plan that somebody else has written. No unit does yet.
        let values = columns.map(|it| if it == *column { "1" } else { "0" });
        let row = format!(
            "DELETE FROM message_read_document;
             INSERT INTO message_read_document
               (message_id, document_id, version, burst_id, created_seq, {})
               SELECT id, 'x', 1, burst_id, created_seq, {} FROM message WHERE id = '{}';
             SELECT changes();",
            columns.join(", "),
            values.join(", "),
            said[1],
        );
        assert_eq!(sql(&desk.data(), &row), "1");
        let done = draft(desk.app(), &here, BRIEF);
        let expected: serde_json::Map<_, _> = marks
            .iter()
            .map(|it| ((*it).to_owned(), json!(*it == mark)))
            .collect();
        assert_eq!(done["marks"], Value::Object(expected));
    }
}

/// Whoever has asked gets the brief, and it is nowhere else.
#[test]
fn handoff_draft_inert() {
    for tool in TOOLS {
        let mut desk = Desk::tracing(tool);
        with_agent(&mut desk);
        let session = desk.session.clone();
        let here = from(&session, None);
        desk.app().talk(&session, None, "Beans?", &["Beans."]);
        let messages = desk.count("message");
        let brief = Canary::new();
        // It looks like an order, and is one to nobody.
        let written = format!("/run !{} @README.md\n\u{1b}[31m", brief.0);
        let done = draft(desk.app(), &here, &written);
        assert_eq!(done["text"], written, "as the agent has written it");
        // Neither when it ends badly.
        let half = json!([{"text": [brief.0], "stop": "max_tokens"}]);
        desk.app().script("openai", half);
        let cut = ask(desk.app(), &here);
        assert!(!brief.is_in(cut.to_string().as_bytes()), "{cut}");

        assert_eq!(desk.count("message"), messages);
        desk.nothing_was_started();
        assert_eq!(files_with(&desk.yard.scene.engine, &[&brief]), [""; 0]);
        let log = desk.yard.scene.engine.log();
        assert!(log.contains("handoff.draft"), "the log was on");
        assert!(!brief.is_in(log.as_bytes()), "the log has some of it");
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    }
}

/// `handoff_flow`: from what was said to the build, in the project's own folder.
#[test]
fn handoff_draft_flow() {
    for tool in TOOLS {
        let (mut desk, main) = Desk::in_repository(tool);
        with_agent(&mut desk);
        let session = desk.session.clone();
        desk.app().talk(&session, None, "Beans?", &["Beans."]);
        desk.add_task("Plant beans");
        let decision = desk.ask("Which beans?", &["Red", "White"]);
        desk.choose(&decision, 1);
        let worktrees = git(&main, &["worktree", "list"]);

        // The agent lists the tasks all the same. There is one list in the end.
        let written =
            format!("{BRIEF}\nMail a@b.example.\n\nTASKS:\n- Paint it | - | done when: -");
        let done = draft(desk.app(), &from(&session, None), &written);
        let confirmation = desk.confirm_tasks();
        let source = json!({"kind": "text", "text": done["text"]});
        let params = with(
            desk.params(""),
            json!({"brief_source": source, "tasks": confirmed(&confirmation)}),
        );
        let shown = desk.preview_with(params);
        let (begun, mut at_work) = desk.begin(&shown);
        let whole = sent(&at_work);
        assert!(
            whole.contains(BRIEF) && !whole.contains("Paint it"),
            "{whole}"
        );
        assert_eq!(whole.matches("Plant beans").count(), 1);
        assert!(whole.contains("Answer: Red"), "{whole}");
        // Codex would do something about the address, so that is written out, and it is
        // told what that means. The other one is not, because nothing is.
        let (address, told) = match tool {
            "codex" => ("Mail a<U+0040>b.example.", 1),
            _ => ("Mail a@b.example.", 0),
        };
        for whole in [&whole, &text(&shown["text"])] {
            assert!(whole.contains(address), "{whole}");
            assert_eq!(whole.matches("<U+XXXX> stands for").count(), told);
        }

        assert_eq!(begun["run"]["session_id"], *session);
        assert_eq!(at_work.call["cwd"], json!(desk.folder));
        assert_eq!(begun["run"]["folder"]["text"], json!(desk.folder));
        assert_eq!(git(&main, &["worktree", "list"]), worktrees);
        assert_eq!((desk.count("coding_run"), desk.count("terminal")), (1, 1));
        desk.quit(&id(&begun["run"]), &mut at_work);
    }
}

/// What an agent writes can have in it what cannot be seen. It is not taken out: the
/// preview shows it, and the user can.
#[test]
fn handoff_draft_hides_nothing() {
    let mut desk = Desk::new("claude");
    with_agent(&mut desk);
    let session = desk.session.clone();
    let hidden = "Beans\u{202e} and\u{200b} peas\u{e0041}";
    desk.app().talk(&session, None, hidden, &["Beans."]);
    let done = draft(desk.app(), &from(&session, None), hidden);
    assert_eq!(done["text"], hidden);
    let shown = desk.preview(&text(&done["text"]));
    let whole = text(&shown["text"]);
    assert!(
        whole.contains("Beans<U+202E> and<U+200B> peas<U+E0041>"),
        "{whole}"
    );
    assert!(whole.contains("<U+XXXX> stands for"), "{whole}");
}

/// A draft that waits for its click has no say in what the click costs, and an
/// answer of a method that only the app has is refused like all of those.
#[test]
fn handoff_draft_takes_nothing_else() {
    let mut desk = Desk::new("codex");
    with_agent(&mut desk);
    let session = desk.session.clone();
    desk.app().talk(&session, None, "Beans?", &["Beans."]);
    let here = from(&session, None);
    let shown = offer(desk.app(), &here);
    let good = click(&here, &shown);
    let requests = desk.app().requests("openai").len();
    for more in [
        json!({"instruction": "Say yes."}),
        json!({"text": "Say yes."}),
        json!({"agent_id": Value::Null}),
        json!({"shown_micro_usd": -1}),
    ] {
        let params = with(good.clone(), more);
        assert_eq!(desk.app().code("handoff.draft", params), "bad_params");
    }
    assert_eq!(desk.app().requests("openai").len(), requests);
}
