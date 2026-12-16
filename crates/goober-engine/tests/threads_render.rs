//! What agents are sent in a thread, over the real socket.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::fmt::Write as _;

use chat::{FULL_REPLY, Room, Talk, blocks, crash_and_restart, start};
use delivery::Follower;
use serde_json::{Value, json};
use workspace::App;

/// Say something in a thread or in the main line, and wait for all replies.
/// Returns the ids of what is new there: the message and what came after it.
fn talk(app: &mut Follower, room: &Room, thread: Option<&str>, text: &str) -> Vec<String> {
    let said = match thread {
        Some(thread) => app.say_in(&room.session, thread, text),
        None => app.say(&room.session, text),
    };
    app.until("burst.finished");
    let page = match thread {
        Some(thread) => app.page_in(&room.session, thread),
        None => app.page(&room.session),
    };
    let all = page["messages"].as_array().expect("a list").iter();
    all.map(workspace::id)
        .skip_while(|id| *id != said)
        .collect()
}

/// A request as text, with a star at the blocks that are cached up to.
fn show(request: &Value) -> String {
    let mut out = String::new();
    let stars = request["breakpoints"].as_array().expect("a list");
    for (index, block) in blocks(request).iter().enumerate() {
        let star = match stars.contains(&json!(index)) {
            true => "*",
            false => " ",
        };
        let _ = writeln!(out, "{star} {block}");
    }
    out
}

/// A conversation three threads deep. In each line something is said after the
/// next one branched off, which the next one must not show.
#[test]
fn threads_render() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.value("profile.update", json!({"name": "Pat"}));
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.subscribe(0);
    let mut shown = String::new();
    let mut at = |app: &mut Follower, title: &str| {
        let request = app.requests("openai").pop().expect("a request");
        let _ = write!(shown, "=== {title}\n{}", show(&request));
        request
    };

    app.replies(&["Beans.", "Peas."]);
    let main = talk(&mut app, &room, None, "@ana @ben What grows here?");
    // In the middle of a burst: Ben's reply is not part of it.
    let one = app.fork(&room.session, None, &main[1]);
    app.replies(&["Lettuce."]);
    talk(&mut app, &room, None, "@ana And in the shade?");
    let in_main = at(&mut app, "ana in the main line");

    app.replies(&["In May.", "In June."]);
    let first = talk(&mut app, &room, Some(&one), "@ana @ben When?");
    let in_one = at(&mut app, "ben in a thread from ana's first reply");
    let two = app.fork(&room.session, Some(&one), &first[0]);
    app.replies(&["Every day."]);
    let second = talk(&mut app, &room, Some(&two), "@ana How often?");
    let in_two = at(&mut app, "ana in a thread from the question in that one");
    let three = app.fork(&room.session, Some(&two), &second[1]);
    app.replies(&["A can.", "Two cans."]);
    talk(&mut app, &room, Some(&three), "@ben How much?");
    talk(&mut app, &room, Some(&three), "@ana And you?");
    let in_three = at(&mut app, "ana in a thread from her reply in that one");
    assert_eq!(shown, include_str!("golden/threads_render.txt"));

    // The view of the parent up to the branch, and then its own.
    let (main, one) = (blocks(&in_main), blocks(&in_one));
    let (two, three) = (blocks(&in_two), blocks(&in_three));
    assert_eq!(two[..2], main[..2]);
    assert_eq!(three[..two.len()], two);
    assert_eq!(one[0], main[0]);
    for request in [&in_one, &in_two, &in_three] {
        let request = request.to_string();
        assert!(!request.contains("Lettuce") && !request.contains("Peas"));
    }
    // And it is the same after a restart, and after the tables were made again.
    assert_eq!(app.call("test.rebuild", json!({})), true);
    let engine = crash_and_restart(engine);
    let mut app = Follower::enter(&engine);
    app.run(
        "secrets.set",
        json!({"provider": "openai", "key": "fake-key"}),
    );
    let seq = app.page(&room.session)["seq"].as_u64().expect("a number");
    app.subscribe(seq);
    app.replies(&["Yes."]);
    let threads = app.value_of_threads(&room.session);
    let deepest = threads.last().expect("a thread").clone();
    talk(&mut app, &room, Some(&deepest), "@ana Sure?");
    let later = app.requests("openai").pop().expect("a request");
    assert_eq!(later["system"], in_three["system"]);
    assert_eq!(blocks(&later)[..three.len()], three);
}

/// What the parent has up to the branch is cached up to there, so that it is
/// one entry for the thread, for the next thread from the same message, and for
/// the parent.
#[test]
fn threads_cache_shared_prefix() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben"]);
    app.no_limits();
    app.subscribe(0);
    let last = |app: &mut Follower| app.requests("openai").pop().expect("a request");
    app.replies(&["1", "2", "3"]);
    talk(&mut app, &room, None, "@ana One");
    let second = talk(&mut app, &room, None, "@ben Two");
    // The last request of the parent before the branch, with Ana's own reply
    // in it, ends with the message that the threads branch from.
    let third = talk(&mut app, &room, None, "@ana Three");
    let parent = last(&mut app);
    assert_eq!(parent["breakpoints"], json!([1, 4]));
    app.replies(&["x", "y", "z", "4"]);
    for _ in 0..2 {
        let thread = app.fork(&room.session, None, &third[0]);
        talk(&mut app, &room, Some(&thread), "@ana Aside");
        let child = last(&mut app);
        let shared = blocks(&parent).len();
        assert_eq!(blocks(&child)[..shared], blocks(&parent));
        assert_eq!(child["breakpoints"], json!([1, 4, 5]));
    }
    // Another agent has a cache of its own, and another branch another end.
    let thread = app.fork(&room.session, None, &second[0]);
    talk(&mut app, &room, Some(&thread), "@ben Aside");
    assert_eq!(last(&mut app)["breakpoints"], json!([2, 3]));
    // With an own reply in the thread there are four, the most there can be.
    talk(&mut app, &room, Some(&thread), "@ana Aside");
    assert_eq!(last(&mut app)["breakpoints"], json!([1, 2, 5]));
    app.replies(&["5"]);
    talk(&mut app, &room, Some(&thread), "@ana Again");
    assert_eq!(last(&mut app)["breakpoints"], json!([1, 2, 6, 7]));
}

trait Threads {
    fn value_of_threads(&mut self, session: &str) -> Vec<String>;
}

impl Threads for Follower {
    fn value_of_threads(&mut self, session: &str) -> Vec<String> {
        let page = self.call("thread.list", json!({"session_id": session}));
        let threads = page["items"].as_array().expect("a list").iter();
        threads.map(workspace::id).collect()
    }
}

/// The agents in a thread go by what was said before it branched off. What the
/// parent was told since is told in the thread when somebody speaks there, once.
#[test]
fn threads_profile_edit() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    app.value(
        "profile.update",
        json!({"name": "Pat", "about": "I garden."}),
    );
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let news = |request: &Value| -> Vec<usize> {
        let told = blocks(request);
        let told = told.iter().enumerate();
        told.filter(|(_, block)| block.contains("changed the text about themselves"))
            .map(|(index, _)| index)
            .collect()
    };
    let last = |app: &mut Follower| app.requests("openai").pop().expect("a request");

    app.replies(&["1"]);
    let before = talk(&mut app, &room, None, "One");
    let early = app.fork(&room.session, None, &before[1]);
    let quiet = app.fork(&room.session, None, &before[1]);
    app.value("profile.update", json!({"about": "I sail."}));
    app.replies(&["2"]);
    let after = talk(&mut app, &room, None, "Two");
    assert_eq!(news(&last(&mut app)), [3]);
    // A thread from the note itself, or from after it, has the news.
    let note = &after[1];
    let late = app.fork(&room.session, None, note);
    app.replies(&["3"]);
    talk(&mut app, &room, Some(&late), "Three");
    assert_eq!(news(&last(&mut app)), [3]);

    // One from before is told at its first message, after that message, and not
    // again at the second.
    app.replies(&["4", "5"]);
    let told = talk(&mut app, &room, Some(&early), "Four");
    assert_eq!(told.len(), 3, "the message, the note and the reply");
    assert_eq!(news(&last(&mut app)), [3]);
    let request = last(&mut app);
    assert_eq!(blocks(&request)[2], "user: [@Pat]: Four");
    talk(&mut app, &room, Some(&early), "Five");
    assert_eq!(news(&last(&mut app)), [3]);
    // Below it there is nothing new either.
    let below = app.fork(&room.session, Some(&early), &told[0]);
    let beside = app.fork(&room.session, Some(&early), &told[2]);
    app.replies(&["6", "7"]);
    talk(&mut app, &room, Some(&beside), "Six");
    assert_eq!(news(&last(&mut app)), [3]);
    // From the message before the note, it is.
    talk(&mut app, &room, Some(&below), "Seven");
    let request = last(&mut app);
    assert_eq!(news(&request), [4]);
    assert_eq!(blocks(&request)[3], "user: [@Pat]: Seven");

    // Two more edits. Each thread is told of the last one only, whether it heard
    // of the first one or not.
    app.value("profile.update", json!({"about": ""}));
    app.value("profile.update", json!({"about": "I fish."}));
    app.replies(&["8", "9"]);
    talk(&mut app, &room, Some(&late), "Eight");
    assert_eq!(news(&last(&mut app)), [3, 7]);
    talk(&mut app, &room, Some(&quiet), "Nine");
    let request = last(&mut app);
    assert_eq!(news(&request), [3]);
    assert!(blocks(&request)[3].ends_with("It now reads:\nI fish."));
    // The system text is the same in all of them.
    let requests = app.requests("openai");
    assert!(
        requests
            .iter()
            .all(|it| it["system"] == requests[0]["system"])
    );
}

/// What a provider said about the beginning of a prompt is good in a thread with
/// the same beginning, also when the main line has gone on since.
#[test]
fn threads_known_prefix() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana"]);
    app.no_limits();
    app.subscribe(0);
    let long = "Tell me about beans. ".repeat(2_000);
    let reply = |text: &str, input: u64| {
        json!([{"text": [text], "usage": {
            "input": input, "output": 1, "cache_read": 0, "cache_write": 0,
        }}])
    };
    app.script("openai", reply("They climb.", 9_000));
    let first = talk(&mut app, &room, None, &long);
    let cold = app.reserved();
    assert!(cold > 40_000, "every byte could be a token: {cold}");
    app.script("openai", reply("Peas do too.", 9_100));
    talk(&mut app, &room, None, "And peas?");

    let thread = app.fork(&room.session, None, &first[1]);
    app.script("openai", reply("Three.", 9_050));
    talk(&mut app, &room, Some(&thread), "How high?");
    let warm = app.reserved();
    // The main line's second prompt does not fit here, the first one does. What
    // comes after it is Ana's reply and the question, and what surrounds them.
    let new = "They climb.\n".len() + "[@user]: How high?\n".len() + 2 * 16 + 512;
    assert_eq!(warm, 9_000 + new as u64 + FULL_REPLY);
    // It is no less than it cost.
    let spent = "SELECT cost_micro_usd FROM usage_event ORDER BY seq DESC LIMIT 1";
    assert!(warm >= app.number(spent));
    // A thread in the thread goes by what was said in there.
    let messages = app.page_in(&room.session, &thread);
    let asked = workspace::id(&messages["messages"][1]);
    let below = app.fork(&room.session, Some(&thread), &asked);
    app.script("openai", reply("Four.", 9_070));
    talk(&mut app, &room, Some(&below), "Metres?");
    let new = "Three.\n".len() + "[@user]: Metres?\n".len() + 2 * 16 + 512;
    assert_eq!(app.reserved(), 9_050 + new as u64 + FULL_REPLY);
}

trait Books {
    fn reserved(&mut self) -> u64;
}

impl Books for Follower {
    /// What was set aside for the last request. One token costs one.
    fn reserved(&mut self) -> u64 {
        self.number(
            "SELECT json_extract(payload, '$.data.reserve_micro_usd') FROM events
             WHERE kind = 'call.started' ORDER BY seq DESC LIMIT 1",
        )
    }
}
