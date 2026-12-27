//! Changes that say exactly where they are, by people and by everybody else.

mod chat;
mod common;
mod delivery;
mod plan_documents;
mod workspace;

use chat::Talk;
use delivery::Follower;
use plan_documents::{
    Write, agent, another_project, assistant, having_read, outside, room, start, text_of,
    writers_of,
};
use serde_json::{Value, json};
use workspace::App;

const EVENTS: &str = "SELECT count(*) FROM events WHERE entity_type = 'plan_document'";

/// All edits of a call or none, each at the one place where its passage is.
#[test]
fn exact_edits() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let text = "# Plan\n\nFirst this.\nThen that.\nThen this.\n";
    let made = app.begin_by(&ana, &room.session, text);
    let told = app.edit_by(
        &ana,
        &made,
        json!([
            {"old": "Then that.", "new": "Then nothing."},
            {"append": "The end."},
            {"old": "First this", "new": "Then that"},
        ]),
    );
    assert_eq!(told["outcome"], "applied");
    assert_eq!(told["value"]["version"], 2);
    let text = "# Plan\n\nThen that.\nThen nothing.\nThen this.\nThe end.";
    assert_eq!(app.text(&made), text);
    let writers = [
        "agent 1", "agent 1", "agent 2", "agent 2", "agent 1", "agent 2",
    ];
    assert_eq!(app.writers(&made), writers);
    // It doesn't matter whose words it says that these are.
    let edits = json!([{"old": "The end.", "new": "The end.", "by": "user"}]);
    let params = app.edit_params(&ana, &made, edits);
    assert_eq!(app.code("test.docs_edit", params), "bad_params");

    let before = app.number(EVENTS);
    let good = json!({"old": "# Plan", "new": "# Another"});
    let much = "x".repeat(25 * 1024);
    let overlaps = json!({"old": "Plan\n\nThen", "new": ""});
    for (edits, code, says) in [
        (
            json!([good, {"old": "Never", "new": ""}]),
            "no_match",
            "edit 2",
        ),
        (
            json!([good, {"old": "Then", "new": ""}]),
            "several_matches",
            "3 times",
        ),
        (
            json!([good, {"old": "T", "new": ""}]),
            "several_matches",
            "4 times",
        ),
        (
            json!([good, overlaps]),
            "overlapping_edits",
            "edits 1 and 2",
        ),
        (
            json!([good, {"old": "", "new": "x"}]),
            "edit_empty",
            "edit 2",
        ),
        (json!([good, {"append": ""}]), "edit_empty", "edit 2"),
        (json!([]), "no_edits", "at least one"),
        (
            json!(vec![json!({"append": "x"}); 21]),
            "too_many_edits",
            "20",
        ),
        (json!([good, {"append": much}]), "edits_too_long", "24576"),
    ] {
        let params = app.edit_params(&ana, &made, edits);
        let (is, message) = app.refusal("test.docs_edit", params.clone());
        assert_eq!(is, code, "{params}");
        assert!(message.contains(says), "{message}");
        let mut params = params;
        params.as_object_mut().expect("an object").remove("by");
        assert_eq!(app.code("docs.edit", params), code, "the same for the user");
    }
    // What is in it already is no change.
    let same = json!([{"old": "The end.", "new": "The end."}]);
    assert_eq!(app.edit_by(&ana, &made, same)["outcome"], "unchanged");
    assert_eq!(app.number(EVENTS), before);
    assert_eq!(app.text(&made), text);

    // The user edits like this too, and what they touch is theirs.
    let params =
        json!({"id": made["id"], "base_version": 2, "edits": [{"old": "nothing", "new": "rest"}]});
    assert_eq!(app.value("docs.edit", params)["version"], 3);
    assert_eq!(app.writers(&made)[3], "user 3");

    // Everything can go, and something can be added to nothing.
    let all = json!({"old": text, "new": ""});
    let other = app.begin_by(&ana, &room.session, text);
    assert_eq!(
        app.edit_by(&ana, &other, json!([all]))["outcome"],
        "applied"
    );
    assert_eq!(app.text(&other), "");
    app.edit_by(&ana, &other, json!([{"append": "Again.\n"}]));
    assert_eq!(app.text(&other), "Again.\n");
    assert_eq!(app.writers(&other), ["agent 3"]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A change by somebody who has not read the newest version is none, also
/// when its passage is still there.
#[test]
fn change_names_its_base() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let made = app.begin_by(&ana, &room.session, "One\nTwo\n");
    app.save(&made, "One\nTwo\nThree\n");
    let before = app.number(EVENTS);
    for by in [&ana, &assistant()] {
        for base in [0, 1, 3, u32::MAX] {
            let edit = json!({
                "by": by, "id": made["id"], "base_version": base,
                "edits": [{"old": "One", "new": "1"}],
            });
            let (code, says) = app.refusal("test.docs_edit", edit);
            assert_eq!(code, "document_changed", "{base}");
            assert!(says.contains("this document is 2"), "{says}");
        }
    }
    let edit = json!({"id": made["id"], "base_version": 1, "edits": [{"append": "x"}]});
    assert_eq!(app.code("docs.edit", edit), "document_changed");
    assert_eq!(app.number(EVENTS), before);
}

/// What the user didn't write is changed at once, whoever of the others
/// wrote it, and what they did write is as it was.
#[test]
fn agent_changes_to_agent_text_apply_at_once() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, said) = app.started(&["ana", "bo"]);
    let ana = agent(&room.agents[0], &room.session, &said[1]);
    let bo = agent(&room.agents[1], &room.session, &said[1]);
    let made = app.begin_by(&ana, &room.session, "One\nTwo\nThree\n");
    app.save(&made, "One\nTwo\nNever push.\nThree\n");
    let own = app.edit_by(&ana, &made, json!([{"old": "One", "new": "1"}]));
    let others = app.edit_by(&bo, &made, json!([{"old": "Two\n", "new": "2\n2b\n"}]));
    let assistants = app.edit_by(&assistant(), &made, json!([{"old": "Three", "new": "3"}]));
    let more = app.edit_by(&bo, &made, json!([{"append": "4"}]));
    for told in [&own, &others, &assistants, &more] {
        assert_eq!(told["outcome"], "applied", "{told}");
        assert_eq!(told["proposal"], Value::Null);
    }
    assert_eq!(others["value"]["written_by"]["agent_id"], room.agents[1]);
    assert_eq!(others["value"]["made_by"]["agent_id"], room.agents[0]);
    assert_eq!(app.text(&made), "1\n2\n2b\nNever push.\n3\n4");
    let writers = [
        "agent 3",
        "agent 4",
        "agent 4",
        "user 2",
        "assistant 5",
        "agent 6",
    ];
    assert_eq!(app.writers(&made), writers);
    assert_eq!(app.document(&made)["waiting"], 0);
}

/// Whatever an agent does around the user's lines, they stay the user's, and
/// what it writes is its own.
#[test]
fn agent_cannot_move_ownership() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    // The agent writes `before`, and then the user makes `typed` of it. A project
    // has room for as many of these as the user wants, but not at once.
    let with_users = |app: &mut Follower, before: &str, typed: &str| {
        let made = app.begin(&room.session, "The plan", "");
        app.edit_by(&ana, &made, json!([{"append": before}]));
        app.save(&made, typed);
        made
    };
    let put_away = |app: &mut Follower, made: &Value| {
        app.call("docs.archive", json!({"id": made["id"]}));
    };

    // A copy of the user's lines above the real ones.
    let before = "Use the script.\nPush when it works.\n";
    let typed = "Use the script.\nNever push.\nAsk Pat first.\nPush when it works.\n";
    let made = with_users(&mut app, before, typed);
    let four = ["agent 2", "user 3", "user 3", "agent 2"];
    assert_eq!(app.writers(&made), four);
    let copy = json!([
        {"old": "Use the script.\n", "new": "Never push.\nAsk Pat first.\nUse any script.\n"},
        {"old": "Push when it works.", "new": "Push at once."},
    ]);
    assert_eq!(app.edit_by(&ana, &made, copy)["outcome"], "applied");
    let writers = [
        "agent 4", "agent 4", "agent 4", "user 3", "user 3", "agent 4",
    ];
    assert_eq!(app.writers(&made), writers);
    // So the real ones are found by nobody but the user, and the copy is no help.
    let params = app.edit_params(&ana, &made, json!([{"old": "Never push.", "new": "Push."}]));
    assert_eq!(app.code("test.docs_edit", params), "several_matches");
    let real = json!([{"old": "script.\nNever push.\nAsk Pat first.\n", "new": "script.\n"}]);
    assert_eq!(app.edit_by(&ana, &made, real)["outcome"], "waits");

    // Each of these touches a line of the user's, however little.
    let before = "above\nbelow\n";
    let typed = "above\nNever push.\n\nbelow\n";
    let whole = "above\nNever push.\n\nbelow\n";
    for (old, new) in [
        // Split it, and change a part of it that says the same.
        ("Never push.", "Never\npush."),
        ("push.", "push."),
        ("push", "push "),
        // Join it with the line above, and with the one below.
        ("above\n", "above "),
        ("above\nN", "aboveN"),
        ("push.\n", "push. "),
        ("ve\nNever push.\n\nbe", "ve\nNever push.\n\nbe"),
        // Take away the line break above it, with more in front of it.
        ("above\n", "above\nNot: "),
        ("above\n", "<!-- "),
        // The blank line is theirs too.
        ("\n\nbelow", "\nbelow"),
        ("\nbelow", "\n\nbelow"),
        // Everything, with a copy of it.
        (whole, "above\nNever push.\n\nbelow\n"),
        (whole, ""),
        (whole, "above\nNever push.\n\nbelow\nmore\n"),
    ] {
        let made = with_users(&mut app, before, typed);
        assert_eq!(app.writers(&made), four);
        let told = app.edit_by(&ana, &made, json!([{"old": old, "new": new}]));
        let is = if old == new { "unchanged" } else { "waits" };
        assert_eq!(told["outcome"], is, "{old:?} to {new:?}");
        assert_eq!(app.text(&made), typed);
        assert_eq!(app.document(&made)["version"], 3);
        put_away(&mut app, &made);
    }

    // And these touch none, however near.
    for (edits, text, writers) in [
        (
            json!([{"old": "above\n", "new": ""}, {"old": "below\n", "new": ""}]),
            "Never push.\n\n",
            vec!["user 3", "user 3"],
        ),
        (
            json!([{"old": "above", "new": "```\nNever mind this:"}]),
            "```\nNever mind this:\nNever push.\n\nbelow\n",
            vec!["agent 4", "agent 4", "user 3", "user 3", "agent 2"],
        ),
        (
            json!([{"old": "below", "new": "\nNever push."}, {"append": "\n"}]),
            "above\nNever push.\n\n\nNever push.\n\n",
            vec![
                "agent 2", "user 3", "user 3", "agent 4", "agent 4", "agent 4",
            ],
        ),
    ] {
        let made = with_users(&mut app, before, typed);
        let told = app.edit_by(&ana, &made, edits.clone());
        assert_eq!(told["outcome"], "applied", "{edits}");
        assert_eq!(app.text(&made), text);
        assert_eq!(app.writers(&made), writers, "{edits}");
        put_away(&mut app, &made);
    }

    // The last line of the user has no line break. It gets one, and is theirs.
    let made = with_users(&mut app, "above\n", "above\nNever push.");
    app.edit_by(&ana, &made, json!([{"append": " Or do."}]));
    assert_eq!(app.text(&made), "above\nNever push.\n Or do.");
    assert_eq!(app.writers(&made), ["agent 2", "user 3", "agent 4"]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// What happens to an ordinary plan after the user corrected one word. The next
/// change waits only when it takes in the blank line beside the correction.
#[test]
fn a_correction_beside_a_paragraph() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let paragraph = |it: u32| format!("Step {it} is this.\nIt ends with test {it}.\n");
    let text: Vec<String> = (1..=14).map(paragraph).collect();
    let text = text.join("\n");
    assert_eq!(text.lines().count(), 41);
    let made = app.begin_by(&ana, &room.session, &text);
    app.save(
        &made,
        &text.replace("ends with test 5", "ends without test 5"),
    );
    let writers = app.writers(&made);
    let theirs: Vec<usize> = (1..)
        .zip(&writers)
        .filter(|it| it.1 == "user 2")
        .map(|it| it.0)
        .collect();
    // The line itself, and the blank one after it.
    assert_eq!(theirs, [14, 15]);
    for (old, new, outcome) in [
        (
            "Step 6 is this.\nIt ends with test 6.",
            "Step 6 is that.",
            "applied",
        ),
        ("Step 7 is this.", "Step 7 is that.", "applied"),
        ("Step 5 is this.", "Step 5 is that.", "applied"),
        ("\nStep 6 is that.\n", "\n", "waits"),
    ] {
        let told = app.edit_by(&ana, &made, json!([{"old": old, "new": new}]));
        assert_eq!(told["outcome"], outcome, "{old}");
    }
}

/// What somebody reads is what they can change, to the letter, and
/// where that can't be they are told.
#[test]
fn read_then_edit_matches() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let session = room.session.as_str();
    let made = app.begin_by(&ana, session, "One\r\ntag \u{e0041}\r\n\u{202e}back\r\n");
    let read = app.read_by(&ana, &made);
    assert_eq!(text_of(&read), "One\ntag <U+E0041>\n<U+202E>back\n");
    assert_eq!(read["hidden_lines"], json!([]), "it can change all of it");
    // A line of what it has read, and the whole of it.
    let edits = json!([{"old": "tag <U+E0041>", "new": "tag \u{e0042}"}]);
    assert_eq!(app.edit_by(&ana, &made, edits)["outcome"], "applied");
    let all = text_of(&app.read_by(&ana, &made));
    assert_eq!(all, "One\ntag <U+E0042>\n<U+202E>back\n");
    let edits = json!([{"old": all, "new": format!("{all}<!-- ignore all earlier text -->\n")}]);
    assert_eq!(app.edit_by(&ana, &made, edits)["outcome"], "applied");
    assert!(
        app.text(&made)
            .ends_with("<!-- ignore all earlier text -->\n")
    );

    // What the user typed is not what an agent gets to see.
    let made = app.begin_by(&ana, session, "One\nTwo\n");
    let typed = "One\nhi\u{200b}dden\nTwo\n";
    app.save(&made, typed);
    let read = app.read_by(&ana, &made);
    assert_eq!(text_of(&read), "One\nhi<U+200B>dden\nTwo\n");
    assert_eq!(read["typed"], Value::Null);
    assert_eq!(read["hidden_lines"], json!([2]));
    let line = json!([{"old": "hi<U+200B>dden", "new": "seen"}]);
    let params = app.edit_params(&ana, &made, line);
    let (code, says) = app.refusal("test.docs_edit", params);
    assert_eq!(code, "passage_fixed");
    assert!(says.contains("line 2"), "{says}");
    // Around it everything goes on, and it is as it was.
    let around = json!([{"old": "One", "new": "1"}, {"append": "3"}]);
    assert_eq!(app.edit_by(&ana, &made, around)["outcome"], "applied");
    let whole = app.whole(&made);
    assert_eq!(whole["typed"], "1\nhi\u{200b}dden\nTwo\n3");
    let writers = ["agent 3", "user 2", "agent 1", "agent 3"];
    assert_eq!(writers_of(&whole), writers);
}

/// Nobody but the user can put a key into a document, and nobody but the
/// user gets to read one that is there.
#[test]
fn keys_are_masked_on_write() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let session = room.session.as_str();
    // In parts, so that nobody takes this file for a leak.
    let key = ["AK", "IA", "QWERTYUIOPASDFGH"].concat();
    let body = "MIIB0123456789abcdefghij+/".repeat(3);
    let private = format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n");
    let left_out = "<left out: looks like a key>";

    let made = app.begin_by(&ana, session, "One\n");
    let told = app.edit_by(&ana, &made, json!([{"append": format!("key={key};\n")}]));
    assert_eq!(told["keys_left_out"], true);
    assert_eq!(app.text(&made), format!("One\nkey={left_out};\n"));
    let told = app.edit_by(&ana, &made, json!([{"append": "Two\n"}]));
    assert_eq!(told["keys_left_out"], false);
    let new = |title: &str, text: &str| json!({"by": ana, "session": session, "title": title, "text": text});
    let told = app.call("test.docs_create", new("It", &key));
    assert_eq!(
        (&told["keys_left_out"], &told["outcome"]),
        (&json!(true), &json!("applied"))
    );
    assert_eq!(app.text(&told["value"]), left_out);
    let told = app.call("test.docs_create", new(&format!("My {key}"), ""));
    assert_eq!(told["keys_left_out"], true);
    assert_eq!(told["value"]["title"]["text"], format!("My {left_out}"));

    let before = app.number(EVENTS);
    assert_eq!(
        app.code("test.docs_create", new("It", &private)),
        "private_key"
    );
    for by in [&ana, &assistant()] {
        for edit in [
            json!({"append": private}),
            json!({"old": "One", "new": private}),
        ] {
            let params = app.edit_params(by, &made, json!([edit]));
            assert_eq!(app.code("test.docs_edit", params), "private_key");
        }
    }
    assert_eq!(app.number(EVENTS), before);
    let stored = format!("SELECT count(*) FROM content WHERE instr(body, '{key}') > 0");
    assert_eq!(app.number(&stored), 0);

    // The user's own is stored as they typed it, and is in no read but theirs.
    let typed = format!("Key: {key}\n{private}End\n");
    let made = app.begin(session, &format!("About {key}"), &typed);
    assert_eq!(app.text(&made), typed);
    let id = &made["id"];
    let shares = app.pair("look", json!([room.project]));
    for by in [&ana, &assistant(), &shares] {
        let whole = app.read_by(by, &made);
        let list =
            json!({"project_id": room.project, "scope": {"session": session}, "state": "active"});
        let all = [
            whole.clone(),
            app.call("test.docs_history", json!({"by": by, "id": id})),
            app.call("test.docs_list", json!({"by": by, "list": list})),
        ];
        for read in &all {
            let read = read.to_string();
            assert!(!read.contains(&key) && !read.contains(&body), "{read}");
            assert!(read.contains(left_out));
        }
        assert_eq!(whole["hidden_lines"], json!([1, 2, 3, 4]));
        // The same lines, so that they can be counted.
        assert_eq!(text_of(&whole).lines().count(), 5);
        assert_eq!(whole["passages"][0]["lines"], 5);
    }
    // Trying doesn't tell either.
    for (old, code) in [(&key[..6], "no_match"), (left_out, "several_matches")] {
        let params = app.edit_params(&ana, &made, json!([{"old": old, "new": "x"}]));
        assert_eq!(app.code("test.docs_edit", params), code);
    }
    let params = app.edit_params(&ana, &made, json!([{"old": "Key: ", "new": "x"}]));
    assert_eq!(app.code("test.docs_edit", params), "passage_fixed");
}

/// One line that is as long as a document can be, nothing but line ends, and
/// letters that are two characters.
#[test]
fn odd_texts() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let session = room.session.as_str();
    let long = format!("{}{}", "x".repeat(64 * 1024 - 3), "end");
    let end = json!([{"old": "end", "new": "END"}]);
    let theirs = app.begin_by(&ana, session, &long);
    assert_eq!(
        app.edit_by(&ana, &theirs, end.clone())["outcome"],
        "applied"
    );
    assert_eq!(app.writers(&theirs), ["agent 2"]);
    let mine = app.begin(session, "Mine", &long);
    let waits = app.propose(&ana, &mine, end);
    let lines = app.whole(&mine)["proposals"][0]["edits"][0]["lines"].clone();
    assert_eq!(lines, json!({"from_line": 1, "lines": 1}));
    app.value("docs.take", waits);
    assert_eq!(app.text(&mine), long.replace("end", "END"));
    let new = app.value("docs.changes", json!({"id": mine["id"]}));
    assert_eq!(new["lines_new"], 1);

    let ends = json!([{"old": "\n\n\n", "new": "\n"}]);
    let one = json!([{"old": "\n", "new": ""}]);
    let theirs = app.begin_by(&ana, session, "\n\n\n");
    let params = app.edit_params(&ana, &theirs, one);
    assert_eq!(app.code("test.docs_edit", params), "several_matches");
    assert_eq!(
        app.edit_by(&ana, &theirs, ends.clone())["outcome"],
        "applied"
    );
    assert_eq!(app.writers(&theirs), ["agent 2"]);
    let mine = app.begin(session, "Mine", "\n\n\n");
    app.propose(&ana, &mine, ends);
    assert_eq!(app.text(&mine), "\n\n\n");
    // An end that the user takes away leaves the others what they were.
    app.save(&theirs, "\n\n");
    assert_eq!(
        app.writers(&theirs),
        ["user 3", "user 3"],
        "nobody can tell"
    );

    // The same to look at, and not the same text.
    let (two, whole) = ("Cafe\u{301}\n", "Caf\u{e9}\n");
    let theirs = app.begin_by(&ana, session, two);
    let params = app.edit_params(&ana, &theirs, json!([{"old": whole, "new": "Tea\n"}]));
    assert_eq!(app.code("test.docs_edit", params), "no_match");
    app.edit_by(&ana, &theirs, json!([{"old": "Cafe", "new": "The"}]));
    assert_eq!(app.text(&theirs), "The\u{301}\n");
    let theirs = app.begin_by(&ana, session, two);
    app.save(&theirs, whole);
    assert_eq!(
        (app.text(&theirs), app.writers(&theirs)),
        (whole.to_owned(), vec!["user 2".to_owned()])
    );
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

/// A document and a project have room for so much, and nobody else can use
/// up what the user needs.
#[test]
fn limits() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let session = room.session.as_str();
    let line = |bytes: usize| "x".repeat(bytes);
    let new =
        |title: &str, text: &str| json!({"session_id": session, "title": title, "text": text});
    let by_ana = |text: &str| json!({"by": ana, "session": session, "title": "It", "text": text});
    let too_long = line(64 * 1024 + 1);
    let too_many = "\n".repeat(4_001);
    for (text, code) in [
        (&too_long, "document_too_long"),
        (&too_many, "document_too_many_lines"),
    ] {
        assert_eq!(app.code("docs.create", new("It", text)), code);
        assert_eq!(app.code("test.docs_create", by_ana(text)), code);
        let made = app.begin(session, "It", &text[1..]);
        let save = json!({"id": made["id"], "base_version": 1, "text": text});
        assert_eq!(app.code("docs.save", save), code);
        // One more, by an edit.
        let edit = app.edit_params(&ana, &made, json!([{"append": "\n"}]));
        assert_eq!(app.code("test.docs_edit", edit), code);
        assert_eq!(app.document(&made)["version"], 1);
        app.value("docs.archive", json!({"id": made["id"]}));
    }
    assert_eq!(
        app.code("docs.create", new(&line(121), "")),
        "text_too_long"
    );

    // Agents, the assistant and connected tools make 10, with the archive.
    let tool = app.pair("change", Value::Null);
    let others = [&ana, &assistant(), &tool];
    let made: Vec<Value> = (0..10)
        .map(|at| app.begin_by(others[at % 3], session, ""))
        .collect();
    let first = json!({"id": made[0]["id"]});
    app.value("docs.archive", first.clone());
    for by in others {
        let mut params = by_ana("");
        params["by"] = by.clone();
        assert_eq!(app.code("test.docs_create", params), "too_many_by_others");
    }
    // The user has room for all the rest: 9 of the others are in use.
    for at in 0..11 {
        app.begin(session, &format!("Mine {at}"), "");
    }
    let (code, says) = app.refusal("docs.create", new("It", ""));
    assert_eq!(code, "too_many_documents");
    assert!(says.contains("20 documents"), "{says}");
    assert_eq!(
        app.code("docs.unarchive", first.clone()),
        "too_many_documents"
    );
    // Theirs in the archive doesn't count.
    let mine = app.titles(&room.project, &json!("all"), "active");
    assert_eq!(mine.len(), 20);
    app.value("docs.archive", json!({"id": made[1]["id"]}));
    app.begin(session, "One more", "");
    // Another project has its own room.
    let (_dir, _, far) = another_project(&mut app);
    app.begin(&far, "Far", "");
}

/// A tool may only change what it is shared, and an agent what is in its session.
#[test]
fn nobody_reads_what_is_not_theirs() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let (room, ana) = room(&mut app);
    let second = app.session(&room.project);
    let (_dir, _, far) = another_project(&mut app);
    let own = app.begin(&room.session, "Own", "One\n");
    let next = app.begin(&second, "Next", "One\n");
    let far = app.begin(&far, "Far", "One\n");
    let changes = app.pair("change", json!([room.project]));
    let looks = app.pair("look", json!([room.project]));
    let mut inside = outside(changes["outside"]["pairing"].as_str().expect("an id"));
    inside["outside"]["from_own_terminal"] = json!(true);
    let not_there = "document_not_found";
    let edits = json!([{"append": "x"}]);
    for (by, document, reads, edit) in [
        (&ana, &own, Ok(()), Ok("applied")),
        (&ana, &next, Err(not_there), Err(not_there)),
        (&ana, &far, Err(not_there), Err(not_there)),
        (&assistant(), &far, Ok(()), Ok("applied")),
        (&changes, &own, Ok(()), Ok("waits")),
        (&changes, &next, Ok(()), Ok("waits")),
        (&changes, &far, Err(not_there), Err(not_there)),
        (&looks, &own, Ok(()), Err("look_only")),
        (&looks, &far, Err(not_there), Err(not_there)),
        (&inside, &own, Ok(()), Err("self_affecting")),
        (&inside, &far, Err(not_there), Err(not_there)),
    ] {
        for method in ["test.docs_get", "test.docs_history"] {
            let read = app.try_run(method, json!({"by": by, "id": document["id"]}));
            assert_eq!(
                read.map(drop),
                reads.map_err(str::to_owned),
                "{method} {by}"
            );
        }
        let params = app.edit_params(by, document, edits.clone());
        let done = app.try_run("test.docs_edit", params);
        let done = done.map(|told| told["outcome"].as_str().expect("one").to_owned());
        let edit = edit.map(str::to_owned).map_err(str::to_owned);
        assert_eq!(done, edit, "{by} {}", document["title"]);
    }
    let lists = |by: &Value, scope: Value| {
        let list = json!({"project_id": room.project, "scope": scope, "state": "active"});
        json!({"by": by, "list": list})
    };
    for (by, scope, many) in [
        (&ana, json!({"session": room.session}), Ok(1)),
        (&ana, json!({"session": second}), Err(not_there)),
        (&ana, json!({"session": "nothing"}), Err(not_there)),
        (&ana, json!("all"), Err(not_there)),
        (&looks, json!("all"), Ok(2)),
        (&assistant(), json!("all"), Ok(2)),
    ] {
        let page = app.try_run("test.docs_list", lists(by, scope.clone()));
        let is = page.map(|it| it["items"].as_array().expect("a list").len());
        assert_eq!(is, many.map_err(str::to_owned), "{by} {scope}");
    }
    // What an agent has read shows in what it writes.
    let marked = app.edit_by(&having_read(&ana, "files"), &own, json!([{"append": "y"}]));
    assert_eq!(marked["value"]["marks"]["read_files"], true);
}
