//! What comes after files were read: a suggestion or a question that an agent
//! writes then says so, wherever it goes. And who is told that agents can read.

mod chat;
mod common;
mod decisions;
mod delivery;
mod reading;
mod tasks;
mod workspace;

// The desk of these tests is made for projects with a workspace of their own.
mod projws;

use chat::{Room, Talk, line};
use common::Engine;
use decisions::{Decide, asking};
use delivery::Follower;
use goober_chat::abilities::WITHOUT_FILES;
use reading::{answers, asks, read, says, search, tools};
use serde_json::{Value, json};
use tasks::{Build, Plan, with_list};
use tempfile::TempDir;
use workspace::{App, folders, id};

/// Two agents in a folder that they may read.
struct Shop {
    app: Follower,
    room: Room,
    project: String,
    session: String,
    dir: TempDir,
    engine: Engine,
}

impl Shop {
    fn new() -> Self {
        let engine = decisions::start();
        let mut app = Follower::enter(&engine);
        let room = decisions::room(&mut app, &["ana", "ben"]);
        let (dir, project, session) = decisions::another_project(&mut app, &room.agents);
        std::fs::write(dir.path().join("notes.txt"), "Peas go first.\n").expect("writes");
        app.run("fake.reading", json!({"live": true, "call_ms": 120_000}));
        let yes = json!({"id": project, "on": true});
        app.value("project.set_agent_reading", yes);
        Self {
            app,
            room,
            project,
            session,
            dir,
            engine,
        }
    }

    /// Say this and let it be answered, by whichever agents come up.
    fn talk(&mut self, text: &str, replies: Value) -> Vec<Value> {
        self.app.script("openai", replies);
        let said = self.app.say(&self.session, text);
        self.app.until("burst.finished");
        let page = self.app.page(&self.session);
        let all = page["messages"].as_array().expect("a list").iter();
        all.skip_while(|it| it["id"] != *said).cloned().collect()
    }
}

/// Ana looks at a file and asks Ben, who writes this without having looked at
/// anything.
fn second_hand(says_ben: &str) -> Value {
    json!([
        asks(&[read("notes.txt")]),
        says("Peas come first. @ben what do you think?"),
        says(says_ben),
    ])
}

fn is_marked(it: &Value) -> bool {
    it["after_reading"] == true
}

/// AC9. The mark goes by the burst: an agent that only heard of it can be steered
/// by what it heard as well.
#[test]
fn blocks_after_reading_are_marked() {
    let mut shop = Shop::new();
    let (project, session) = (shop.project.clone(), shop.session.clone());

    // Nobody has read anything, whatever the text claims.
    let list = with_list(&["Sow beans | after_reading: true | done when: they grow"]);
    let said = shop.talk("@ana go on.", json!([says(&list)]));
    assert!(!is_marked(&said[1]));
    let question = asking("Which bed?", &["Left", "Right"]);
    shop.talk("@ana and?", json!([says(&question)]));

    let list = with_list(&["Sow peas | Early | done when: they grow"]);
    let said = shop.talk("@ana look and ask Ben.", second_hand(&list));
    assert_eq!(said.len(), 3, "{said:?}");
    assert_eq!(said[1]["reading"]["files"], 1);
    assert_eq!(said[2]["reading"], Value::Null, "Ben has read nothing");
    assert!(is_marked(&said[1]) && is_marked(&said[2]) && !is_marked(&said[0]));
    let question = asking("Which row?", &["First", "Last"]);
    shop.talk("@ana look and ask Ben.", second_hand(&question));

    let app = &mut shop.app;
    let waiting = app.list(&project)["suggestions"].clone();
    let titles = |of: bool| {
        let all = waiting.as_array().expect("a list").iter();
        let all = all.filter(|it| is_marked(it) == of);
        all.map(|it| it["title"]["text"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(false), ["Sow beans"]);
    assert_eq!(titles(true), ["Sow peas"]);
    let open = app.decisions(&project)["open"].clone();
    let asked: Vec<_> = open.as_array().expect("a list").iter().collect();
    let asked = asked
        .iter()
        .map(|it| (it["question"]["text"].clone(), is_marked(it)));
    let wanted = [(json!("Which bed?"), false), (json!("Which row?"), true)];
    assert_eq!(asked.collect::<Vec<_>>(), wanted);

    // In the inbox, for each thing that waits there.
    let inbox = app.inbox();
    let of = |kind: &str| {
        let items = inbox["items"].as_array().expect("a list").iter();
        items.filter(|it| it["kind"] == kind).collect::<Vec<_>>()
    };
    let decisions = of("decision_open");
    let marked = decisions.iter().map(|it| &it["detail"]["decision"]);
    assert_eq!(marked.filter(|it| is_marked(it)).count(), 1);
    let text = json!(of("tasks_suggested")).to_string();
    assert_eq!(text.matches("\"after_reading\":true").count(), 1, "{text}");

    // Into the plan and onto the page that is confirmed.
    for task in waiting.as_array().expect("a list") {
        let there = app.accept(task).expect("accepts");
        assert_eq!(is_marked(&there), is_marked(task));
    }
    let review = app.review_of(&project, &session);
    let marks = review["tasks"].as_array().expect("a list").iter();
    let marks: Vec<_> = marks.map(|it| is_marked(&it["task"])).collect();
    assert_eq!(marks, [false, true]);

    // What a build would be told of the decisions.
    app.choose(&open[1], 1).expect("chooses");
    let nothing = json!({"decided": [], "open": [], "left_out": 0});
    let held = json!({"session": session, "held": nothing});
    let told = app.call("test.since_preview", held);
    assert!(is_marked(&told["decided"][0]), "{told}");
    assert!(!is_marked(&told["open"][0]), "{told}");
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// AC9. Nobody gets rid of it by writing something else over it, and it comes
/// along when the new text was written after reading.
#[test]
fn an_edit_does_not_remove_the_mark() {
    let mut shop = Shop::new();
    let (project, session) = (shop.project.clone(), shop.session.clone());
    let list = with_list(&["Sow peas | Early | done when: they grow"]);
    shop.talk("@ana look and ask Ben.", second_hand(&list));
    let found = shop.app.list(&project)["suggestions"][0].clone();
    let marked = id(&shop.app.accept(&found).expect("accepts"));
    let plain = id(&shop.app.add(&project, "Dig"));
    assert!(!is_marked(&shop.app.task(&plain)));

    // An agent that knows nothing of what was read, because it is in another
    // conversation. The task is in the plan of that one by now.
    let other = decisions::another_session(&mut shop.app, &project, &shop.room.agents);
    shop.app.says(&other, None, "Hello.");
    shop.app.move_to(&marked, Some(&other)).expect("moves");
    let new = compared(&mut shop.app, &project, &other, "replace #1 | Better");
    assert_eq!(new["suggestion"]["kind"], "replace", "{new}");
    assert!(!is_marked(&new));
    let after = shop.app.accept(&new).expect("accepts");
    assert_eq!(
        (&after["id"], &after["title"]["text"]),
        (&json!(marked), &json!("Better"))
    );
    assert!(is_marked(&after));
    // The user's own words neither.
    let edit = json!({
        "task_id": marked, "revision": after["revision"], "title": "Mine", "details": "",
        "done_when": "",
    });
    assert!(is_marked(&shop.app.value("tasks.edit", edit)));

    // Whoever compares the plan with the conversation has read all of it.
    let new = compared(&mut shop.app, &project, &session, "replace #2 | Dig deep");
    assert!(is_marked(&new));
    let after = shop.app.accept(&new).expect("accepts");
    assert_eq!(
        (&after["id"], &after["title"]["text"]),
        (&json!(plain), &json!("Dig deep"))
    );
    assert!(is_marked(&after));
    assert!(is_marked(&compared(
        &mut shop.app,
        &project,
        &session,
        "Water"
    )));

    let question = asking("Which row?", &["First", "Last"]);
    shop.talk("@ana look and ask Ben.", second_hand(&question));
    let open = shop.app.the_open_one(&project);
    let edited = shop.app.edit(&open, "Which one?", &["This", "That"]);
    assert!(is_marked(&edited.expect("edits")));
    assert_eq!(shop.app.call("test.rebuild", json!({})), true);
}

/// Let an agent compare the plan of a session with what was said there, and
/// return what it suggests.
fn compared(app: &mut Follower, project: &str, session: &str, start: &str) -> Value {
    let list = with_list(&[&format!("{start} | Because | done when: it is")]);
    app.script("openai", json!([says(&list)]));
    let check = json!({
        "session_id": session, "thread_id": null, "shown_micro_usd": u64::MAX,
    });
    let answer = app.value("tasks.check", check);
    assert_eq!(answer["counts"]["suggested"], 1, "{answer}");
    let list = app.list(project)["suggestions"].clone();
    list.as_array()
        .expect("a list")
        .last()
        .expect("one")
        .clone()
}

/// AC25. What was read stays read: in a thread that begins with the reply, in
/// what comes back from one, and after the messages are deleted.
#[test]
fn reading_is_remembered_in_a_conversation() {
    let mut shop = Shop::new();
    let (project, session) = (shop.project.clone(), shop.session.clone());
    let before = shop.talk("@ana hello", json!([says("Hello.")]));
    let hello = id(&before[1]);
    let read = shop.talk(
        "@ana look",
        json!([asks(&[read("notes.txt")]), says("Peas.")]),
    );
    let peas = id(&read[1]);
    let app = &mut shop.app;
    // One thread from before anything was read, and one from after.
    for (from, wanted) in [(&hello, false), (&peas, true)] {
        let thread = app.fork(&session, None, from);
        app.says(&session, Some(&thread), "Nothing new.");
        let marks = |app: &mut Follower| came_back(app, &session, &thread);
        assert_eq!(marks(app), wanted, "{from}");
    }
    app.value("message.purge", json!({"id": peas}));
    let thread = app.fork(&session, None, &peas);
    app.says(&session, Some(&thread), "Still nothing.");
    assert!(came_back(app, &session, &thread), "after a purge");
    // A new conversation of the same project has nothing of it.
    let other = decisions::another_session(app, &project, &shop.room.agents);
    let hello = app.says(&other, None, "Hello.");
    let thread = app.fork(&other, None, &hello);
    app.says(&other, Some(&thread), "Nothing.");
    assert!(!came_back(app, &other, &thread));
}

/// End a thread with what an agent said in it, and see whether what comes back
/// is marked.
fn came_back(app: &mut Follower, session: &str, thread: &str) -> bool {
    app.merge(thread, json!({"mode": "full"})).expect("merges");
    let page = app.page(session);
    let last = page["messages"].as_array().expect("a list").last().cloned();
    is_marked(&last.expect("a message"))
}

/// AC10 and FR-R3. Nobody reads anything before the user was told of it.
#[test]
fn not_told_sends_no_tools() {
    let mut shop = Shop::new();
    let folder = |app: &mut Follower, room: &Room, more: Value| {
        let sql = format!(
            "SELECT channel_id FROM project WHERE id = '{}'",
            room.project
        );
        let channel = app.query(&sql)[0][0].clone();
        let (dir, path) = folders();
        std::fs::write(path.join("notes.txt"), "Peas go first.\n").expect("writes");
        let mut new = json!({
            "channel_id": channel, "name": "New", "purpose": "",
            "workspace": {"kind": "folder", "path": path},
        });
        let more = more.as_object().expect("an object").clone();
        new.as_object_mut().expect("an object").extend(more);
        (dir, app.value("project.create", new))
    };
    let mut check = |more: Value, state: &str, has_tools: bool| {
        let (_dir, project) = folder(&mut shop.app, &shop.room, more);
        assert_eq!(project["agent_reading"], state);
        let project = id(&project);
        let session = decisions::another_session(&mut shop.app, &project, &shop.room.agents);
        shop.session.clone_from(&session);
        // A stand-in that asks for a file, as a model might that was never given a
        // tool.
        let replies = json!([asks(&[read("notes.txt")]), says("Peas.")]);
        let said = shop.talk("@ana look", replies);
        let requests = shop.app.requests("openai");
        let first = &requests[requests.len() - if has_tools { 2 } else { 1 }];
        assert_eq!(!tools(first).is_empty(), has_tools, "{state}");
        let told = json!(WITHOUT_FILES).to_string();
        let told = told.trim_matches('"');
        assert_eq!(first["system"].to_string().contains(told), !has_tools);
        if has_tools {
            assert_eq!(line(&said[1]), "agent: Peas.");
        } else {
            assert_eq!(said[1]["reading"], Value::Null);
        }
        project
    };
    check(json!({"agent_reading": true}), "on", true);
    check(json!({"agent_reading": false}), "off", false);
    // Made by something that knows nothing of the question.
    let project = check(json!({}), "not_told", false);
    // Every way into it is the user's own.
    for on in [true, false, true] {
        let state = if on { "on" } else { "off" };
        let params = json!({"id": project, "on": on});
        let set = shop.app.value("project.set_agent_reading", params);
        assert_eq!(set["agent_reading"], state);
    }
    for wrong in [json!({"id": project}), json!({"id": project, "on": "yes"})] {
        let code = shop.app.code("project.set_agent_reading", wrong);
        assert_eq!(code, "bad_params");
    }
    let params = json!({"id": "x", "on": true});
    assert_eq!(
        shop.app.code("project.set_agent_reading", params),
        "project_not_found"
    );
    assert_eq!(shop.app.call("test.rebuild", json!({})), true);
}

/// An agent can have the tools of one switch and not those of the other. A model that
/// asks for one of those all the same gets nothing. The stand-in passes on every call,
/// also one that a real provider's would be refused for before it gets here.
#[test]
fn a_tool_of_the_other_switch_does_nothing() {
    let mut shop = Shop::new();
    let ana = shop.room.agents[0].clone();
    let project = shop.project.clone();
    let set = |app: &mut Follower, reads: bool, plans: bool| {
        let params = json!({"id": project, "on": reads});
        app.value("project.set_agent_reading", params);
        let params = json!({"id": ana, "on": plans});
        app.value("agent.set_plan_documents", params);
    };
    let write = json!({"tool": "create_document",
                       "arguments": {"title": "Beds", "text": "Beans"}});
    let list = json!({"tool": "list_documents", "arguments": {}});
    let search = search("Peas");
    let documents = json!({"project_id": project, "scope": "all", "state": "active"});

    // It may write a plan and look at no file.
    set(&mut shop.app, false, true);
    let calls = [read("notes.txt"), search, write.clone()];
    let said = shop.talk("@ana look", json!([asks(&calls), says("Done.")]));
    assert_eq!(said[1]["reading"], Value::Null);
    assert_ne!(said[1]["after_reading"], true);
    let requests = shop.app.requests("openai");
    let last = &requests[requests.len() - 1];
    assert!(!last.to_string().contains("Peas go first"), "{last}");
    let [reads, searches, writes] = &answers(last)[0][..] else {
        panic!("{last}");
    };
    assert!(reads.contains("don't have this tool"), "{reads}");
    assert_eq!(searches, reads);
    assert!(!writes.contains("don't have this tool"), "{writes}");
    let there = shop.app.call("docs.list", documents.clone());
    assert_eq!(there["items"].as_array().expect("a list").len(), 1);

    // And the other way round.
    set(&mut shop.app, true, false);
    let calls = [write, list, read("notes.txt")];
    let said = shop.talk("@ana look again", json!([asks(&calls), says("Done.")]));
    assert_eq!(said[1]["reading"]["files"], 1);
    let requests = shop.app.requests("openai");
    let last = &answers(&requests[requests.len() - 1])[0];
    assert!(last[0].contains("don't have this tool"), "{last:?}");
    assert_eq!(last[1], last[0]);
    assert!(last[2].contains("Peas go first"), "{last:?}");
    let there = shop.app.call("docs.list", documents);
    assert_eq!(there["items"].as_array().expect("a list").len(), 1);
}

/// The user's answer is on disk, and so is that there was none.
#[test]
fn the_answer_is_kept() {
    let shop = Shop::new();
    let Shop {
        engine,
        project,
        room,
        dir,
        ..
    } = shop;
    let engine = decisions::crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    let of = |app: &mut Follower, project: &str| {
        let found = app.value("project.agent_reading", json!({"id": project}));
        found["agent_reading"].clone()
    };
    assert_eq!(of(&mut app, &project), "on");
    assert_eq!(of(&mut app, &room.project), "not_told");
    drop(dir);
}

/// Whoever is in the channel joins every new session. So before the first session it
/// is known already who would get what is read, and the user can be asked.
#[test]
fn those_of_the_channel_count() {
    let mut shop = Shop::new();
    let [ana, ben] = [0, 1].map(|at| shop.room.agents[at].clone());
    let app = &mut shop.app;
    app.value("agent.update", json!({"id": ben, "provider": "anthropic"}));
    let channel = json!({"name": "Garden", "purpose": "", "agents": [ben]});
    let channel = app.value("channel.create", channel)["id"].clone();
    let beds = tempfile::tempdir().expect("creates");
    let folder = json!({"kind": "folder", "path": beds.path()});
    let project = json!({"name": "Beds", "channel_id": channel, "workspace": folder});
    let project = app.value("project.create", project)["id"].clone();
    let of = |app: &mut Follower| {
        let found = app.value("project.agent_reading", json!({"id": project}));
        let all = found["places"].as_array().expect("a list").iter();
        let all = all.map(|it| it["provider"].as_str().expect("a name").to_owned());
        all.collect::<Vec<_>>()
    };
    assert_eq!(of(app), ["anthropic"]);
    let both = json!({"id": channel, "agents": [ana, ben]});
    app.value("channel.set_agents", both);
    assert_eq!(of(app), ["openai", "anthropic"]);
    app.value("agent.archive", json!({"id": ben}));
    assert_eq!(of(app), ["openai"]);
}

/// What the notice says: to whom it goes, and who can't.
#[test]
fn whom_it_goes_to() {
    let mut shop = Shop::new();
    let app = &mut shop.app;
    app.no_limits();
    let ben = shop.room.agents[1].clone();
    app.value("agent.update", json!({"id": ben, "provider": "anthropic"}));
    let project = json!({"id": shop.project});
    let found = app.value("project.agent_reading", project.clone());
    let places = |found: &Value| {
        let all = found["places"].as_array().expect("a list").iter();
        let all = all.map(|it| it["provider"].as_str().expect("a name").to_owned());
        all.collect::<Vec<_>>()
    };
    assert_eq!(places(&found), ["openai", "anthropic"]);
    let agents = found["agents"].as_array().expect("a list");
    assert_eq!(agents.len(), 2);
    assert_eq!(agents[0]["can_read"], "unknown");

    // One that has refused gets nothing, so nothing is said to go there.
    let refused = json!({"error": {"code": "rejected", "status": 400}});
    shop.talk("@ana look", json!([refused, says("Without then.")]));
    let app = &mut shop.app;
    let found = app.value("project.agent_reading", project.clone());
    assert_eq!(places(&found), ["anthropic"]);
    let ana = json!({"id": shop.room.agents[0]});
    let now = app.value("agent.file_access", ana.clone());
    assert_eq!(
        (&now["can_read"], &now["why_not"]),
        (&json!("no"), &json!("refused"))
    );
    // And there is a way back.
    let now = app.value("agent.try_files_again", ana.clone());
    assert_eq!(
        (&now["can_read"], &now["why_not"]),
        (&json!("unknown"), &Value::Null)
    );
    let again = json!([asks(&[read("notes.txt")]), says("Peas.")]);
    let said = shop.talk("@ana look", again);
    assert_eq!(said[1]["reading"]["files"], 1);
    let now = shop.app.value("agent.file_access", ana);
    assert_eq!(now["can_read"], "yes");
    let code = shop.app.code("agent.file_access", json!({"id": "x"}));
    assert_eq!(code, "agent_not_found");
    assert_eq!(shop.app.call("test.rebuild", json!({})), true);
}
