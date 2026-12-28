//! What it costs when an agent looks at files: each request is in the books and
//! is held against the limits, and the user is asked once.

mod chat;
mod common;
mod context_meter;
mod delivery;
mod projws;
mod reading;
mod workspace;

use chat::{MODEL, PLAN, Talk, line};
use context_meter::{SMALL, counted, number, uncounted};
use goober_chat::abilities::WITHOUT_FILES;
use projws::{Scene, files_with};
use reading::{Desk, answers, asks, create, read, says, tools};
use serde_json::{Value, json};
use workspace::{App, Canary};

/// A file of some 6,000 bytes. Until a provider has counted them, each can be a
/// token.
fn large(desk: &Desk) -> Canary {
    long(desk, 30)
}

fn long(desk: &Desk, lines: usize) -> Canary {
    let canary = Canary::new();
    let line = format!("{} {}\n", canary.0, "0123456789".repeat(17));
    desk.write("src/large.txt", &line.repeat(lines));
    canary
}

fn look() -> Value {
    asks(&[read("src/large.txt")])
}

/// Many looks at it, of which each costs `more` than the one before. Then these
/// replies.
fn looks(count: u64, more: u64, then: &[Value]) -> Value {
    let looks = (0..count).map(|at| {
        let mut look = look();
        look["usage"] = used(1_500 + at * more);
        look
    });
    looks.chain(then.iter().cloned()).collect()
}

fn used(input: u64) -> Value {
    json!({"input": input, "output": 10, "cache_read": 0, "cache_write": 0})
}

/// What [`looks`] cost, the first of them or all.
fn cost(count: u64, more: u64) -> u64 {
    (0..count).map(|at| 1_510 + at * more).sum()
}

/// By how much each look costs more when nothing is about that.
const MORE: u64 = 100;

/// Enough for a few looks. What is set aside for each is the file once more and
/// a long answer, beside what the ones before have cost.
const LIMIT: u64 = 18_000;

/// What was set aside for each request, in their order.
fn reserves(desk: &mut Desk) -> Vec<u64> {
    let rows = desk.app().query(
        "SELECT json_extract(payload, '$.data.reserve_micro_usd') FROM events
         WHERE kind = 'call.started' ORDER BY seq",
    );
    let rows = rows.into_iter().flatten();
    rows.map(|it| it.parse().expect("a number")).collect()
}

/// The question that is open, and the parameters of an answer to it.
fn question(desk: &mut Desk) -> (Value, Value) {
    let session = desk.session.clone();
    desk.app().until("burst.waiting");
    let burst = desk.app().page(&session)["burst"].clone();
    let question = burst["question"].clone();
    (
        question.clone(),
        json!({"id": burst["id"], "question": question["id"]}),
    )
}

fn say(desk: &mut Desk, text: &str, replies: Value) {
    let (session, provider) = (desk.session.clone(), desk.provider.clone());
    desk.app().script(&provider, replies);
    desk.app().say(&session, text);
}

fn last(desk: &mut Desk) -> Value {
    let session = desk.session.clone();
    let page = desk.app().page(&session);
    let all = page["messages"].as_array().expect("a list");
    all.last().expect("a message").clone()
}

fn reserved(desk: &mut Desk) -> u64 {
    number(&desk.app().call("usage.today", json!({}))["reserved_micro_usd"])
}

/// AC5 and AC22. The limit is reached in the middle of a reply. The user is asked
/// once, sees the most that all the rest can cost, and that is what holds.
#[test]
fn one_question_per_reply_engine() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    desk.app().limits(json!(LIMIT), json!("off"));
    let mut answer = says("That was a lot.");
    answer["usage"] = used(2_500);
    say(&mut desk, "Read it ten times.", looks(10, MORE, &[answer]));

    let (asked, yes) = question(&mut desk);
    assert_eq!(asked["code"], "ask_to_continue");
    assert_eq!(asked["reason"], "limit");
    assert_eq!(asked["limit_micro_usd"], LIMIT);
    let so_far = &asked["reply"];
    assert_eq!(so_far["message_id"], last(&mut desk)["id"]);
    assert_eq!(so_far["files"], 1);
    let before = reserves(&mut desk).len();
    assert!(before > 1, "it is in the middle: {before}");
    assert_eq!(so_far["spent_micro_usd"], cost(before as u64, MORE));
    assert_eq!(asked["spent_micro_usd"], so_far["spent_micro_usd"]);
    let most = number(&asked["reserve_micro_usd"]);
    let answer = number(&so_far["answer_micro_usd"]);
    assert!(answer < most, "{answer} of {most}");
    assert_eq!(desk.requests().len(), before);

    desk.app().value("burst.continue", yes);
    // Until the end nobody is asked again.
    loop {
        let kind = desk.app().next()["kind"].clone();
        assert_ne!(kind, "burst.waiting");
        if kind == "burst.finished" {
            break;
        }
    }
    let reply = last(&mut desk);
    assert_eq!(line(&reply), "agent: That was a lot.");
    let all = reserves(&mut desk);
    assert_eq!(all.len(), 11);
    let (first, rest) = all.split_at(before);
    assert!(first.iter().all(|it| *it <= LIMIT), "{first:?}");
    // The most is for what is set aside at any moment beside what is spent, so
    // it is never less than what comes.
    let spent = desk.costs(reply["id"].as_str().expect("an id"));
    let spent: u64 = spent[before..].iter().map(|it| it.1).sum();
    assert!(spent <= most, "{spent} of {most}");
    assert!(rest.iter().all(|it| *it <= most), "{rest:?} of {most}");
    assert_eq!(reserved(&mut desk), 0);

    // The yes was for that reply. The next one asks again.
    say(&mut desk, "And again.", looks(8, MORE, &[says("Fine.")]));
    let (asked, _) = question(&mut desk);
    assert_ne!(asked["reply"]["message_id"], reply["id"]);
}

/// The amount in the question is a promise. A reply that needs more than that
/// asks again before it goes past it.
#[test]
fn a_yes_goes_as_far_as_it_said() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    desk.app().limits(json!(LIMIT), json!("off"));
    say(&mut desk, "Read it.", looks(9, 5_000, &[says("Never.")]));
    let (asked, yes) = question(&mut desk);
    desk.app().value("burst.continue", yes);
    let (next, _) = question(&mut desk);
    assert_ne!(next["id"], asked["id"]);
    assert_eq!(next["reason"], "limit", "{next}");
    assert_eq!(next["reply"]["message_id"], asked["reply"]["message_id"]);
    let [before, after] = [&asked, &next].map(|it| number(&it["reply"]["spent_micro_usd"]));
    let most = number(&asked["reserve_micro_usd"]);
    assert!(
        before < after && after - before <= most,
        "{after} after {before} and {most}"
    );
    assert_eq!(reserved(&mut desk), 0);
}

/// AC22. The second answer: no more looking, and the answer with what there is.
#[test]
fn answer_with_what_it_has() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    desk.app().limits(json!(LIMIT), json!("off"));
    say(&mut desk, "Read it.", looks(8, MORE, &[says("So far.")]));
    let (asked, now) = question(&mut desk);
    let sent = desk.requests().len();
    let burst = desk.app().value("burst.answer_now", now.clone());
    assert_eq!(burst["question"], Value::Null);
    // Only one of the two can be the answer.
    for method in ["burst.answer_now", "burst.continue"] {
        assert_eq!(desk.app().code(method, now.clone()), "question_answered");
    }
    // The stand-in goes on with its script, so what it is asked is what counts.
    desk.app().until("burst.finished");
    let requests = desk.requests();
    assert_eq!(requests.len(), sent + 1);
    assert_eq!(requests[sent]["last"], true);
    assert_eq!(
        answers(&requests[sent]).len(),
        sent,
        "with all that it has read"
    );
    let answer = number(&asked["reply"]["answer_micro_usd"]);
    let all = reserves(&mut desk);
    assert!(all[sent] <= answer, "{} of {answer}", all[sent]);
}

/// AC5. The third answer: it stops. What was read is gone, and so is the amount.
#[test]
fn stop_is_an_answer() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    desk.app().limits(json!(LIMIT), json!("off"));
    say(&mut desk, "Read it.", looks(8, MORE, &[says("Never.")]));
    let (_, burst) = question(&mut desk);
    let sent = desk.requests().len();
    let stopped = desk.app().value("burst.stop", json!({"id": burst["id"]}));
    assert_eq!(stopped["state"], "stopped");
    assert_eq!(line(&last(&mut desk)), "agent: - (interrupted: stopped)");
    assert_eq!(desk.requests().len(), sent);
    assert_eq!(reserved(&mut desk), 0);
}

/// FR-R7. A question can be open for as long as somebody is away. What the agent
/// has read does not wait for that: it is let go of, and a yes begins anew.
#[test]
fn a_question_that_nobody_answers() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    desk.app().limits(json!(LIMIT), json!("off"));
    let live = |holds: u64| json!({"live": true, "holds_for_ms": holds});
    desk.app().call("fake.reading", live(1));
    say(&mut desk, "Read it.", looks(4, MORE, &[]));
    let (asked, yes) = question(&mut desk);
    let sent = desk.requests().len();
    assert_eq!(sent, 4);
    desk.app().until("burst.let_go");
    let session = desk.session.clone();
    let now = desk.app().page(&session)["burst"]["question"].clone();
    assert_eq!(now["id"], asked["id"], "it is the same question");
    assert_eq!(now["reply"]["files"], 0);
    assert_eq!(now["reply"]["answer_micro_usd"], Value::Null);
    let refused = desk.app().code("burst.answer_now", yes.clone());
    assert_eq!(refused, "answer_not_offered");

    desk.app().call("fake.reading", live(600_000));
    let again = looks(1, MORE, &[says("It is long.")]);
    desk.app().script("openai", again);
    desk.app().value("burst.continue", yes);
    desk.app().until("burst.finished");
    let requests = desk.requests();
    assert!(
        answers(&requests[sent]).is_empty(),
        "it begins with nothing"
    );
    assert_eq!(requests.len(), sent + 2);
    // It is the same message, and says all that it cost.
    let reply = last(&mut desk);
    assert_eq!(line(&reply), "agent: It is long.");
    let id = reply["id"].as_str().expect("an id").to_owned();
    assert_eq!(asked["reply"]["message_id"], *id);
    let costs = desk.costs(&id);
    assert_eq!(costs.iter().filter(|it| it.0 == "reply").count(), 1);
    assert_eq!(costs.len(), requests.len());
}

/// FR-R13. What was looked at last before the question never left. So the user is
/// not told that it did.
#[test]
fn a_look_that_was_let_go_of_was_not_sent() {
    let mut desk = Desk::new(&["sage"]);
    let words: Vec<_> = (0..8).map(|_| Canary::new()).collect();
    let path = |at: usize| format!("src/{at}.txt");
    for (at, word) in words.iter().enumerate() {
        let line = format!("{} {}\n", word.0, "0123456789".repeat(17));
        desk.write(&path(at), &line.repeat(30));
    }
    desk.app().limits(json!(LIMIT), json!("off"));
    let live = |holds: u64| json!({"live": true, "holds_for_ms": holds});
    desk.app().call("fake.reading", live(1));
    let looks = (0..8).zip(looks(8, MORE, &[]).as_array().expect("a list").clone());
    let looks = looks.map(|(at, mut look)| {
        look["asks"] = json!([read(&path(at))]);
        look
    });
    let looks: Vec<_> = looks.collect();
    say(&mut desk, "Read them.", json!(looks));
    let (asked, yes) = question(&mut desk);
    desk.app().until("burst.let_go");
    desk.app().call("fake.reading", live(600_000));
    desk.app().script("openai", json!([says("I know enough.")]));
    desk.app().value("burst.continue", yes);
    desk.app().until("burst.finished");

    let sent = json!(desk.requests()).to_string();
    let was_sent = |at: &usize| words[*at].is_in(sent.as_bytes());
    let were_sent: Vec<_> = (0..8).filter(was_sent).map(path).collect();
    assert!(!were_sent.is_empty());
    let asks = desk.requests().len() - 1;
    assert_eq!(were_sent.len(), asks - 1, "the last one was not");
    let reply = last(&mut desk);
    let id = asked["reply"]["message_id"].clone();
    assert_eq!(
        (&reply["id"], line(&reply)),
        (&id, "agent: I know enough.".into())
    );
    assert_eq!(reply["reading"]["files"], were_sent.len());
    let read = desk.app().value("message.files_read", json!({"id": id}));
    let read = read["read"].as_array().expect("a list").iter();
    let read: Vec<_> = read
        .map(|it| it["path"].as_str().expect("a path"))
        .collect();
    assert_eq!(read, were_sent);
}

/// FR-R7. A yes to a reply never lifts the stop for the day.
#[test]
fn the_day_still_has_an_end() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    let day = LIMIT + 4_000;
    desk.app().limits(json!(LIMIT), json!(day));
    say(&mut desk, "Read it.", looks(8, MORE, &[says("Never.")]));
    let (asked, yes) = question(&mut desk);
    assert_eq!(asked["code"], "ask_to_continue");
    let before = desk.requests().len();
    desk.app().value("burst.continue", yes);
    let (asked, _) = question(&mut desk);
    assert_eq!(asked["code"], "daily_stop");
    assert!(desk.requests().len() > before);
    // Whatever was set aside fitted beside what was spent by then.
    for (at, reserve) in reserves(&mut desk).into_iter().enumerate() {
        let before = cost(at as u64, MORE);
        assert!(before + reserve <= day, "{at}: {before} and {reserve}");
    }
}

/// Files with a word of their own in each, and the replies that read them.
fn pages(desk: &Desk, count: usize) -> (Vec<Canary>, Vec<Value>) {
    let page = |at: usize| {
        let (path, word) = (format!("src/{at}.txt"), Canary::new());
        desk.write(&path, &format!("{}\n", word.0));
        (word, asks(&[read(&path)]))
    };
    (0..count).map(page).unzip()
}

/// An agent on a ChatGPT plan gets no tools yet, also when the user has said yes to
/// everything. It is told that it can't look at files, and nothing else of them.
#[test]
fn a_plan_without_tools() {
    let mut desk = Desk::new(&["ana@chatgpt"]);
    let (ana, session) = (desk.agents[0].clone(), desk.session.clone());
    let title = Canary::new();
    let app = desk.app();
    app.plan_limits(json!("off"), json!("off"));
    app.value("agent.set_plan_documents", json!({"id": ana, "on": true}));
    let new = json!({"session_id": session, "title": title.0, "text": "One.\n"});
    app.value("docs.create", new);
    let said = desk.talk("Read them all.", json!([says("I can't.")]));
    assert_eq!(line(&said[1]), "agent: I can't.");
    let request = desk.requests().remove(0);
    assert_eq!(tools(&request), [""; 0]);
    let request = request.to_string();
    assert!(request.contains(WITHOUT_FILES) && !title.is_in(request.as_bytes()));
    // That is no matter of its model, so nobody can try it again.
    let access = desk.app().value("agent.file_access", json!({"id": ana}));
    assert_eq!(access["can_read"], "no");
    assert_eq!(access["why_not"], "route");
}

/// One on a Claude plan has the same tools as one with a key. Its program takes them
/// with every model, so nobody has to try whether it does.
#[test]
fn a_plan_with_tools() {
    let of = |name: &str, can_read: &str| {
        let mut desk = Desk::new(&[name]);
        let (agent, session) = (desk.agents[0].clone(), desk.session.clone());
        let app = desk.app();
        app.plan_limits(json!("off"), json!("off"));
        app.value("agent.set_plan_documents", json!({"id": agent, "on": true}));
        let new = json!({"session_id": session, "title": "Garden", "text": "One.\n"});
        app.value("docs.create", new);
        desk.talk("Read them all.", json!([says("I will.")]));
        let access = desk.app().value("agent.file_access", json!({"id": agent}));
        assert_eq!(access["can_read"], can_read);
        assert_eq!(access["why_not"], Value::Null);
        let request = desk.requests().remove(0);
        assert!(!request.to_string().contains(WITHOUT_FILES));
        assert!(request.to_string().contains("Garden"));
        tools(&request)
    };
    let plan = of(&format!("ana@{PLAN}"), "yes");
    assert_eq!(plan.len(), 7);
    assert_eq!(plan, of("ana", "unknown"));
}

fn desk_on_a_plan() -> Desk {
    Desk::new(&[&format!("ana@{PLAN}")])
}

/// A plan is counted in requests, and a reply with looks takes several. When they
/// reach the number to ask at, the reply waits with all that it has read, and goes
/// on with that.
#[test]
fn a_plan_asks_in_the_middle_of_a_reply() {
    let mut desk = desk_on_a_plan();
    let (words, mut replies) = pages(&desk, 4);
    replies.push(says("Four pages."));
    desk.app().plan_limits(json!(2), json!("off"));
    say(&mut desk, "Read them all.", json!(replies));

    let mut message = None;
    for sent in [2, 4] {
        let (asked, yes) = question(&mut desk);
        assert_eq!(asked["code"], "plan_ask_to_continue");
        let plan = json!({"used": sent, "limit": 2, "more": 2, "resets_at": null});
        assert_eq!(asked["plan"], plan);
        assert_eq!(asked["reserve_micro_usd"], Value::Null);
        let reply = &asked["reply"];
        assert_eq!(reply["files"], sent, "with the one that waits to be sent");
        for amount in ["spent_micro_usd", "answer_micro_usd"] {
            assert_eq!(reply[amount], Value::Null, "{amount}");
        }
        // It is one reply all the time.
        let is_same = *message.get_or_insert(reply["message_id"].clone()) == reply["message_id"];
        assert!(is_same);
        assert_eq!(last(&mut desk)["state"], "streaming");
        assert_eq!(desk.requests().len(), sent);
        // There is no amount for the answer alone, so it is no choice.
        let refused = desk.app().code("burst.answer_now", yes.clone());
        assert_eq!(refused, "answer_not_offered");
        desk.app().value("burst.continue", yes);
    }
    desk.app().until("burst.finished");

    let requests = desk.requests();
    assert_eq!(requests.len(), 5);
    for (at, request) in requests.iter().enumerate() {
        let rounds = answers(request);
        assert_eq!(rounds.len(), at);
        for (word, round) in words.iter().zip(rounds) {
            assert!(word.is_in(round[0].as_bytes()), "request {at}");
        }
    }
    let reply = last(&mut desk);
    assert_eq!(Some(&reply["id"]), message.as_ref());
    assert_eq!(line(&reply), "agent: Four pages.");
    assert_eq!(reply["cost"], json!({"micro_usd": null, "basis": "plan"}));
    // Each is one for the plan. For the user it is one reply.
    let today = desk.app().call("usage.today", json!({}));
    assert_eq!(
        (&today["plan_requests"], &today["unpriced"]),
        (&json!(5), &json!(0))
    );
    let purposes = desk
        .app()
        .query("SELECT purpose, cost_basis FROM usage_event ORDER BY seq");
    let first = [["reply", "plan"]].into_iter();
    let all: Vec<_> = first.chain([["reply_round", "plan"]; 4]).collect();
    assert_eq!(purposes, all);
}

/// A reply is told as well as its least known request.
#[test]
fn a_reply_of_several_requests_on_a_plan() {
    let mut desk = Desk::new(&[&format!("ana@{PLAN}")]);
    let (_, mut replies) = pages(&desk, 2);
    replies.push(says("Two pages."));
    desk.app().plan_limits(json!("off"), json!("off"));
    say(&mut desk, "Read them all.", json!(replies));
    desk.app().until("burst.finished");
    assert_eq!(desk.requests().len(), 3);
    let reply = last(&mut desk);
    assert_eq!(line(&reply), "agent: Two pages.");
    assert_eq!(reply["cost"], json!({"micro_usd": null, "basis": "plan"}));
    let today = desk.app().call("usage.today", json!({}));
    assert_eq!(
        (&today["plan_requests"], &today["unpriced"]),
        (&json!(3), &json!(0))
    );
}

/// While its reply waits for an answer an agent is moved from a key to a plan, and
/// what it had read is let go of. So the same reply was paid for in both ways. No plan
/// is said to have paid for it then, and the dollars are not said to be all of it.
#[test]
fn a_key_and_a_plan_for_one_reply() {
    for plan in [PLAN, "chatgpt"] {
        let mut desk = Desk::new(&["sage"]);
        let sage = desk.agents[0].clone();
        large(&desk);
        desk.app().limits(json!(LIMIT), json!("off"));
        desk.app().plan_limits(json!("off"), json!("off"));
        let live = json!({"live": true, "holds_for_ms": 1});
        desk.app().call("fake.reading", live);
        say(&mut desk, "Read it.", looks(4, MORE, &[]));
        let (asked, yes) = question(&mut desk);
        desk.app().until("burst.let_go");
        let moved = json!({"id": sage, "provider": plan});
        desk.app().value("agent.update", moved);
        desk.app().script(plan, json!([says("I can't look.")]));
        desk.app().value("burst.continue", yes);
        desk.app().until("burst.finished");
        let reply = last(&mut desk);
        assert_eq!(line(&reply), "agent: I can't look.");
        assert_eq!(asked["reply"]["message_id"], reply["id"]);
        let cost = json!({"micro_usd": null, "basis": "unknown"});
        assert_eq!(reply["cost"], cost, "{plan}");
    }
}

/// The plan has nothing left in the middle of a reply. That reply is over, and
/// says what was written for it. A yes, which can be days later, is for another
/// one, which finds that in the list and reads its files itself.
#[test]
fn a_plan_is_used_up_in_the_middle_of_a_reply() {
    let mut desk = desk_on_a_plan();
    let (words, replies) = pages(&desk, 1);
    let ana = desk.agents[0].clone();
    let app = desk.app();
    app.plan_limits(json!("off"), json!("off"));
    app.value("agent.set_plan_documents", json!({"id": ana, "on": true}));
    let look = replies[0].clone();
    let up = json!({"error": {"code": "plan_used_up"}});
    let write = asks(&[create("The pages", "One so far.\n")]);
    say(&mut desk, "Write it up.", json!([look, write, up]));

    let (asked, yes) = question(&mut desk);
    assert_eq!(asked["code"], "plan_used_up");
    assert_eq!(asked["reply"], Value::Null, "there is none to go on with");
    let first = last(&mut desk);
    assert_eq!(first["end"]["code"], "plan_used_up");
    assert_eq!(first["reading"]["files"], 1);
    assert_eq!(first["documents"][0]["title"]["text"], "The pages");
    assert_eq!(first["documents"].as_array().map(Vec::len), Some(1));

    let again = json!([look, says("It is written up.")]);
    desk.app().script(PLAN, again);
    desk.app().value("burst.continue", yes);
    desk.app().until("burst.finished");
    let requests = desk.requests();
    assert_eq!(requests.len(), 5);
    assert!(answers(&requests[3]).is_empty(), "it begins with nothing");
    assert!(!words[0].is_in(requests[3].to_string().as_bytes()));
    assert!(requests[3].to_string().contains("The pages"));
    let second = last(&mut desk);
    assert_eq!(line(&second), "agent: It is written up.");
    assert_ne!(second["id"], first["id"]);
    assert_eq!(second["documents"], Value::Null);
}

/// The first request can already be more than the user is not asked about. The
/// question is for all of the reply then too.
#[test]
fn a_question_before_the_first_look() {
    let mut desk = Desk::new(&["sage"]);
    large(&desk);
    desk.app().limits(json!(1_000), json!("off"));
    say(&mut desk, "Read it.", json!([says("I have not looked.")]));
    let (asked, now) = question(&mut desk);
    assert_eq!(asked["code"], "ask_to_continue");
    assert_eq!(asked["reply"]["message_id"], Value::Null);
    assert_eq!(asked["reply"]["files"], 0);
    assert!(desk.requests().is_empty());
    // An answer now is one without a look at anything.
    desk.app().value("burst.answer_now", now);
    desk.app().until("burst.finished");
    let requests = desk.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["last"], true);
    assert_eq!(line(&last(&mut desk)), "agent: I have not looked.");
}

/// AC6. What an agent reads is in no reading of the meter afterwards, and what
/// the tools take of a request is.
#[test]
fn meter_and_context() {
    let mut desk = Desk::over_a_window(200_000);
    let session = desk.session.clone();
    let sage = desk.agents[0].clone();
    let meter = |desk: &mut Desk| context_meter::reading(desk.app(), &session, &sage);
    large(&desk);
    let with_tools = meter(&mut desk);
    desk.may_read(false);
    let without = meter(&mut desk);
    let tools_take = number(&with_tools["tokens"]) - number(&without["tokens"]);
    // Two descriptions, and what a provider says around them.
    assert!((300..3_000).contains(&tools_take), "{tools_take}");
    let of = |it: &Value, part: &str| number(&it["parts"][part]);
    for part in ["profile", "conversation", "threads", "plan"] {
        assert_eq!(of(&with_tools, part), of(&without, part), "{part}");
    }
    desk.may_read(true);

    // The first request says how long the conversation is. The ones after it
    // have files in them.
    let mut first = counted("", 5_000);
    first["asks"] = json!([read("src/large.txt")]);
    first["text"] = json!([]);
    say(
        &mut desk,
        "Read it.",
        json!([first, counted("Done.", 60_000)]),
    );
    desk.app().until("burst.finished");
    let after = meter(&mut desk);
    assert_eq!(after["basis"], "counted", "{after}");
    let tokens = number(&after["tokens"]);
    assert!((5_000..6_000).contains(&tokens), "{tokens}");
}

/// AC6 and AC16. The next look would leave too little room for the answer, so
/// there is none.
#[test]
fn a_window_that_is_nearly_full() {
    let mut desk = Desk::over_a_window(200_000);
    long(&desk, 200);
    let session = desk.session.clone();
    say(&mut desk, "Hello.", json!([counted("Hello.", 157_000)]));
    desk.app().until("burst.finished");
    let mut look = counted("", 157_050);
    look["asks"] = json!([read("src/large.txt")]);
    say(&mut desk, "Read it.", json!([look, uncounted("Short.")]));
    desk.app().until("burst.finished");
    let requests = desk.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1]["last"], false);
    assert_eq!(requests[2]["last"], true, "more would be too much");
    let page = desk.app().page(&session);
    assert_eq!(line_of(&page), "agent: Short.");
    assert_eq!(reserved(&mut desk), 0);
}

fn line_of(page: &Value) -> String {
    line(
        page["messages"]
            .as_array()
            .expect("a list")
            .last()
            .expect("one"),
    )
}

/// The user says no while the agent is at it. No file is opened any more, none
/// that was read is sent, and the next reply has no tools.
#[test]
fn turned_off_in_the_middle() {
    let mut desk = Desk::new(&["sage"]);
    let canary = large(&desk);
    let session = desk.session.clone();
    say(
        &mut desk,
        "Read it.",
        json!([look(), {"text": ["Let me"], "open": true}]),
    );
    desk.app().until_text("Let me");
    desk.may_read(false);
    desk.app()
        .more("openai", json!({"asks": [read("src/large.txt")]}));
    desk.app().until("burst.finished");
    let page = desk.app().page(&session);
    assert_eq!(line_of(&page), "agent: - (interrupted: reading_off)");
    assert_eq!(desk.requests().len(), 2);

    say(&mut desk, "And now?", json!([says("I can't.")]));
    desk.app().until("burst.finished");
    let last = desk.requests().pop().expect("a request");
    assert!(tools(&last).is_empty());
    assert!(
        last["system"]
            .to_string()
            .contains(&WITHOUT_FILES.replace('"', "\\\""))
    );
    assert!(!canary.is_in(last.to_string().as_bytes()));

    // The same while a question is open. What was read before that is not sent
    // after a yes.
    desk.may_read(true);
    desk.app().limits(json!(LIMIT), json!("off"));
    say(&mut desk, "Read it.", looks(8, MORE, &[says("Never.")]));
    let (_, yes) = question(&mut desk);
    let sent = desk.requests().len();
    desk.may_read(false);
    desk.app().value("burst.continue", yes);
    desk.app().until("burst.finished");
    assert_eq!(desk.requests().len(), sent);
    let page = desk.app().page(&session);
    assert_eq!(line_of(&page), "agent: - (interrupted: reading_off)");
    assert_eq!(reserved(&mut desk), 0);
    assert_eq!(files_with(&desk.scene.engine, &[&canary]), [""; 0]);
}

/// AC21. What was read is for the provider that it was read for. The agent gets
/// another one in the middle, and that one hears nothing of it.
#[test]
fn reply_stays_with_its_provider() {
    let mut desk = Desk::new(&["sage"]);
    let canary = large(&desk);
    let (session, sage) = (desk.session.clone(), desk.agents[0].clone());
    let key = json!({"provider": "anthropic", "key": "fake-key"});
    desk.app().run("secrets.set", key);
    for model in [MODEL, "another-model"] {
        for provider in ["openai", "anthropic"] {
            desk.app().cheap(provider, model);
        }
    }
    for (what, change) in [
        ("a provider", json!({"id": sage, "provider": "anthropic"})),
        ("a model", json!({"id": sage, "model": "another-model"})),
    ] {
        let before = desk.requests().len();
        say(
            &mut desk,
            what,
            json!([look(), {"text": ["Let me"], "open": true}]),
        );
        desk.app().until_text("Let me");
        desk.app().value("agent.update", change);
        desk.app()
            .more("openai", json!({"asks": [read("src/large.txt")]}));
        desk.app().until("burst.finished");
        let page = desk.app().page(&session);
        assert_eq!(
            line_of(&page),
            "agent: - (interrupted: agent_changed)",
            "{what}"
        );
        assert_eq!(desk.requests().len(), before + 2);
        assert!(desk.app().requests("anthropic").is_empty());
        let back = json!({"id": sage, "provider": "openai", "model": MODEL});
        desk.app().value("agent.update", back);
    }

    // And while a question is open.
    desk.app().limits(json!(LIMIT), json!("off"));
    say(&mut desk, "Read it.", looks(8, MORE, &[says("Never.")]));
    let (_, yes) = question(&mut desk);
    let sent = desk.requests().len();
    desk.app()
        .value("agent.update", json!({"id": sage, "provider": "anthropic"}));
    desk.app().value("burst.continue", yes);
    desk.app().until("burst.finished");
    assert_eq!(desk.requests().len(), sent);
    let page = desk.app().page(&session);
    assert_eq!(line_of(&page), "agent: - (interrupted: agent_changed)");
    // Before anything was read there is nothing to protect: whoever it is by
    // then is asked.
    desk.app().limits(json!(1), json!("off"));
    let back = json!({"id": sage, "provider": "openai", "model": MODEL});
    desk.app().value("agent.update", back.clone());
    say(&mut desk, "Hello.", json!([]));
    let (_, yes) = question(&mut desk);
    desk.app()
        .value("agent.update", json!({"id": sage, "provider": "anthropic"}));
    desk.app()
        .script("anthropic", json!([says("Hello from here.")]));
    desk.app().value("burst.continue", yes);
    desk.app().until("burst.finished");
    let page = desk.app().page(&session);
    assert_eq!(line_of(&page), "agent: Hello from here.");
    let heard = json!(desk.app().requests("anthropic")).to_string();
    assert!(!canary.is_in(heard.as_bytes()));
}

impl Desk {
    /// With an agent whose model can read this much, for the price of the others.
    fn over_a_window(tokens: u64) -> Self {
        let scene = Scene::new();
        let top = projws::repository(&scene.real.join("pond"));
        let mut desk = Self::over(scene, top, &["sage@anthropic"]);
        let sage = desk.agents[0].clone();
        desk.app().cheap("anthropic", SMALL);
        desk.app()
            .value("agent.update", json!({"id": sage, "model": SMALL}));
        let session = desk.session.clone();
        let read = context_meter::reading(desk.app(), &session, &sage);
        assert_eq!(read["window"], tokens, "{read}");
        desk
    }
}
