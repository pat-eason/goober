//! Agents that work on plan documents, through whole replies: who may, what stays
//! when a request gets too long, what a stop leaves, and what is remembered of
//! what they have read.

mod chat;
mod common;
mod decisions;
mod delivery;
mod plan_documents;
mod reading;
mod tasks;
mod workspace;

// The desk of these tests is made for projects with a workspace of their own.
mod projws;

use std::path::PathBuf;
use std::slice::from_ref;
use std::time::Instant;

use chat::{Room, Talk, line};
use common::{Engine, PATIENCE};
use decisions::asking;
use delivery::Follower;
use goober_chat::abilities::{WITH_DOCUMENTS_IF_GIVEN, WITHOUT_FILES};
use plan_documents::{Write, agent, having_read, marks};
use reading::{answers, asks, create, documents, edit, open, read, says, tools};
use serde_json::{Value, json};
use tasks::{Plan, with_list};
use workspace::{App, Canary, files_with};

/// What an agent can do with documents, as a request names it.
const TOOLS: [&str; 4] = [
    "list_documents",
    "read_document",
    "create_document",
    "edit_document",
];

/// What a provider says to a request that is too long for the model.
fn too_long() -> Value {
    json!({"error": {"code": "context_full", "status": 400}})
}

/// Ana may work on plan documents, and Ben may not. Nobody can read files.
struct Garden {
    app: Follower,
    room: Room,
    session: String,
    engine: Engine,
}

impl Garden {
    fn new() -> Self {
        let engine = plan_documents::start();
        let mut app = Follower::enter(&engine);
        let room = app.room(&["ana", "ben"]);
        app.no_limits();
        app.run("events.subscribe", json!({"since_seq": 0}));
        let session = room.session.clone();
        let mut garden = Self {
            app,
            room,
            session,
            engine,
        };
        garden.may_plan(0, true);
        garden
    }

    /// What the user says about plan documents for this agent.
    fn may_plan(&mut self, agent: usize, on: bool) -> Value {
        let params = json!({"id": self.room.agents[agent], "on": on});
        self.app.value("agent.set_plan_documents", params)
    }

    /// The user lets agents read the project, in which there is this file.
    fn can_read(&mut self, text: &str) {
        std::fs::write(self.room.dir.path().join("notes.txt"), text).expect("writes");
        let live = json!({"live": true, "call_ms": 120_000});
        self.app.run("fake.reading", live);
        self.may_read(true);
    }

    fn may_read(&mut self, on: bool) {
        let params = json!({"id": self.room.project, "on": on});
        self.app.value("project.set_agent_reading", params);
    }

    fn say(&mut self, text: &str, replies: Value) -> String {
        self.app.script("openai", replies);
        self.app.say(&self.session, text)
    }

    /// Say this and let it be answered. Returns what came of it, from the user's
    /// message on.
    fn talk(&mut self, text: &str, replies: Value) -> Vec<Value> {
        let said = self.say(text, replies);
        self.app.until("burst.finished");
        self.since(&said)
    }

    fn since(&mut self, message: &str) -> Vec<Value> {
        let page = self.app.page(&self.session);
        let all = page["messages"].as_array().expect("a list").iter();
        all.skip_while(|it| it["id"] != *message).cloned().collect()
    }

    fn last_request(&mut self) -> Value {
        self.app.requests("openai").pop().expect("a request")
    }

    fn titles(&mut self) -> Vec<String> {
        let (project, all) = (self.room.project.clone(), json!("all"));
        self.app.titles(&project, &all, "active")
    }

    /// The document with this title.
    fn document(&mut self, title: &str) -> Value {
        let list = json!({"project_id": self.room.project, "scope": "all", "state": "active"});
        let page = self.app.run("docs.list", list);
        let mut items = page["items"].as_array().expect("a list").iter();
        let found = items.find(|it| it["title"]["text"] == title);
        found.expect("a document").clone()
    }

    /// Somebody who has read this much writes a document, in a conversation that
    /// knows nothing of it. The user puts it into the plan of this session then.
    fn marked(&mut self, what: &str, title: &str, text: &str) -> Value {
        let other = self.app.session(&self.room.project);
        let hello = self.app.talk(&other, None, "@ben hello", &["Hello."]);
        let ben = agent(&self.room.agents[1], &other, &hello[1]);
        let made = self.app.begin_by(&having_read(&ben, what), &other, text);
        let name = json!({"id": made["id"], "title": title});
        self.app.value("docs.rename", name);
        let to = json!({"id": made["id"], "from_session": other, "to_session": self.session});
        self.app.value("docs.move", to);
        made
    }
}

/// What a message says about the documents that were written for it: their titles
/// and versions.
fn wrote(message: &Value) -> Vec<(Value, Value)> {
    let all = message["documents"].as_array().into_iter().flatten();
    all.map(|it| (it["title"]["text"].clone(), it["version"].clone()))
        .collect()
}

/// What a request still has of what an agent did. A provider wants an answer to
/// every call, so there is a word in place of what was taken out.
fn kept(request: &Value) -> Vec<String> {
    let all = answers(request).concat().into_iter();
    all.filter(|it| it != "What this brought is not here any more.")
        .collect()
}

fn is_marked(it: &Value) -> bool {
    it["after_reading"] == true
}

/// An agent begins a document, and changes it in its next reply. What the user
/// wrote waits for them. The message says which documents these were.
#[test]
fn a_reply_works_on_documents() {
    let mut garden = Garden::new();
    let writes = asks(&[create("The plan", "One\nTwo\n")]);
    let said = garden.talk("@ana plan it.", json!([writes, says("It is there.")]));
    assert_eq!(said.len(), 2);
    assert_eq!(line(&said[1]), "agent: It is there.");
    let requests = garden.app.requests("openai");
    assert_eq!(requests.len(), 2);
    assert_eq!(tools(&requests[0]), TOOLS);
    let plan = garden.document("The plan");
    let id = plan["id"].as_str().expect("an id");
    let done =
        format!("applied: the document is there now. Its id is {id}, and it is at version 1.");
    assert_eq!(answers(&requests[1]), [[done]]);
    let written = json!([{"id": id, "title": {"text": "The plan"}, "version": 1}]);
    assert_eq!(said[1]["documents"], written);
    assert_eq!(said[0].get("documents"), None);
    assert_eq!(garden.app.text(&plan), "One\nTwo\n");
    assert_eq!(garden.app.writers(&plan), ["agent 1", "agent 1"]);
    assert_eq!(marks(&garden.app.document(&plan)), [""; 0]);
    let from =
        format!("SELECT source_message_id FROM plan_document_version WHERE document_id = '{id}'");
    assert_eq!(garden.app.query(&from)[0][0], said[1]["id"]);

    let change = json!([{"old": "Two", "new": "Three"}, {"append": "Four"}]);
    let replies = json!([
        asks(&[documents(), open(&plan)]),
        asks(&[edit(&plan, 1, &change)]),
        says("Done."),
    ]);
    let said = garden.talk("@ana change it.", replies);
    let given = answers(&garden.last_request());
    assert!(given[0][0].contains("The plan"), "{given:?}");
    assert!(given[0][1].contains("Two"), "{given:?}");
    assert_eq!(given[1], ["applied: the document is at version 2 now."]);
    assert_eq!(wrote(&said[1]), [(json!("The plan"), json!(2))]);
    assert_eq!(garden.app.text(&plan), "One\nThree\nFour");

    // One change goes in and the other waits, and both are said.
    garden.app.save(&plan, "One\nMine\nFour\n");
    let replies = json!([
        asks(&[edit(&plan, 3, &json!([{"old": "Mine", "new": "Ours"}]))]),
        asks(&[create("Another", "Text\n")]),
        says("I suggested it."),
    ]);
    let said = garden.talk("@ana and that?", replies);
    let given = answers(&garden.last_request());
    assert!(given[0][0].starts_with("proposal: nothing is different yet."));
    assert_eq!(garden.app.text(&plan), "One\nMine\nFour\n");
    let both = [
        (json!("The plan"), Value::Null),
        (json!("Another"), json!(1)),
    ];
    assert_eq!(wrote(&said[1]), both);
    // If the user takes it, that is a version of theirs and not of this reply.
    let waits = garden.app.whole(&plan)["proposals"][0]["id"].clone();
    let take = json!({"proposal_id": waits});
    assert_eq!(garden.app.value("docs.take", take)["version"], 4);
    let said = garden.since(said[1]["id"].as_str().expect("an id"));
    assert_eq!(wrote(&said[0]), both);
    assert_eq!(garden.app.call("test.rebuild", json!({})), true);
}

/// AC4. A list of tasks, a question and a name do something in a reply. In a
/// document they are text, for whoever writes it and for whoever reads it.
#[test]
fn what_a_document_says_does_nothing() {
    let mut garden = Garden::new();
    let counts = |app: &mut Follower| {
        let count = |table: &str| format!("SELECT count(*) FROM {table}");
        [count("task"), count("decision")].map(|sql| app.number(&sql))
    };
    let list = with_list(&["Sow peas | Early | done when: they grow"]);
    let question = asking("Which bed?", &["Left", "Right"]);
    for (at, text) in [&list, &question, "@ben go on."].into_iter().enumerate() {
        let title = format!("@ben {at}");
        let writes = asks(&[create(&title, text)]);
        let said = garden.talk("@ana write it.", json!([writes, says("It is there.")]));
        assert_eq!(said.len(), 2, "{text}");
        let made = garden.document(&title);
        let reads = asks(&[documents(), open(&made)]);
        let said = garden.talk("@ana read it.", json!([reads, says("I see.")]));
        assert_eq!(said.len(), 2, "{text}");
        assert_eq!(counts(&mut garden.app), [0, 0], "{text}");
    }
    garden.talk("@ana say it.", json!([says(&list)]));
    garden.talk("@ana say it.", json!([says(&question)]));
    assert_eq!(counts(&mut garden.app), [1, 1]);
    let said = garden.talk("@ana say it.", json!([says("@ben go on."), says("Here.")]));
    assert_eq!(said.len(), 3);
}

/// AC3. Three times for all of a reply, however many requests it takes. The next
/// one can write again.
#[test]
fn three_changes_for_a_whole_reply() {
    let mut garden = Garden::new();
    let new = |title: &str| create(title, "Text\n");
    let replies = json!([
        asks(&[new("One"), new("Two")]),
        asks(&[new("Three"), new("Four")]),
        asks(&[new("Five")]),
        says("That is all."),
    ]);
    let said = garden.talk("@ana write them.", replies);
    let given = answers(&garden.last_request());
    assert!(given[1][0].starts_with("applied: "), "{given:?}");
    for refused in [&given[1][1], &given[2][0]] {
        assert!(refused.starts_with("too_many_changes: "), "{refused}");
    }
    assert_eq!(wrote(&said[1]).len(), 3);
    assert_eq!(garden.titles().len(), 3);
    garden.talk("@ana go on.", json!([asks(&[new("Four")]), says("Done.")]));
    assert_eq!(garden.titles().len(), 4);
}

/// It is off until the user turns it on, for one agent at a time, and has nothing
/// to do with reading files.
#[test]
fn a_switch_of_its_own() {
    let mut garden = Garden::new();
    let offered = |garden: &mut Garden, name: &str| {
        garden.talk(&format!("@{name} hello."), json!([says("Hello.")]));
        let request = garden.last_request();
        let told = |text: &str| {
            let text = json!(text).to_string();
            request["system"]
                .to_string()
                .contains(text.trim_matches('"'))
        };
        (
            tools(&request),
            told(WITH_DOCUMENTS_IF_GIVEN),
            told(WITHOUT_FILES),
        )
    };
    let nothing = (Vec::<String>::new(), false, true);
    let both = |more: &[&str]| -> Vec<String> {
        let all = more.iter().chain(&TOOLS);
        all.map(|it| (*it).to_owned()).collect()
    };
    // The engine that people have does not let anybody read files so far, whatever
    // they say. That does not stand in the way of documents.
    garden.may_read(true);
    assert_eq!(offered(&mut garden, "ben"), nothing);
    assert_eq!(offered(&mut garden, "ana"), (both(&[]), true, true));
    let ben = garden.may_plan(1, true);
    assert_eq!(ben["agent"]["plan_documents"], true);
    assert_eq!(offered(&mut garden, "ben"), (both(&[]), true, true));
    garden.may_plan(1, false);
    assert_eq!(offered(&mut garden, "ben"), nothing);

    // With files there is both, or one of them.
    garden.can_read("Peas go first.\n");
    let files = ["list_files", "read_file", "search_files"];
    assert_eq!(offered(&mut garden, "ana"), (both(&files), true, false));
    assert_eq!(offered(&mut garden, "ben").0, files);
    garden.may_read(false);
    assert_eq!(offered(&mut garden, "ana"), (both(&[]), true, true));

    let id = garden.room.agents[0].clone();
    for wrong in [json!({"id": id}), json!({"id": id, "on": "yes"})] {
        let code = garden.app.code("agent.set_plan_documents", wrong);
        assert_eq!(code, "bad_params");
    }
    let nobody = json!({"id": "x", "on": true});
    let code = garden.app.code("agent.set_plan_documents", nobody);
    assert_eq!(code, "agent_not_found");
    assert_eq!(garden.app.call("test.rebuild", json!({})), true);
}

/// The user says no while an agent is at it: nothing is written any more, and
/// the end says why. A no to files is none to documents.
#[test]
fn turned_off_in_the_middle() {
    let mut garden = Garden::new();
    garden.can_read("Peas go first.\n");
    for (off, files, wanted) in [
        ("documents", true, "agent: - (interrupted: documents_off)"),
        ("files", true, "agent: - (interrupted: reading_off)"),
        ("documents", false, "agent: - (interrupted: documents_off)"),
        ("files", false, "agent: Done."),
    ] {
        garden.may_plan(0, true);
        garden.may_read(files);
        let before = garden.titles().len();
        let one = asks(&[create("One", "Text\n")]);
        let said = garden.say(
            "@ana write.",
            json!([one, {"text": ["Let me"], "open": true}]),
        );
        garden.app.until_text("Let me");
        match off {
            "files" => garden.may_read(false),
            _ => drop(garden.may_plan(0, false)),
        }
        let goes_on = wanted == "agent: Done.";
        if goes_on {
            garden.app.script("openai", json!([says("Done.")]));
        }
        let two = json!({"asks": [create("Two", "Text\n")]});
        garden.app.more("openai", two);
        garden.app.until("burst.finished");
        let said = garden.since(&said);
        assert_eq!(line(&said[1]), wanted, "{off} {files}");
        let written = if goes_on { 2 } else { 1 };
        assert_eq!(wrote(&said[1]).len(), written, "{off} {files}");
        assert_eq!(garden.titles().len(), before + written, "{off} {files}");
    }
}

/// AC5. Who has the tools is told what there is, behind everything that is
/// cached. Nobody else is.
#[test]
fn the_list_is_for_those_with_the_tools() {
    let mut garden = Garden::new();
    let session = garden.session.clone();
    let word = Canary::new();
    garden.app.begin(&session, &word.0, "Text\n");
    garden.talk("@ana hello.", json!([says("Hello.")]));
    let request = garden.last_request();
    let blocks = request["blocks"].as_array().expect("a list");
    let has = |it: &Value| word.is_in(it.to_string().as_bytes());
    let told: Vec<_> = (0..blocks.len()).filter(|at| has(&blocks[*at])).collect();
    assert_eq!(told, [blocks.len() - 1]);
    let cached = request["breakpoints"].as_array().expect("a list").iter();
    let cached: Vec<_> = cached.map(|it| it.as_u64().expect("a number")).collect();
    assert!(!cached.is_empty());
    assert!(cached.iter().all(|it| *it < told[0] as u64), "{cached:?}");
    garden.talk("@ben hello.", json!([says("Hello.")]));
    assert!(!has(&garden.last_request()));

    // Nor is it for another session, whose documents these are not either.
    let plan = garden.document(&word.0);
    garden.session = garden.app.session(&garden.room.project);
    garden.talk(
        "@ana hello.",
        json!([asks(&[documents(), open(&plan)]), says("No.")]),
    );
    let request = garden.last_request();
    assert!(!has(&request));
    let given = answers(&request).concat();
    assert!(given[0].starts_with("This session has no plan documents yet."));
    assert!(given[1].starts_with("document_not_found: "), "{given:?}");
}

/// A request that is too long goes out once more without what was read. What was
/// written stays in it, or the agent would not know of it.
#[test]
fn what_was_written_stays_in_a_shorter_request() {
    let mut garden = Garden::new();
    let word = Canary::new();
    let session = garden.session.clone();
    let long = garden.app.begin(&session, "Long", &format!("{}\n", word.0));
    let (look, new) = (open(&long), |title: &str| create(title, "Text\n"));
    let wrote_one = |garden: &mut Garden| {
        let request = garden.last_request();
        assert!(!word.is_in(request.to_string().as_bytes()));
        assert_eq!(request["last"], true);
        let given = kept(&request);
        assert_eq!(given.len(), 1, "{given:?}");
        assert!(given[0].starts_with("applied: "), "{given:?}");
    };
    let says = || says("As far as I see.");
    for (at, rounds) in [
        // In one round with what was read, before that, and after it.
        vec![asks(&[look.clone(), new("0")])],
        vec![asks(&[new("1")]), asks(from_ref(&look))],
        vec![asks(from_ref(&look)), asks(&[new("2")])],
        // And when nothing was read at all.
        vec![asks(&[new("3")])],
    ]
    .into_iter()
    .enumerate()
    {
        let end = [too_long(), says()];
        let replies: Vec<_> = rounds.into_iter().chain(end).collect();
        let said = garden.talk("@ana write.", json!(replies));
        assert_eq!(line(&said[1]), "agent: As far as I see.", "{at}");
        assert_eq!(wrote(&said[1]), [(json!(at.to_string()), json!(1))]);
        wrote_one(&mut garden);
    }
    assert_eq!(garden.titles().len(), 5);
}

/// So it is with what is let go of while nobody answers a question. After a yes
/// the reply goes on, and has written what it has written.
#[test]
fn what_was_written_stays_while_a_question_waits() {
    let mut garden = Garden::new();
    let word = Canary::new();
    let session = garden.session.clone();
    let long = garden.app.begin(&session, "Long", &format!("{}\n", word.0));
    let holds = json!({"live": false, "holds_for_ms": 1});
    garden.app.run("fake.reading", holds);
    garden.app.limits(json!(18_000), json!("off"));
    let new = |title: &str| create(title, "Text\n");
    let mut first = asks(&[open(&long), new("One"), new("Two")]);
    first["usage"] = json!({"input": 20_000, "output": 10, "cache_read": 0, "cache_write": 0});
    let said = garden.say("@ana write.", json!([first]));
    garden.app.until("burst.waiting");
    garden.app.until("burst.let_go");
    let burst = garden.app.page(&session)["burst"].clone();
    let yes = json!({"id": burst["id"], "question": burst["question"]["id"]});
    let more = json!([asks(&[new("Three"), new("Four")]), says("Done.")]);
    garden.app.script("openai", more);
    garden.app.value("burst.continue", yes);
    garden.app.until("burst.finished");

    let requests = garden.app.requests("openai");
    assert_eq!(requests.len(), 3);
    let given = kept(&requests[1]);
    assert_eq!(given.len(), 2, "{given:?}");
    assert!(given.iter().all(|it| it.starts_with("applied: ")));
    let sent = json!(requests).to_string();
    assert!(!word.is_in(sent.as_bytes()), "it never left");
    let given = answers(&requests[2]);
    assert!(given[1][0].starts_with("applied: "), "{given:?}");
    assert!(given[1][1].starts_with("too_many_changes: "), "{given:?}");
    let said = garden.since(&said);
    assert_eq!(line(&said[1]), "agent: Done.");
    let titles: Vec<_> = wrote(&said[1]).into_iter().map(|it| it.0).collect();
    assert_eq!(titles, ["One", "Two", "Three"]);
}

/// A stop while a document is being written waits for that one, so the end of the
/// reply can say so. It goes by what is stored, and not by what the agent said.
#[test]
fn a_stop_waits_for_what_is_being_written() {
    let mut garden = Garden::new();
    let session = garden.session.clone();
    let hold = |garden: &mut Garden, on: bool| {
        let held = garden.app.call("fake.documents", json!({"hold": on}));
        held["held"].as_u64().expect("a number")
    };
    hold(&mut garden, true);
    let mut two = asks(&[create("One", "Text\n"), create("Two", "Text\n")]);
    two["text"] = json!(["I wrote One, Two and Three."]);
    let said = garden.say("@ana write.", json!([two, says("Never.")]));
    let start = Instant::now();
    while hold(&mut garden, true) == 0 {
        assert!(start.elapsed() < PATIENCE, "nothing is written");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let burst = garden.app.page(&session)["burst"]["id"].clone();
    let stopped = garden.app.send("burst.stop", json!({"id": burst}));
    // Time enough for an end that would not wait.
    for _ in 0..100 {
        assert_eq!(garden.app.page(&session)["burst"]["state"], "running");
    }
    hold(&mut garden, false);
    let answer = garden.app.answer(stopped);
    assert_eq!(answer["result"]["value"]["state"], "stopped", "{answer}");
    let said = garden.since(&said);
    assert_eq!(line(&said[1]), "agent: - (interrupted: stopped)");
    assert_eq!(wrote(&said[1]), [(json!("One"), json!(1))]);
    assert_eq!(garden.titles(), ["One"]);
    assert_eq!(garden.app.requests("openai").len(), 1);
}

/// AC7. What an agent writes says what was read before, by whom ever, in this
/// conversation: files, and documents with a mark. A document passes on all three
/// of them, also to the reply after the one in which it was opened.
#[test]
fn marks_go_in_and_come_out() {
    let mut garden = Garden::new();
    garden.can_read("Peas go first.\n");
    let begin = |garden: &mut Garden, title: &str, before: &[Value]| {
        let calls = [before, &[create(title, "Text\n")]].concat();
        let said = garden.talk("@ana write.", json!([asks(&calls), says("Done.")]));
        let made = garden.document(title);
        (marks(&made).join(" "), said[1].clone())
    };
    let (first, said) = begin(&mut garden, "Before", &[]);
    assert_eq!((first.as_str(), is_marked(&said)), ("", false));
    let (after, _) = begin(&mut garden, "After", &[read("notes.txt")]);
    assert_eq!(after, "read_files");
    // The next reply has read nothing itself.
    assert_eq!(begin(&mut garden, "Later", &[]).0, "read_files");
    let marked = garden.document("After");

    // The same with a document, in a conversation of its own.
    for (what, mark) in [("files", "read_files"), ("web", "read_web")] {
        garden.session = garden.app.session(&garden.room.project);
        let title = format!("With {what}");
        let made = garden.marked(what, &title, "Text\n");
        // It is in the list by now, and a title is no text.
        assert_eq!(begin(&mut garden, "Nothing", &[documents()]).0, "");
        let nothing = garden.document("Nothing");
        garden.app.value("docs.purge", json!({"id": nothing["id"]}));
        let (within, said) = begin(&mut garden, "Within", &[open(&made)]);
        assert_eq!(within, mark);
        let read_files = what == "files";
        assert_eq!(is_marked(&said), read_files, "{what}");
        assert_eq!(said["reading"], Value::Null, "no file was read");
        assert_eq!(begin(&mut garden, "Next", &[]).0, mark);
        // Suggestions too, which know only of files, and go by the burst. Ben hears
        // of it from Ana.
        let list = with_list(&[&format!("{title} | Early | done when: it grows")]);
        let replies = json!([asks(&[open(&made)]), says("@ben and you?"), says(&list)]);
        let said = garden.talk("@ana what now?", replies);
        assert_eq!(is_marked(&said[2]), read_files, "{what}");
        let tasks = garden.app.list(&garden.room.project)["suggestions"].clone();
        let last = tasks.as_array().expect("a list").last().cloned();
        assert_eq!(is_marked(&last.expect("one")), read_files, "{what}");
        for title in ["Within", "Next"] {
            let made = garden.document(title);
            garden.app.value("docs.purge", json!({"id": made["id"]}));
        }
    }
    assert_eq!(marks(&marked), ["read_files"]);
    assert_eq!(garden.app.call("test.rebuild", json!({})), true);
}

/// What is deleted for good is a text, and not that an agent has read it: what it
/// writes afterwards can still repeat it. That goes for the document, for the
/// message and for all of the session.
#[test]
fn a_purge_takes_the_text_and_leaves_the_marks() {
    let mut garden = Garden::new();
    let words = [Canary::new(), Canary::new()];
    let [title, text] = &words;
    let session = garden.session.clone();
    let made = garden.marked("web", &title.0, &format!("{}\n", text.0));
    let id = json!({"id": made["id"]});

    // Not while an agent is at it, because its next request has the text again.
    let look = json!([asks(&[open(&made)]), {"text": ["It says"], "open": true}]);
    garden.say("@ana read it.", look);
    garden.app.until_text("It says");
    let rows = "SELECT count(*) FROM message_read_document";
    assert_eq!(garden.app.number(rows), 1);
    assert_eq!(garden.app.code("docs.purge", id.clone()), "session_busy");
    garden.app.more("openai", json!({"text": [" little."]}));
    garden.app.until("burst.finished");
    let said = garden.app.page(&session)["messages"].clone();
    let said = said
        .as_array()
        .expect("a list")
        .last()
        .expect("one")
        .clone();
    let change = json!([{"append": "More"}]);
    let edits = asks(&[edit(&made, 2, &change)]);
    let wrote_in = garden.talk("@ana add to it.", json!([edits, says("Done.")]));
    assert_eq!(wrote(&wrote_in[1]), [(json!(title.0), json!(3))]);

    let data: PathBuf = garden.engine.data_dir();
    let all = [title, text];
    assert!(!files_with(&data, &all).is_empty());
    assert_eq!(garden.app.value("docs.purge", id)["finished"], true);
    let next = |garden: &mut Garden, title: &str| {
        assert_eq!(files_with(&data, &all), [""; 0], "{title}");
        assert!(
            !all.iter()
                .any(|it| it.is_in(garden.engine.log().as_bytes()))
        );
        assert_eq!(garden.app.number(rows), 1, "{title}");
        let new = asks(&[create(title, "Text\n")]);
        garden.talk("@ana write.", json!([new, says("Done.")]));
        assert_eq!(marks(&garden.document(title)), ["read_web"], "{title}");
    };
    next(&mut garden, "After the document");
    let purged = json!([{"id": made["id"], "title": "purged", "version": 3}]);
    let page = garden.since(wrote_in[1]["id"].as_str().expect("an id"));
    assert_eq!(page[0]["documents"], purged);
    garden.app.value("message.purge", json!({"id": said["id"]}));
    next(&mut garden, "After the message");
    garden.app.value("session.purge", json!({"id": session}));
    next(&mut garden, "After the session");
    assert_eq!(garden.app.call("test.rebuild", json!({})), true);
    assert_eq!(garden.app.number(rows), 1);
}
