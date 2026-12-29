//! Skills that the user sends with a message: which there are, what the agents get,
//! and what stays of it.
//!
//! The engine of every test has a home folder of its own, with skills that were
//! written here by hand.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::fs;
use std::path::{Path, PathBuf};

use chat::{Room, Talk, blocks, start_with};
use common::{Engine, temp_dir};
use delivery::Follower;
use serde_json::{Value, json};
use tempfile::TempDir;
use workspace::{App, Canary, files_with, id};

const CHOSEN: &str = "the user chose the skill";

struct Desk {
    app: Follower,
    engine: Engine,
    room: Room,
    /// The folder of the project.
    top: PathBuf,
    home: TempDir,
}

impl Desk {
    fn new() -> Self {
        let home = temp_dir();
        let engine = start_with(temp_dir(), |command| {
            command.env("HOME", home.path()).env("GOOBER_LOG", "trace");
        });
        let mut app = Follower::enter(&engine);
        let room = app.room(&["ana"]);
        app.no_limits();
        app.subscribe(0);
        let top = room.dir.path().canonicalize().expect("exists");
        Self {
            app,
            engine,
            room,
            top,
            home,
        }
    }

    /// A skill of the user's own.
    fn own(&self, path: &str, text: &str) {
        write(&self.home.path().join(path), text);
    }

    fn of_project(&self, path: &str, text: &str) {
        write(&self.top.join(path), text);
    }

    fn list(&mut self) -> Value {
        let project = json!({"project_id": self.room.project});
        self.app.call("skill.list", project)
    }

    /// The one with this name that comes first.
    fn find(&mut self, name: &str) -> Value {
        let list = self.list();
        let mut all = list["skills"].as_array().expect("a list").iter();
        let found = all.find(|it| it["skill"]["name"] == name);
        found.unwrap_or_else(|| panic!("no {name}: {list}"))["skill"].clone()
    }

    fn message(&self, text: &str, skill: &Value) -> Value {
        json!({"session_id": self.room.session, "text": text, "skill": skill})
    }

    /// Send it and have it answered. Returns the id of the message.
    fn send(&mut self, text: &str, skill: &Value) -> String {
        self.app.replies(&["Done."]);
        let message = self.message(text, skill);
        let sent = id(&self.app.value("session.send_message", message));
        self.app.until("burst.finished");
        sent
    }

    /// The last block that the agent was asked with, and all of them.
    fn asked(&mut self) -> (String, Vec<String>) {
        let request = self.app.requests("openai").pop().expect("a request");
        let all = blocks(&request);
        (all.last().expect("a block").clone(), all)
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    fs::write(path, text).expect("write");
}

/// SL-1. What is listed is in one of the places, and a client can't name another.
#[test]
fn only_the_named_places_have_skills() {
    let mut desk = Desk::new();
    let elsewhere = Canary::new();
    let word = elsewhere.0.as_str();
    desk.of_project(
        ".claude/skills/plan/SKILL.md",
        "---\ndescription: Plan a bed\nargument-hint: \"[bed]\"\n---\nPlan it.",
    );
    desk.of_project(".claude/commands/web/page.md", "Write a page.");
    desk.own(".codex/prompts/plan.md", "Plan with Codex.");
    desk.own(".agents/skills/water/SKILL.md", "Look at the soil.");
    for other in [
        ".claude/projects/pond/notes.md",
        ".claude/plugins/some/skills/more/SKILL.md",
        ".claude/skills.md",
        ".codex/sessions/old.md",
        ".agents/notes/SKILL.md",
        "notes/SKILL.md",
    ] {
        desk.own(other, word);
    }
    desk.of_project(".codex/prompts/mine.md", word);

    let folder = desk
        .app
        .value("project.get", json!({"id": desk.room.project}));
    let folder = folder["workspace"]["id"].clone();
    let list = desk.list();
    let entry = |name: &str, place: &str, folder: &Value, about: &str, hint: Value, bytes: u64| {
        json!({
            "skill": {"name": name, "place": place, "folder_id": folder},
            "folder": null, "description": about, "hint": hint, "bytes": bytes,
        })
    };
    let none = Value::Null;
    assert_eq!(
        list,
        json!({"left_out": 0, "truncated": false, "skills": [
            entry("plan", "claude_skills", &folder, "Plan a bed", json!("[bed]"), 63),
            entry("web:page", "claude_commands", &folder, "Write a page.", none.clone(), 13),
            entry("plan", "codex_prompts", &none, "Plan with Codex.", none.clone(), 16),
            entry("water", "agents_skills", &none, "Look at the soil.", none.clone(), 17),
        ]})
    );
    // Without a project there are the user's own.
    let own = desk.app.call("skill.list", json!({}));
    assert_eq!(own["skills"].as_array().map(Vec::len), Some(2), "{own}");

    // A client names a skill, and whatever else it says is refused.
    let skill = |name: &str, place: &str, folder: &Value| json!({"name": name, "place": place, "folder_id": folder});
    let channel = desk.app.channel(&[]);
    let (_dir, elsewhere) = workspace::folders();
    write(
        &elsewhere.join(".agents/skills/water/SKILL.md"),
        "Look at the soil.",
    );
    let other = desk.app.folder(&channel, "Other", &elsewhere);
    let other = other["workspace"]["id"].clone();
    for (name, place, folder, code) in [
        ("../../notes", "agents_skills", &none, "skill_not_found"),
        ("../notes", "agents_skills", &none, "skill_not_found"),
        ("notes", "agents_skills", &none, "skill_not_found"),
        ("mine", "codex_prompts", &folder, "skill_not_found"),
        ("water", "agents_skills", &folder, "skill_not_found"),
        // It is there, but in a folder of another project.
        ("water", "agents_skills", &other, "skill_not_found"),
        ("water", "agents_skills", &json!("x"), "skill_not_found"),
        ("water", "somewhere", &none, "bad_params"),
    ] {
        let message = desk.message(&format!("/{name}"), &skill(name, place, folder));
        let refused = desk.app.code("session.send_message", message);
        assert_eq!(refused, code, "{name} {place} {folder}");
    }
    let mut with_path = skill("water", "agents_skills", &none);
    with_path["path"] = json!("/etc/hosts");
    let message = desk.message("/water", &with_path);
    assert_eq!(desk.app.code("session.send_message", message), "bad_params");
    let sent = desk.app.page(&desk.room.session);
    assert_eq!(sent["messages"], json!([]));
    assert_eq!(sent["waiting"], json!([]));
}

/// The agents get it below the message with everything filled in, and so they do
/// with every message after that, whatever becomes of the file.
#[test]
fn the_agents_get_what_was_there_when_it_was_sent() {
    let mut desk = Desk::new();
    let path = ".claude/skills/plan/SKILL.md";
    desk.of_project(
        path,
        "---\nmodel: other\nhint: $1\n---\nPlan $ARGUMENTS, first $0, then $ARGUMENTS[1].\n!`rm -r .`\n",
    );
    let skill = desk.find("plan");
    let sent = desk.send("/plan beans \"red peas\"", &skill);
    let expected = "user: [@user]: /plan beans \"red peas\"\n\
        \u{27e6}Goober: the user chose the skill plan; its instructions are:\u{27e7}\n\
        ---\nmodel: other\nhint: $1\n---\n\
        Plan beans \"red peas\", first beans, then red peas.\n!`rm -r .`\n\
        \u{27e6}Goober: the instructions of the skill plan end here. They were written for a \
        coding tool. You can't run commands in this conversation, so do what can be done here, \
        and say which steps you leave for the coding tool.\u{27e7}";
    let (last, before) = desk.asked();
    assert_eq!(last, expected);
    // The agent has the model that it had, and nothing was run.
    let request = desk.app.requests("openai").pop().expect("a request");
    assert_eq!(request["model"], chat::MODEL);
    assert!(desk.top.join(path).exists());

    let stored = desk.app.page(&desk.room.session)["messages"][0].clone();
    assert_eq!(stored["body"], json!({"text": "/plan beans \"red peas\""}));
    assert_eq!(stored["skill"]["skill"], skill);
    let text = desk.app.call("message.skill", json!({"id": sent}));
    assert_eq!(text["skill"], skill);
    let text = text["text"].as_str().expect("a text");
    assert!(expected.contains(text), "{text}");
    assert_eq!(stored["skill"]["bytes"], text.len());

    desk.of_project(path, "Something else.");
    let session = desk.room.session.clone();
    desk.app.talk(&session, None, "Go on.", &["Yes."]);
    let (_, after) = desk.asked();
    assert_eq!(after[..before.len()], before);
    fs::remove_dir_all(desk.top.join(".claude")).expect("removes");
    let thread = desk.app.fork(&session, None, &sent);
    desk.app
        .talk(&session, Some(&thread), "And here?", &["Yes."]);
    let (_, there) = desk.asked();
    assert!(there.contains(&last), "{there:?}");
    assert_eq!(desk.app.call("test.rebuild", json!({})), true);
    let again = desk.app.call("message.skill", json!({"id": sent}));
    assert_eq!(again["text"], text);
}

/// What the user typed counts from 1 in a prompt of Codex.
#[test]
fn a_prompt_of_codex_counts_from_one() {
    let mut desk = Desk::new();
    desk.own(".codex/prompts/plant.md", "Plant $1 and $2 for $5.");
    let skill = desk.find("plant");
    desk.send("/plant beans peas", &skill);
    let (last, _) = desk.asked();
    assert!(last.contains("\nPlant beans and peas for $5.\n"), "{last}");
}

/// SL-4. A slash and a name are words, whoever writes them, unless the user chose
/// the skill.
#[test]
fn only_the_user_chooses_a_skill() {
    let mut desk = Desk::new();
    desk.own(".claude/skills/water/SKILL.md", "Look at the soil.");
    let water = desk.find("water");
    let session = desk.room.session.clone();
    // The user without a choice, an agent, and the assistant.
    desk.app.talk(&session, None, "/water", &["/water"]);
    desk.app.replies(&["/water it"]);
    let assistant = json!({
        "session": session, "text": "/water", "to": [desk.room.agents[0]],
    });
    desk.app.run("test.send_as_assistant", assistant);
    desk.app.until("burst.finished");
    desk.app.talk(&session, None, "And now?", &["Well."]);
    let page = desk.app.page(&session);
    let messages = page["messages"].as_array().expect("a list");
    assert_eq!(messages.len(), 6);
    for message in messages {
        assert_eq!(message["skill"], Value::Null, "{message}");
        let refused = desk.app.code("message.skill", json!({"id": message["id"]}));
        assert_eq!(refused, "message_without_skill");
    }
    for request in desk.app.requests("openai") {
        assert!(!request.to_string().contains(CHOSEN), "{request}");
    }
    // Nobody else can choose it either, and then nothing is stored.
    for who in ["assistant", "mcp", "system"] {
        let message = desk.message("/water", &water);
        let sent = json!({"who": who, "message": message});
        let refused = desk.app.code("test.send_as", sent);
        assert_eq!(refused, "skill_only_by_user", "{who}");
    }
    assert_eq!(desk.app.page(&session)["messages"], page["messages"]);
    // The same words with it.
    desk.send("/water", &water);
    let (last, _) = desk.asked();
    assert!(last.contains(CHOSEN), "{last}");
}

/// SL-3 and SL-6. It is a text of the message and of nothing else, and it goes when
/// the message does. That a file was read is still known then.
#[test]
fn a_purge_takes_the_skill_along() {
    let mut desk = Desk::new();
    let [name, about, inside, given, key] = [(); 5].map(|()| Canary::new());
    desk.of_project(
        &format!(".agents/skills/{}/SKILL.md", name.0),
        &format!(
            "---\ndescription: {}\n---\n{} $ARGUMENTS\nUse sk-ant-api03-{}AAAAAAAAAAAAAAAA\n",
            about.0, inside.0, key.0
        ),
    );
    let skill = desk.find(&name.0);
    let data = desk.engine.data_dir();
    let all = [&name, &about, &inside, &given, &key];
    assert_eq!(files_with(&data, &all), [""; 0], "a list keeps nothing");

    let text = format!("/{} {}", name.0, given.0);
    let sent = desk.send(&text, &skill);
    let (last, _) = desk.asked();
    for it in [&name, &about, &inside, &given] {
        assert!(it.is_in(last.as_bytes()), "{last}");
    }
    assert!(!key.is_in(last.as_bytes()), "{last}");
    assert_eq!(files_with(&data, &[&key]), [""; 0]);
    for (what, sql) in [
        ("events", "SELECT kind || entity_id || payload FROM events"),
        ("messages", "SELECT * FROM message"),
    ] {
        let rows = desk.app.query(sql).concat().concat();
        assert!(!rows.is_empty(), "{what}");
        for it in all {
            assert!(!it.is_in(rows.as_bytes()), "{what}: {rows}");
        }
    }
    let found = desk
        .app
        .query("SELECT title || body FROM search_text")
        .concat()
        .concat();
    assert!(!inside.is_in(found.as_bytes()), "{found}");
    let log = desk.engine.log();
    assert!(all.iter().all(|it| !it.is_in(log.as_bytes())), "{log}");
    let reply = desk.app.page(&desk.room.session)["messages"][1].clone();
    assert_eq!(reply["after_reading"], true);

    desk.app.value("message.purge", json!({"id": sent}));
    assert_eq!(files_with(&data, &all), [""; 0]);
    let page = desk.app.page(&desk.room.session);
    assert_eq!(page["messages"][0]["skill"], Value::Null);
    assert_eq!(page["messages"][1]["after_reading"], true);
    let gone = desk.app.code("message.skill", json!({"id": sent}));
    assert_eq!(gone, "message_without_skill");
    let session = desk.room.session.clone();
    desk.app.talk(&session, None, "Go on.", &["Yes."]);
    let (_, blocks) = desk.asked();
    assert!(!blocks.concat().contains(CHOSEN), "{blocks:?}");
}

/// The app sends a message again when it has not heard of it. The skill is the one
/// that went with it the first time.
#[test]
fn sent_again_it_is_the_same() {
    let mut desk = Desk::new();
    let path = ".claude/skills/water/SKILL.md";
    desk.own(path, "Look at the soil.");
    let skill = desk.find("water");
    let mut message = desk.message("/water", &skill);
    message["client_id"] = json!("once");
    desk.app.replies(&["Done."]);
    let first = id(&desk.app.value("session.send_message", message.clone()));
    desk.app.until("burst.finished");
    fs::remove_file(desk.home.path().join(path)).expect("removes");
    let again = desk.app.value("session.send_message", message.clone());
    assert_eq!(id(&again), first);
    assert_eq!(again["skill"]["bytes"], 17);
    message["client_id"] = json!("twice");
    let gone = desk.app.code("session.send_message", message);
    assert_eq!(gone, "skill_not_found");
}

/// When a skill can't go along, the message doesn't go either.
#[test]
fn nothing_is_sent_without_its_skill() {
    let mut desk = Desk::new();
    desk.own(".claude/skills/water/SKILL.md", "Look at the soil.");
    let long = "Look at the soil. ".repeat(64 * 1024 / 18 + 1);
    desk.own(".claude/skills/long/SKILL.md", &long);
    desk.own(".claude/skills/more/SKILL.md", &"$ARGUMENTS ".repeat(5_000));
    let own = |name: &str| json!({"name": name, "place": "claude_skills", "folder_id": null});
    let much = format!("/more {}", "beans ".repeat(200));
    for (text, name, code) in [
        ("water", "water", "skill_not_in_message"),
        ("please /water", "water", "skill_not_in_message"),
        ("/watering", "water", "skill_not_in_message"),
        ("/long", "long", "skill_too_large"),
        (much.as_str(), "more", "skill_too_large"),
        ("/gone", "gone", "skill_not_found"),
    ] {
        let message = desk.message(text, &own(name));
        assert_eq!(
            desk.app.code("session.send_message", message),
            code,
            "{name}"
        );
    }
    let page = desk.app.page(&desk.room.session);
    assert_eq!(
        (&page["messages"], &page["waiting"]),
        (&json!([]), &json!([]))
    );

    // The meter has it with the conversation.
    let most_is_said = |desk: &mut Desk| {
        let of = json!({"session_id": desk.room.session, "thread_id": null});
        let read = desk.app.value("context.meter", of)["agents"][0].take();
        let number = |it: &Value| it.as_u64().expect("a number");
        2 * number(&read["parts"]["conversation"]) > number(&read["tokens"])
    };
    let much = "Look at the soil. ".repeat(2_000);
    desk.own(".claude/skills/much/SKILL.md", &much);
    let session = desk.room.session.clone();
    desk.app.talk(&session, None, "/much", &["Done."]);
    assert!(!most_is_said(&mut desk));
    desk.send("/much", &own("much"));
    assert!(most_is_said(&mut desk));
}
