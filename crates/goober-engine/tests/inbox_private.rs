//! Who gets to read what of the decision inbox, and what is kept of it.

mod agents;
mod chat;
mod common;
mod delivery;
mod inbox;
mod layout;
mod projws;
mod tasks;
mod workspace;

use std::collections::{BTreeMap, BTreeSet};
use std::net::TcpListener;
use std::process::Command;

use agents::Yard;
use chat::Talk;
use goober_engine::describe_protocol;
use inbox::Desk;
use layout::another_window;
use projws::files_with;
use projws::inbox::{DAY, Decide, now, one_of};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

fn all_logged() -> Desk {
    let mut yard = Yard::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    yard.install(&yard.home().join("bin/claude"));
    Desk::of(yard)
}

/// AC3: the next engine has the list again, and says that it does not know what
/// was asked. That is nowhere.
#[test]
fn inbox_restart_honest() {
    for killed in [true, false] {
        let mut desk = all_logged();
        let words = Canary::new();
        desk.setup_failed("broken", "exit 7");
        let to_spend = desk.asks_to_spend();
        let (run, _tool) = desk.run_asks("asks", &words.0);
        let (idle, _idle) = desk.shop.start(&mut desk.yard, "idle");
        let shown = desk.app().one("run_asks");
        let asked = &shown["detail"]["question"]["question"]["text"];
        assert_eq!(*asked, words.0);
        let setup = desk.app().one("setup_failed");
        let burst = desk.app().one("burst_asks");
        // Whatever is done with the item, also that is kept without the text.
        desk.app().later(&shown, Some(now() + DAY)).expect("does");
        desk.app().unlater(&shown).expect("does");
        let refused = desk.app().click(&shown, "go_on");
        assert_eq!(refused, Err("not_answered_here".to_owned()));
        assert_eq!(files_with(&desk.yard.scene.engine, &[&words]), [""; 0]);

        desk.yard = desk.yard.next_engine(killed);
        let lost = desk.app().until_one("run_cut_off");
        assert_eq!(lost["about"]["run_id"], *run);
        assert_eq!(lost["detail"], json!({"run": {"question_lost": true}}));
        let note = "The question was not kept. Open the terminal.";
        assert_eq!(lost["note"], note);
        assert_eq!(lost["answers"], json!([]));
        assert_eq!(desk.app().one("setup_failed"), setup, "it is as it was");
        // Nothing is made up: agents do not go on by themselves, and a run that
        // did nothing has not failed.
        let inbox = desk.app().inbox();
        assert_eq!(inbox["count"]["open"], 2, "{idle} {inbox}");
        assert_eq!(desk.app().page(&to_spend)["burst"], Value::Null);
        // A click from before the restart does nothing.
        for (item, answer) in [(&burst, "go_on"), (&burst, "stop"), (&shown, "go_on")] {
            let refused = desk.app().click(item, answer);
            assert_eq!(refused, Err("item_stale".to_owned()));
        }
        assert_eq!(files_with(&desk.yard.scene.engine, &[&words]), [""; 0]);
        // Once the user has looked at it, it is gone and no news.
        desk.app().call("coding_run.seen", json!({"id": run}));
        assert_eq!(desk.app().inbox()["count"]["open"], 1);
        assert_eq!(desk.app().got("inbox.news", json!({})), json!({"news": []}));
    }
}

/// What agents, tools and the user wrote, one of each in an item.
struct Written {
    question: Canary,
    command: Canary,
    file: Canary,
    log: Canary,
    task: Canary,
    quote: Canary,
    tool: Canary,
    project: Canary,
    session: Canary,
}

impl Written {
    fn new() -> Self {
        let [question, command, file] = [(); 3].map(|()| Canary::new());
        let [log, task, quote] = [(); 3].map(|()| Canary::new());
        let [tool, project, session] = [(); 3].map(|()| Canary::new());
        Self {
            question,
            command,
            file,
            log,
            task,
            quote,
            tool,
            project,
            session,
        }
    }

    fn all(&self) -> [&Canary; 9] {
        [
            &self.question,
            &self.command,
            &self.file,
            &self.log,
            &self.task,
            &self.quote,
            &self.tool,
            &self.project,
            &self.session,
        ]
    }

    fn found_in(&self, text: &str) -> Vec<usize> {
        let all = self.all().into_iter().enumerate();
        all.filter(|(_, it)| it.is_in(text.as_bytes()))
            .map(|(number, _)| number)
            .collect()
    }

    /// Have all of it wait.
    fn wait(&self, desk: &mut Desk) -> agents::Tool {
        let hidden = |it: &Canary| format!("{}\u{202e}\u{200b}.", it.0);
        let project = desk.room.project.clone();
        // The user's own names have nothing hidden in them. That is refused.
        let name = json!({"id": project, "name": self.project.0});
        desk.app().value("project.rename", name);
        let agents = desk.room.agents.clone();
        let session = json!({
            "project_id": project, "agents": [agents[0], agents[1]], "title": self.session.0,
        });
        let session = id(&desk.app().value("session.create", session));
        desk.suggest(&[&hidden(&self.task)]);
        let said = format!("{}\nand more", hidden(&self.quote));
        desk.app().talk(&session, None, "@ben Go on.", &[&said]);
        desk.app().limits(json!(0), json!("off"));
        desk.app().say(&session, "@ana Go on.");
        desk.app().until("burst.waiting");
        // It prints one thing, and is another.
        let command = format!("cat log; : {}; exit 7", self.command.0);
        let scene = &mut desk.yard.scene;
        let (main, repository) = scene.repository("broken");
        projws::write(&main.join("log"), &self.log.0);
        projws::commit(&main, "two");
        let file = format!("{}.secret", self.file.0);
        projws::write(&main.join(&file), "word");
        scene.set_setup(&repository, Some(&command), &[&file]);
        let broken = scene.project(&repository, "broken", json!({}));
        assert_eq!(projws::state(&broken), "setup_failed");
        assert!(self.log.is_in(scene.log(&broken).to_string().as_bytes()));
        desk.request(Some(&hidden(&self.tool)));
        desk.run_asks("asks", &hidden(&self.question)).1
    }
}

/// AC8: text that somebody else wrote comes back as plain text in which nothing
/// is hidden, and goes nowhere else.
#[test]
fn inbox_untrusted_text() {
    let mut desk = all_logged();
    let mut other = another_window(&desk.yard.scene.engine);
    other.subscribe(0);
    let written = Written::new();
    let _tool = written.wait(&mut desk);
    let inbox = desk.app().inbox();
    let shown = |it: &Canary| format!("{}<U+202E><U+200B>.", it.0);
    let item = |kind: &str| one_of(&inbox, kind);
    // From this one it was taken out before, by the program that hooks run.
    let question = &item("run_asks")["detail"]["question"]["question"];
    assert_eq!(question["text"], format!("{}.", written.question.0));
    let task = &item("tasks_suggested")["detail"]["tasks"]["first"][0];
    assert_eq!(task["title"], shown(&written.task));
    let spend = item("burst_asks");
    let quote = format!("{}\nand more", shown(&written.quote));
    assert_eq!(spend["context"][0]["text"], quote);
    assert_eq!(spend["names"]["session"], written.session.0);
    assert_eq!(spend["names"]["project"], written.project.0);
    let request = &item("request")["detail"]["request"];
    assert_eq!(request["from"], shown(&written.tool));
    let setup = &item("setup_failed")["detail"]["setup"];
    let command = format!("cat log; : {}; exit 7", written.command.0);
    assert_eq!(setup["command"], command);
    let file = format!("{}.secret", written.file.0);
    assert_eq!(setup["copy_files"], json!([file]));
    // All that a setup prints stays in its own view.
    let text = inbox.to_string();
    assert_eq!(written.found_in(&text), [0, 1, 2, 4, 5, 6, 7, 8]);
    for hidden in ['\u{202e}', '\u{200b}', '\u{1b}'] {
        assert!(!text.contains(hidden));
    }

    // Put off and taken back, answered, and refused.
    for item in inbox["items"].as_array().expect("a list") {
        let until = Some(now() + DAY);
        let put_off = desk.app().later(item, until);
        assert_eq!(put_off.is_ok(), item["kind"] != "request");
        let _ = desk.app().unlater(item);
        for answer in ["stop", "run_setup_again"] {
            let _ = desk.app().click(item, answer);
        }
    }
    // Of what the engine tells by itself, only two things have a text: a reply
    // that is being written, and the question of a run. Both are for the app.
    // Messages keep their order, so all of them are there with the last event.
    let last = desk.app().agent("last");
    let mut told = vec![Value::Null];
    while told[told.len() - 1]["entity_id"] != *last {
        told.push(other.next());
    }
    assert!(told.iter().any(|it| it["kind"] == "inbox.changed"));
    let with_text = told.iter().filter(|it| {
        let text = it.to_string();
        !written.found_in(&text).is_empty()
    });
    let kinds: BTreeSet<_> = with_text.map(|it| it["kind"].as_str()).collect();
    let expected = [Some("coding_run.question"), Some("message.delta")];
    assert_eq!(kinds, BTreeSet::from(expected));
    let log = desk.yard.scene.engine.log();
    assert!(log.contains("inbox.later"), "it is written down");
    assert_eq!(written.found_in(&log), [0_usize; 0]);
    let events = desk
        .app()
        .query("SELECT group_concat(kind || payload) FROM events");
    assert_eq!(written.found_in(&events[0][0]), [0_usize; 0]);
    let later = "SELECT group_concat(kind || about || version) FROM inbox_later";
    let later = desk.app().query(later);
    assert_eq!(written.found_in(&later[0][0]), [0_usize; 0]);
}

/// The fields of each entry about the inbox in the registry of tools.
fn registry() -> BTreeMap<String, BTreeMap<String, String>> {
    let text = include_str!("../../../tools/registry/U50.toml");
    let entries = text.split("[[entry]]\n").skip(1).map(|entry| {
        let lines = entry.lines().filter_map(|line| line.split_once(" = "));
        let of = |(name, value): (&str, &str)| (name.to_owned(), value.trim_matches('"').into());
        let fields: BTreeMap<String, String> = lines.map(of).collect();
        (fields["method"].clone(), fields)
    });
    entries.collect()
}

/// AC9: what a tool can read has no text in it but Goober's own, and what it can
/// do is what the user can take back or has to click on.
#[test]
fn inbox_assistant_coverage() {
    let registry = registry();
    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("a list").iter();
    let methods = methods.map(|it| it["name"].as_str().expect("a name").to_owned());
    let methods: Vec<_> = methods.filter(|it| it.starts_with("inbox.")).collect();
    assert_eq!(registry.keys().cloned().collect::<Vec<_>>(), methods);
    let field = |method: &str, name: &str| registry[method].get(name).map(String::as_str);
    for (method, class, undo) in [
        ("inbox.later", "1", Some("inbox.unlater")),
        ("inbox.unlater", "1", Some("inbox.later")),
        ("inbox.answer", "2", None),
    ] {
        assert_eq!(field(method, "class"), Some(class));
        assert_eq!(field(method, "undo"), undo);
        assert_eq!(field(method, "reads"), None);
    }
    let everybody = "{ assistant = true, mcp_look = true, mcp_change = true }";
    let assistant = "{ assistant = true, mcp_look = false, mcp_change = false }";
    let nobody = "{ assistant = false, mcp_look = false, mcp_change = false }";
    for (method, who) in [
        ("inbox.answer", assistant),
        ("inbox.count", assistant),
        ("inbox.items", nobody),
        ("inbox.later", assistant),
        ("inbox.list", everybody),
        ("inbox.news", nobody),
        ("inbox.unlater", assistant),
    ] {
        assert_eq!(field(method, "exposure"), Some(who), "{method}");
    }

    let mut desk = Desk::new();
    let written = Written::new();
    let _tool = written.wait(&mut desk);
    let list = desk.app().got("inbox.list", json!({}));
    let rows = list["rows"].as_array().expect("a list");
    assert_eq!(rows.len(), 5);
    assert_eq!(written.found_in(&list.to_string()), [0_usize; 0]);
    // Not even an escaped one, and no field but these.
    let fields = [
        "class",
        "count",
        "id",
        "kind",
        "later",
        "project_id",
        "since",
        "title",
        "version",
        "waits",
    ];
    for row in rows {
        let names: Vec<_> = row.as_object().expect("an object").keys().collect();
        assert_eq!(names, fields);
    }
    let count = desk.app().got("inbox.count", json!({}));
    assert_eq!(count, list["count"]);
    // Nor an amount: how much may be spent is between the user and the app.
    let spent = desk.app().call("usage.today", json!({}))["spent_micro_usd"].clone();
    let limit = spent.as_u64().expect("a number") - 1;
    desk.app().limits(json!("off"), json!(limit));
    let day = json!({"day": {"spent_micro_usd": spent, "limit_micro_usd": limit}});
    assert_eq!(desk.app().one("day_limit")["detail"], day);
    let list = desk.app().got("inbox.list", json!({}));
    let rows = list["rows"].as_array().expect("a list").iter();
    let row = rows.clone().find(|it| it["kind"] == "day_limit");
    let version = row.expect("one")["version"].as_str().expect("a text");
    let amounts = [spent.to_string(), limit.to_string()];
    assert!(
        version
            .split('.')
            .all(|it| !amounts.contains(&it.to_owned()))
    );
    // A run that asks has no answer for anybody.
    let run = desk.app().one("run_asks");
    assert_eq!(run["answers"], json!([]));
    assert_eq!(
        run["open"],
        json!({"place": "run", "label": "Open terminal"})
    );
    let refused = desk.app().click(&run, "go_on");
    assert_eq!(refused, Err("not_answered_here".to_owned()));
}

/// AC10: nobody is asked what comes first, and nothing leaves the computer.
#[test]
fn inbox_no_model() {
    let mut desk = Desk::new();
    let written = Written::new();
    let _tool = written.wait(&mut desk);
    let listener = TcpListener::bind("127.0.0.1:0").expect("listens");
    listener.set_nonblocking(true).expect("does");
    let address = listener.local_addr().expect("an address");
    let proxy = json!({"address": format!("http://{address}"), "no_key": true});
    desk.app().call("litellm.set", proxy);
    let asked = |desk: &mut Desk| {
        let all = ["openai", "anthropic", "fireworks"];
        all.map(|provider| desk.app().requests(provider).len())
    };
    let before = asked(&mut desk);
    assert!(before[0] > 0, "they are counted");
    let events = desk.app().number("SELECT count(*) FROM events");
    let first = desk.app().inbox();
    for item in first["items"].as_array().expect("a list") {
        for method in ["inbox.items", "inbox.list", "inbox.count", "inbox.news"] {
            desk.app().got(method, json!({}));
        }
        if item["kind"] != "request" {
            desk.app().later(item, Some(now() + DAY)).expect("does");
            desk.app().unlater(item).expect("does");
        }
    }
    assert_eq!(desk.app().inbox(), first);
    assert_eq!(asked(&mut desk), before);
    let now = desk.app().number("SELECT count(*) FROM events");
    assert_eq!(now, events, "to read it changes nothing");
    let nobody = listener.accept().expect_err("nobody has connected");
    assert_eq!(nobody.kind(), std::io::ErrorKind::WouldBlock);
    let pid = desk.yard.scene.engine.pid().to_string();
    let sockets = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pid, "-i"])
        .output()
        .expect("runs lsof");
    assert_eq!(String::from_utf8_lossy(&sockets.stdout), "");
}

/// Whatever is sent to these methods, it is in no refusal and in no log.
#[test]
fn inbox_nothing_logged() {
    let mut desk = all_logged();
    let words = Canary::new();
    let word = &words.0;
    let (_, _tool) = desk.run_asks("asks", word);
    let shown = desk.app().one("run_asks");
    let (own, version) = (&shown["id"], &shown["version"]);
    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    for params in [
        json!({}),
        json!(word),
        json!({ word: word }),
        json!({"id": word, "version": word, "answer": word, "until": word}),
        json!({"id": own, "version": word, "until": 5}),
        json!({"id": word, "version": version, "until": null}),
        json!({"id": format!("run_asks:{word}"), "version": version}),
        json!({"id": own, "version": word, "answer": "go_on"}),
        json!({"id": own, "version": version, "answer": word}),
        json!({"id": own, "version": version, "answer": "stop"}),
        json!({"id": own, "version": version, "until": 5}),
        json!({"id": own, "version": version, "until": null}),
        json!({"id": own, "version": version}),
    ] {
        for method in describe_protocol()["methods"].as_array().expect("a list") {
            let name = method["name"].as_str().expect("a name");
            if !name.starts_with("inbox.") {
                continue;
            }
            called.insert(name.to_owned());
            let answer = desk.app().ask(name, params.clone());
            if answer["error"].is_object() {
                failures.push(answer["error"].to_string());
            }
        }
    }
    assert_eq!(called.len(), 7);
    assert!(failures.len() > 30, "{}", failures.len());
    for failure in failures {
        assert!(!words.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    assert_eq!(files_with(&desk.yard.scene.engine, &[&words]), [""; 0]);
}
