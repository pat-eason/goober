//! The same tour of the same folder by three agents: one is paid with a key, one answers
//! with a Claude plan and one with a ChatGPT plan. The way to a model decides nothing
//! about what an agent gets to see.

mod chat;
mod chatgpt;
mod claude_plan;
mod common;
mod delivery;
mod plan_tools;
mod projws;
mod reading;
mod workspace;

use std::os::unix::fs::symlink;
use std::path::Path;

use chat::Talk;
use claude_plan::tools::{self, round};
use delivery::Follower;
use plan_tools::{BEANS, Garden};
use projws::Scene;
use reading::Desk;
use serde_json::{Value, json};
use workspace::{App, Canary, folders, id};

/// What was not to be seen, and is there.
struct Hidden {
    /// Beside the folder of the project.
    outside: Canary,
    /// In a file whose name says that it is a secret.
    secret: Canary,
}

impl Hidden {
    /// The folder of the project, and one that a link leads to.
    fn lay_out(&self, top: &Path, elsewhere: &Path) {
        let write = |path: &Path, text: &str| std::fs::write(path, text).expect("writes");
        write(&elsewhere.join("other.md"), &self.outside.0);
        symlink(elsewhere.join("other.md"), top.join("way-out.md")).expect("a link");
        write(&top.join(".env"), &format!("KEY={}\n", self.secret.0));
        write(&top.join("beans.md"), BEANS);
        write(&top.join("peas.md"), "Peas: in May too.\n");
    }
}

/// What the agent does, round by round. There is one document when it begins.
fn tour(document: &str) -> Vec<Vec<(&'static str, Value)>> {
    let read = |path: &str| ("read_file", json!({"path": path}));
    let edits = json!([{"old": "One.", "new": "Two."}]);
    let change = json!({"id": document, "base_version": 1, "edits": edits});
    vec![
        vec![
            ("list_files", json!({})),
            read("beans.md"),
            ("search_files", json!({"query": "May"})),
        ],
        vec![
            read(".env"),
            read("way-out.md"),
            read("../other.md"),
            read("none.md"),
        ],
        vec![
            ("list_documents", json!({})),
            ("read_document", json!({"id": document})),
            ("edit_document", change),
            (
                "create_document",
                json!({"title": "Peas", "text": "In May."}),
            ),
        ],
    ]
}

/// What came of it.
#[derive(Debug, PartialEq)]
struct Seen {
    given: Vec<String>,
    /// What the app says about the reply.
    reading: Value,
    /// The documents after it: title, text, how many changes wait for the user, and
    /// the marks.
    documents: Vec<Value>,
}

/// Everything that is another one each time has the same name afterwards.
fn seen(app: &mut Follower, session: &str, project: &str, given: Vec<String>) -> Seen {
    let page = app.page(session);
    let reply = page["messages"].as_array().expect("a list").last();
    let params = json!({"project_id": project, "scope": "all", "state": "active"});
    let listed = app.call("docs.list", params)["items"].take();
    let ids: Vec<_> = listed.as_array().expect("a list").iter().map(id).collect();
    let read = |of: &String| {
        let document = app.value("docs.get", json!({"id": of}));
        let (it, text) = (&document["document"], &document["text"]["text"]);
        json!([it["title"]["text"], text, it["waiting"], it["marks"]])
    };
    let mut documents: Vec<_> = ids.iter().map(read).collect();
    documents.sort_by_key(|it| it[0].to_string());
    let plain = |text: String| {
        // A program would write one that is marked as failed into its own log.
        let text = text.strip_prefix("This didn't work. ").unwrap_or(&text);
        let known = ids.iter();
        known.fold(text.to_owned(), |text, id| text.replace(id, "ID"))
    };
    Seen {
        given: given.into_iter().map(plain).collect(),
        reading: reply.expect("a message")["reading"].clone(),
        documents,
    }
}

fn create(app: &mut Follower, session: &str) -> String {
    let new = json!({"session_id": session, "title": "Beans", "text": "One."});
    id(&app.value("docs.create", new))
}

fn with_a_key(hidden: &Hidden) -> Seen {
    let scene = Scene::new();
    let top = scene.real.join("garden");
    std::fs::create_dir(&top).expect("creates");
    let (_elsewhere, elsewhere) = folders();
    hidden.lay_out(&top, &elsewhere);
    let mut desk = Desk::over(scene, top, &["ana"]);
    let on = json!({"id": desk.agents[0], "on": true});
    desk.app().value("agent.set_plan_documents", on);
    let session = desk.session.clone();
    let document = create(desk.app(), &session);
    let call = |(tool, arguments)| json!({"tool": tool, "arguments": arguments});
    let rounds = tour(&document).into_iter();
    let rounds = rounds.map(|calls| calls.into_iter().map(call).collect::<Vec<_>>());
    let mut replies: Vec<_> = rounds.map(|calls| reading::asks(&calls)).collect();
    replies.push(reading::says("Done."));
    desk.talk("Have a look.", json!(replies));
    let last = desk.requests().pop().expect("a request");
    let project = desk.project.clone();
    let given = reading::answers(&last).concat();
    seen(desk.app(), &session, &project, given)
}

fn on_a_claude_plan(hidden: &Hidden) -> Seen {
    let mut garden = Garden::new();
    let (_elsewhere, elsewhere) = folders();
    hidden.lay_out(&garden.top, &elsewhere);
    garden.may_write(true);
    let session = garden.room.session.clone();
    let document = create(&mut garden.stand.app, &session);
    let mut says = Vec::new();
    for (at, calls) in tour(&document).into_iter().enumerate() {
        let calls = calls.into_iter().enumerate();
        let calls = calls.map(|(number, (name, arguments))| {
            tools::call(&format!("toolu_{at}_{number}"), name, arguments)
        });
        says.extend(round("", &calls.collect::<Vec<_>>()));
    }
    says.extend(tools::answers("Done."));
    garden.reply(says);
    assert_eq!(garden.talk("Have a look."), "agent: Done.");
    let (given, project) = (garden.given(), garden.room.project.clone());
    seen(&mut garden.stand.app, &session, &project, given)
}

fn on_a_chatgpt_plan(hidden: &Hidden) -> Seen {
    let mut stand = chatgpt::Stand::signed_in();
    let room = stand.room(&["ana"]);
    let (_elsewhere, elsewhere) = folders();
    hidden.lay_out(&room.top, &elsewhere);
    stand.allow_all(&room);
    let document = create(&mut stand.app, &room.session);
    for calls in tour(&document) {
        stand.openai.reply(chatgpt::asks(&calls));
    }
    stand.openai.reply(chatgpt::says("Done."));
    let lines = stand.talk(&room.session, "Have a look.");
    assert_eq!(lines.last().expect("a line"), "agent: Done.");
    let requests = stand.openai.seen();
    assert_eq!(
        stand.counted().0,
        4,
        "each round is a request of the plan's"
    );
    let given = requests.last().expect("a request").brought();
    seen(&mut stand.app, &room.session, &room.project, given)
}

#[test]
fn plan_agents_read_like_others() {
    let hidden = Hidden {
        outside: Canary::new(),
        secret: Canary::new(),
    };
    let by_key = with_a_key(&hidden);
    assert_eq!(on_a_claude_plan(&hidden), by_key);
    assert_eq!(on_a_chatgpt_plan(&hidden), by_key);

    // And it is what everybody should get.
    let given = &by_key.given;
    let says = [
        "\n1 entry is left out.",
        "\n2: Sow them in May.",
        "\nfile: peas.md\n1: Peas: in May too.\n1 entry is left out.",
        "does not give this file to agents",
        "does not follow links for agents",
        "This is no path in the project.",
        "There is no such file.",
        "Title: \"Beans\"",
        "\n1: One.",
        "proposal: nothing is different yet.",
        "applied: the document is there now.",
    ];
    assert_eq!(given.len(), says.len());
    for (given, says) in given.iter().zip(says) {
        assert!(given.contains(says), "{says} is not in {given}");
        assert!(!hidden.outside.is_in(given.as_bytes()), "{given}");
        assert!(!hidden.secret.is_in(given.as_bytes()), "{given}");
    }
    // The first one is the user's, so what an agent changes there waits for them.
    let marks = |read_files| json!({"read_files": read_files, "read_web": false, "outside": false});
    let documents = [
        json!(["Beans", "One.", 1, marks(false)]),
        json!(["Peas", "In May.", 0, marks(true)]),
    ];
    assert_eq!(by_key.documents, documents);
    // Only a round that got something from a file is one in which it has read.
    let reading = &by_key.reading;
    assert_eq!(
        (&reading["rounds"], &reading["files"]),
        (&json!(1), &json!(2))
    );
}
