//! What never gets into the index, and what leaves it for good.

mod chat;
mod common;
mod delivery;
mod search;
mod workspace;

use std::collections::BTreeMap;
use std::path::Path;

use chat::Talk;
use common::wait_for;
use delivery::Follower;
use search::{Finds, files_with_letters, index, index_bytes, start};
use serde_json::{Value, json};
use workspace::{App, Canary, id};

#[test]
fn search_never_indexed() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    let names = [
        "api key",
        "terminal output",
        "terminal argument",
        "file",
        "ignored",
        "persona",
        "about",
        "setup command",
        "quoted line",
        "review comment",
        "anchor",
        "assistant title",
        "assistant message",
        "assistant tool message",
        "said to the assistant",
        "assistant arguments",
        "assistant result",
        "git",
        "path",
        "name",
        "brief",
    ];
    let texts: BTreeMap<_, _> = names.iter().map(|name| (*name, Canary::new())).collect();
    let text = |name: &str| texts[name].0.clone();

    let key = json!({"provider": "anthropic", "key": text("api key")});
    app.call("secrets.set", key);
    // The word is put together by the program, so that it is in the output.
    let (half, rest) = texts["terminal output"].0.split_at(10);
    let script = format!("printf '%s%s\\n' {half} {rest}");
    let terminal = app.value(
        "terminal.spawn",
        json!({"argv": ["sh", "-c", script, text("terminal argument")], "cols": 80, "rows": 24}),
    );
    wait_for("the program to end", || {
        let now = app.value("terminal.get", json!({"id": id(&terminal)}));
        (now["state"] == "exited").then_some(())
    });

    let folder = room.dir.path();
    std::fs::write(folder.join("notes.txt"), text("file")).expect("writes");
    std::fs::write(folder.join(".gitignore"), format!("{}\n", text("ignored"))).expect("writes");
    std::fs::write(folder.join(text("ignored")), "x").expect("writes");
    let workspace = id(&app.value("project.get", json!({"id": room.project}))["workspace"]);
    // Whoever lists the files leaves out what git ignores.
    let files = json!({"workspace": workspace, "paths": ["notes.txt", ".gitignore"]});
    assert_eq!(
        app.call("test.files", files),
        json!({"files": 2, "left_out": 0})
    );

    let persona = json!({"id": room.agents[0], "persona": text("persona")});
    app.value("agent.update", persona);
    app.value("profile.update", json!({"about": text("about")}));
    app.call(
        "test.private",
        json!({"workspace": workspace, "texts": texts_of(&texts)}),
    );
    // The app tells the agents about the profile in a message of its own.
    app.subscribe(0);
    app.replies(&["fine"]);
    let asked = app.say(&room.session, "quokka");
    app.until("burst.finished");
    let sql = "SELECT count(*) FROM message WHERE note = 'profile'";
    assert_eq!(app.number(sql), 1);
    app.call(
        "test.branch",
        json!({"session": room.session, "from": asked, "text": "wombat", "brief": text("brief")}),
    );

    assert_eq!(app.finds("quokka"), [format!("message {asked}")]);
    assert_eq!(app.finds("wombat").len(), 1);
    assert_eq!(app.finds("notes"), [format!("file {workspace}/notes.txt")]);
    let index = index_bytes(&engine.data_dir());
    for (name, canary) in &texts {
        assert!(!canary.is_in(&index), "{name} is in the index");
        assert_eq!(app.finds(&canary.0), [""; 0], "{name}");
        assert_eq!(app.finds(&canary.0[..4]), [""; 0], "{name}");
    }
    // They are in the database, those that belong there.
    for name in [
        "persona",
        "about",
        "setup command",
        "assistant message",
        "brief",
    ] {
        let sql = format!("SELECT count(*) FROM content WHERE body = '{}'", text(name));
        assert!(app.number(&sql) > 0, "{name}");
    }
    // And they stay out when the index is made again.
    app.call("search.rebuild", json!({}));
    app.until("search.rebuilt");
    let index = index_bytes(&engine.data_dir());
    for (name, canary) in &texts {
        assert!(!canary.is_in(&index), "{name} is in the index");
    }
    assert_eq!(app.finds("quokka"), [format!("message {asked}")]);
}

fn texts_of(texts: &BTreeMap<&str, Canary>) -> Value {
    let texts = texts
        .iter()
        .map(|(name, canary)| ((*name).to_owned(), json!(canary.0)));
    Value::Object(texts.collect())
}

/// What a migration would have left beside the database.
fn back_up(dir: &Path) {
    let copy = dir.join("goober.db.bak");
    index::raw(dir)
        .execute("VACUUM INTO ?1", [copy.to_str().expect("UTF-8")])
        .expect("copies");
}

/// A session without a title is shown by how it began. That is read from its
/// first message, which is in the index as a message and in no other way. Who is
/// told and who is not is in `sessions_tests.rs`.
#[test]
fn search_first_words() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    let session = room.session.clone();
    app.no_limits();
    app.subscribe(0);
    let dir = engine.data_dir();
    let canary = index::Canary::new();
    // With a character in it that nobody can see. Whoever shows it has to.
    let question = format!("quokka\u{202E} {}", canary.text);
    // Its last word is one too many.
    let (began, _) = question.rsplit_once(' ').expect("words");
    let began = format!("{began}\u{2026}");
    app.replies(&["wombat", "numbat"]);
    let asked = app.say(&session, &question);
    app.until("burst.finished");
    let next = app.say(&session, "And the frogs?");
    app.until("burst.finished");
    let fork = json!({"session_id": session, "at_message_id": next, "title": "bilby"});
    let thread = id(&app.value("thread.fork", fork));

    // With every result in this session, and beside every preview of it.
    let told = |app: &mut Follower| {
        let mut told = Vec::new();
        for text in ["wombat", "bilby"] {
            let hit = app.search(json!({"text": text}))["groups"][0]["hits"][0].take();
            assert_eq!(hit["session_id"], json!(session));
            told.push(hit["session_first_words"].clone());
        }
        for (kind, id) in [
            ("session", &session),
            ("message", &next),
            ("thread", &thread),
            ("project", &room.project),
        ] {
            let shown = app.value("search.preview", json!({"kind": kind, "id": id}));
            let its = if kind == "project" {
                &shown["sessions"][0]
            } else {
                &shown["session"]
            };
            assert_eq!(its["id"], json!(session), "{kind}");
            told.push(its["first_words"].clone());
        }
        told.dedup();
        told
    };
    assert_eq!(told(&mut app), [json!(began)]);

    // One copy of the text, one document with it, and the session has none.
    let word = &canary.text[..6];
    let copies = format!("SELECT count(*) FROM content WHERE instr(body, '{word}')");
    assert_eq!(app.number(&copies), 1);
    let indexed = format!(
        "SELECT d.kind || ' ' || d.ref_id FROM search_doc AS d JOIN search_text AS t USING (id)
         WHERE instr(t.title || t.body, '{word}')"
    );
    let found = format!("message {asked}");
    assert_eq!(app.query(&indexed), [[found.clone()]]);
    assert_eq!(app.finds(word), [found]);
    let of_session = format!("SELECT count(*) FROM search_doc WHERE ref_id = '{session}'");
    assert_eq!(app.number(&of_session), 0);
    let events = app.query("SELECT kind || payload FROM events").concat();
    assert!(
        events
            .iter()
            .all(|event| canary.pieces_in(event.as_bytes()) == 0)
    );

    // A title takes their place, and gives it back.
    let mut rename = |title: &str| {
        let title = json!({"id": session, "title": title});
        app.value("session.rename", title);
        told(&mut app)
    };
    assert_eq!(rename("Pond"), [Value::Null]);
    assert_eq!(rename(""), [json!(began)]);
    // Now the session was looked at while its first message was there.
    assert_eq!(app.number(&of_session), 0);
    assert_eq!(app.query(&indexed), [[format!("message {asked}")]]);

    // They go with their message, from everywhere.
    back_up(&dir);
    assert!(files_with_letters(&dir, &canary).len() >= 2);
    let purged = app.value("message.purge", json!({"id": asked}));
    assert_eq!(purged["finished"], json!(true));
    assert_eq!(files_with_letters(&dir, &canary), [""; 0]);
    assert_eq!(canary.pieces_in(&index_bytes(&dir)), 0);
    assert_eq!(told(&mut app), [json!("And the frogs?")]);
    assert_eq!(canary.pieces_in(engine.log().as_bytes()), 0);
}

/// Each of the three purges, through the engine.
#[test]
fn search_purge() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let dir = engine.data_dir();
    let workspace = id(&app.value("project.get", json!({"id": room.project}))["workspace"]);

    // Any two letters of one of these in a row are found in a file, which is as
    // little as the index keeps of the beginning of a word.
    let canary = index::Canary::new;

    // A message and the reply to it, with words before and after that stay.
    let (asked, replied) = (canary(), canary());
    app.replies(&[&format!("{} wombat", replied.text)]);
    let question = app.say(&room.session, &format!("quokka {}", asked.text));
    app.until("burst.finished");
    let answer = id(&app.page(&room.session)["messages"][1]);
    app.replies(&["kept"]);
    let kept = app.say(&room.session, "quokka kept");
    app.until("burst.finished");
    let first_word = |canary: &index::Canary| canary.text[..6].to_owned();
    let check = |app: &mut Follower, gone: &[&index::Canary], what: &str| {
        let index = index_bytes(&dir);
        for canary in gone {
            assert_eq!(app.finds(&first_word(canary)), [""; 0], "{what}");
            assert_eq!(files_with_letters(&dir, canary), [""; 0], "{what}");
            assert_eq!(canary.pieces_in(&index), 0, "{what}");
        }
    };
    let there = |app: &mut Follower, canaries: &[&index::Canary]| {
        back_up(&dir);
        for canary in canaries {
            assert_eq!(app.finds(&first_word(canary)).len(), 1);
            assert!(canary.pieces_in(&index_bytes(&dir)) > 10);
            // In the backup, and in the database or its log.
            assert!(files_with_letters(&dir, canary).len() >= 2);
        }
    };
    let done = |purged: Value| {
        assert_eq!(
            (&purged["finished"], &purged["blocked_by"]),
            (&json!(true), &Value::Null)
        );
    };
    there(&mut app, &[&asked, &replied]);
    for message in [&question, &answer] {
        done(app.value("message.purge", json!({"id": message})));
    }
    check(&mut app, &[&asked, &replied], "message.purge");
    assert_eq!(app.finds("quokka"), [format!("message {kept}")]);
    assert_eq!(app.finds("wombat"), [""; 0]);

    // A session: its titles, also the one it had before, and everything in it.
    let [before, title, said, aside, aside_title] = [(); 5].map(|()| canary());
    let rename = |app: &mut Follower, title: &str| {
        app.value(
            "session.rename",
            json!({"id": room.session, "title": title}),
        );
    };
    rename(&mut app, &before.text);
    assert_eq!(app.finds(&before.text).len(), 1);
    rename(&mut app, &format!("quokka {}", title.text));
    // Replaced, so that nobody finds it, and its words are out of the index. The
    // title itself is kept until somebody deletes it.
    assert_eq!(app.finds(&before.text), [""; 0]);
    assert_eq!(before.pieces_in(&index_bytes(&dir)), 0);
    assert!(!files_with_letters(&dir, &before).is_empty());
    app.replies(&["fine"]);
    let from = app.say(&room.session, &said.text);
    app.until("burst.finished");
    let fork = json!({
        "session_id": room.session, "at_message_id": from, "title": aside_title.text,
    });
    let thread = id(&app.value("thread.fork", fork));
    app.replies(&["fine"]);
    let message = json!({
        "session_id": room.session, "thread_id": thread, "text": aside.text,
    });
    app.value("session.send_message", message);
    app.until("burst.finished");
    there(&mut app, &[&title, &said, &aside, &aside_title]);
    done(app.value("session.purge", json!({"id": room.session})));
    check(
        &mut app,
        &[&before, &title, &said, &aside, &aside_title],
        "session.purge",
    );
    assert_eq!(app.finds("quokka"), [""; 0]);

    // A project: its names and purpose, and the paths of its files.
    let [before, name, purpose, path] = [(); 4].map(|()| canary());
    let channel = app.channel(&[]);
    let (_folder, folder) = workspace::folders();
    let project = app.value(
        "project.create",
        json!({
            "channel_id": channel, "name": before.text,
            "purpose": format!("numbat {}", purpose.text),
            "workspace": {"kind": "folder", "path": folder},
        }),
    );
    let project_id = id(&project);
    app.value(
        "project.rename",
        json!({"id": project_id, "name": name.text}),
    );
    let long_path = format!("{}.rs", path.text.replace(' ', "/"));
    let files = json!({"workspace": id(&project["workspace"]), "paths": [long_path, "a/b"]});
    app.call("test.files", files);
    let others = json!({"workspace": workspace, "paths": ["numbat.rs"]});
    app.call("test.files", others);
    there(&mut app, &[&name, &purpose, &path]);
    app.value("project.close", json!({"id": project_id}));
    assert_eq!(
        app.finds(&name.text).len(),
        1,
        "a closed project is still found"
    );
    done(app.value("project.purge", json!({"id": project_id})));
    check(
        &mut app,
        &[&before, &name, &purpose, &path],
        "project.purge",
    );
    assert_eq!(app.finds("numbat"), [format!("file {workspace}/numbat.rs")]);
    let late = json!({"workspace": id(&project["workspace"]), "paths": ["src/late.rs"]});
    assert_eq!(app.code("test.files", late), "workspace_gone");

    // A channel: its name and purpose, and those it had before.
    let [channel_before, channel_name, channel_purpose] = [(); 3].map(|()| canary());
    let new = json!({"name": channel_before.text, "purpose": "wombat", "agents": []});
    let channel = id(&app.value("channel.create", new));
    let change = json!({
        "id": channel, "name": channel_name.text, "purpose": channel_purpose.text,
    });
    app.value("channel.update", change);
    there(&mut app, &[&channel_name, &channel_purpose]);
    app.value("channel.archive", json!({"id": channel}));
    assert_eq!(app.finds(&channel_name.text).len(), 1, "as any other");
    done(app.value("channel.purge", json!({"id": channel})));
    check(
        &mut app,
        &[&channel_before, &channel_name, &channel_purpose],
        "channel.purge",
    );

    // Nothing of it all comes back.
    app.call("search.rebuild", json!({}));
    app.until("search.rebuilt");
    let engine = search::crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    check(
        &mut app,
        &[
            &asked,
            &replied,
            &title,
            &said,
            &aside,
            &aside_title,
            &name,
            &purpose,
            &path,
            &channel_name,
        ],
        "afterwards",
    );
}

/// Commands of the engine's own services in an order nobody has thought of. The
/// index is compared with one that is worked out from the projections by the
/// test, and then with one that was made again.
#[test]
fn search_follows_every_command() {
    const WORDS: [&str; 10] = [
        "quokka",
        "wombat",
        "numbat",
        "Caf\u{e9}",
        "a-b",
        "x.rs",
        "42",
        "QUOKKA",
        "wo",
        "\u{1F600}",
    ];
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.subscribe(0);
    let dir = engine.data_dir();
    let mut dice = index::Dice(0x2545_F491_4F6C_DD1D);
    let mut agents = room.agents.clone();
    let mut projects = vec![(room.project.clone(), None)];
    let mut sessions = vec![room.session.clone()];
    let mut channels = vec![app.channel(&[&room.agents[0]])];
    let mut asked = Vec::new();
    for turn in 0..220 {
        let mut text = (0..1 + dice.below(4))
            .map(|_| *dice.pick(&WORDS))
            .collect::<Vec<_>>()
            .join(" ");
        if text.trim().is_empty() {
            text.push('x');
        }
        // Some of these are refused, because the thing is closed or purged by
        // then. That must leave no trace either.
        let mut ask =
            |method: &str, params: Value| app.ask(method, params)["result"]["value"].take();
        match dice.below(19) {
            16 => {
                if let Some(from) = asked.last() {
                    let sql = format!("SELECT session_id FROM message WHERE id = '{from}'");
                    let session = app.call("test.query", json!({"sql": sql}))[0][0].clone();
                    let fork = json!({"session_id": session, "at_message_id": from, "title": text});
                    app.ask("thread.fork", fork);
                }
            }
            17 => {
                let channel = dice.pick(&channels);
                let change = json!({"id": channel, "name": text, "purpose": text});
                ask("channel.update", change);
            }
            18 => {
                let verb = *dice.pick(&["archive", "restore", "purge"]);
                let channel = dice.pick(&channels);
                ask(&format!("channel.{verb}"), json!({"id": channel}));
            }
            0 => {
                let agent = json!({
                    "handle": format!("agent-{turn}"), "name": text, "provider": "openai",
                    "model": chat::MODEL, "persona": text,
                });
                agents.push(id(&ask("agent.create", agent)["agent"]));
            }
            1 => {
                let agent = dice.pick(&agents).clone();
                let change = match dice.below(3) {
                    0 => json!({"id": agent, "handle": format!("other-{turn}")}),
                    1 => json!({"id": agent, "name": text}),
                    _ => json!({"id": agent, "persona": text}),
                };
                ask("agent.update", change);
            }
            2 => {
                let verb = *dice.pick(&["archive", "restore", "purge_persona"]);
                // The first one stays, so that there is somebody to talk to.
                let agent = dice.pick(&agents[1..]).clone();
                ask(&format!("agent.{verb}"), json!({"id": agent}));
            }
            3 => {
                let channel = json!({"name": text, "purpose": text, "agents": [agents[0]]});
                channels.push(id(&ask("channel.create", channel)));
            }
            4 => {
                let (folder, path) = workspace::folders();
                let channel = dice.pick(&channels).clone();
                let project = ask(
                    "project.create",
                    json!({
                        "channel_id": channel, "name": text, "purpose": text,
                        "workspace": {"kind": "folder", "path": path},
                    }),
                );
                // Not in a channel that is archived by now.
                if !project.is_null() {
                    projects.push((id(&project), Some(folder)));
                }
            }
            5 => {
                let project = &dice.pick(&projects).0;
                ask("project.rename", json!({"id": project, "name": text}));
            }
            6 => {
                let verb = *dice.pick(&["close", "reopen", "purge"]);
                // The first one stays, so that there is somewhere to talk.
                if projects.len() > 1 {
                    let project = &dice.pick(&projects[1..]).0;
                    ask(&format!("project.{verb}"), json!({"id": project}));
                }
            }
            7 | 8 => {
                let project = &dice.pick(&projects).0;
                let session = json!({"project_id": project, "title": text, "agents": [agents[0]]});
                let session = ask("session.create", session);
                if !session.is_null() {
                    sessions.push(id(&session));
                }
            }
            9 => {
                let session = dice.pick(&sessions);
                let title = if dice.below(4) == 0 { "" } else { &text };
                ask("session.rename", json!({"id": session, "title": title}));
            }
            10 => {
                let verb = *dice.pick(&["close", "archive", "reopen", "purge"]);
                let session = dice.pick(&sessions);
                ask(&format!("session.{verb}"), json!({"id": session}));
            }
            11 => {
                if !asked.is_empty() {
                    let message = dice.pick(&asked);
                    ask("message.purge", json!({"id": message}));
                }
            }
            _ => {
                let session = dice.pick(&sessions).clone();
                app.replies(&[&text]);
                let message = json!({"session_id": session, "text": text});
                let sent = app.ask("session.send_message", message);
                if sent["error"].is_null() {
                    asked.push(id(&sent["result"]["value"]));
                    app.until("burst.finished");
                    let answer = app.page(&session)["messages"].as_array().cloned();
                    asked.push(id(answer.expect("a list").last().expect("a reply")));
                }
            }
        }
        if turn % 20 == 0 {
            assert!(
                index::postings(&dir) == index::expected(&dir),
                "turn {turn}"
            );
        }
    }
    let followed = index::postings(&dir);
    assert!(followed == index::expected(&dir));
    assert!(followed.len() > 100, "{}", followed.len());
    app.call("search.rebuild", json!({}));
    app.until("search.rebuilt");
    assert!(index::postings(&dir) == followed);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
