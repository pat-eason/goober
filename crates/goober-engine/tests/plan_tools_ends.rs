//! The program of the user's Claude plan waits between two requests of a reply: for a
//! file, for the user's yes, and for whether it may go on at all. However that ends, it
//! gets nothing that it may not have, nothing is left of it, and each request that it
//! can have made is in the books.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod plan_tools;
mod projws;
mod workspace;

use std::path::PathBuf;

use chat::Talk;
use claude_plan::says::{begins, credits, event, piece, result};
use claude_plan::tools::{answers, asks, call, reads, round, still_waits, takes};
use common::wait_for;
use nix::sys::signal::Signal;
use nix::sys::stat::Mode;
use plan_tools::{Garden, beans, one_look};
use serde_json::{Value, json};
use workspace::App;

/// For a limit that has to pass. The first ones can be too short for a busy machine,
/// and then the next one is tried.
const SHORT: [u64; 5] = [200, 800, 3_200, 12_800, 51_200];

const PLAN: &str = "reply plan";

/// It says nothing more, and stays.
fn for_ever() -> Value {
    json!("@wait for ever")
}

/// Nobody has said yes, or nobody could.
fn has_got_nothing(garden: &Garden) {
    assert_eq!(garden.given(), [""; 0], "it was given something");
}

/// Its files are in git, which waits for a file of the user's that nobody writes. So
/// Goober is busy with the first look until this is removed, or git was given up.
fn slow_git(garden: &Garden) -> PathBuf {
    projws::repository(&garden.top);
    let own = garden.home.path().join(".config/git/ignore");
    std::fs::create_dir_all(own.parent().expect("a parent")).expect("creates");
    nix::unistd::mkfifo(&own, Mode::S_IRWXU).expect("a pipe");
    own
}

/// While it waits for the user it does something by itself. It is ended at once, before
/// anybody has answered, and there is nothing left to answer.
#[test]
fn it_goes_on_by_itself() {
    let mut garden = Garden::new();
    let ours = json!([{"type": "tool_result", "tool_use_id": "toolu_1", "content": "Mine."}]);
    let own_result = json!({
        "type": "user", "parent_tool_use_id": null, "message": {"role": "user", "content": ours},
    });
    let task = json!({"type": "system", "subtype": "task_started", "task_id": "t"});
    for (more, further, code) in [
        (begins(), true, "bad_response"),
        (own_result, true, "plan_tool_unfit"),
        (task, true, "bad_response"),
        (json!("@sh exit 0"), false, "interrupted"),
    ] {
        let before = garden.books().len();
        let answered = garden.stand.answered();
        garden.asks_in_the_middle([json!("@wait on"), more, for_ever()]);
        garden.stand.say("on", "");
        garden.stand.app.until("burst.withdrawn");
        // The user is only asked before the next one if they can do something about it.
        if let Some(asked) = garden.until_over() {
            assert_eq!(asked, code);
            garden.stop();
        }
        let end = garden.last();
        assert_eq!(end, format!("agent: - (interrupted: {code})"));
        has_got_nothing(&garden);
        assert_eq!(garden.stand.answered(), answered + 1, "{code}");
        let mut expected = vec![PLAN];
        expected.extend(further.then_some("reply_round plan"));
        assert_eq!(garden.books()[before..], expected, "{code}");
        garden.stand.forget("on");
        garden.nothing_is_left();
    }
}

/// And while Goober looks at something for it. That is given up before it is done, and
/// the next look is not begun.
#[test]
fn it_goes_on_during_a_look() {
    let is_given_up = || {
        let mut garden = Garden::new();
        let own = slow_git(&garden);
        let mut says = asks("Let me look.", &[beans(), reads("toolu_2", "peas.md")]);
        says.extend([json!("@wait on"), begins(), for_ever()]);
        garden.reply(says);
        garden.say("What about the beans?");
        garden.stand.app.until("message.went_on");
        garden.stand.say("on", "");
        garden.until_finished();
        garden.nothing_is_left();
        has_got_nothing(&garden);
        assert_eq!(garden.books(), [PLAN, "reply_round plan"]);
        assert_eq!(garden.stand.counted(), 2);
        std::fs::remove_file(own).expect("removes");
        // Goober has a limit of its own for git and says so. A busy machine can need all
        // of that time, and then it has to be seen once more.
        !garden.stand.engine.log().contains("git did not say")
    };
    assert!((0..20).any(|_| is_given_up()), "the look goes on");
}

/// It goes on by itself while a document is written for it. That one is there, because a
/// write is never broken off. Another one is not begun, and no request goes out.
#[test]
fn nothing_more_is_written_for_it() {
    let write = |id: &str, title: &str| {
        let new = json!({"title": title, "text": "Soon.\n"});
        call(id, "create_document", new)
    };
    let hold = |garden: &mut Garden, on: bool| {
        let app = &mut garden.stand.app;
        let held = app.call("fake.documents", json!({"hold": on}));
        held["held"].as_u64().expect("a number")
    };
    let both = [write("toolu_1", "Beans"), write("toolu_2", "Peas")];
    for calls in [&both[..], &both[..1]] {
        let mut garden = Garden::new();
        garden.may_write(true);
        let mut says = asks("", calls);
        says.extend([json!("@wait on"), begins(), json!("@sh exit 0")]);
        garden.reply(says);
        hold(&mut garden, true);
        garden.say("Write something.");
        wait_for("the first one", || {
            (hold(&mut garden, true) > 0).then_some(())
        });
        garden.stand.say("on", "");
        // Goober has read all of it by then.
        garden.nothing_is_left();
        hold(&mut garden, false);
        garden.until_finished();
        has_got_nothing(&garden);
        let titles = garden.documents();
        let titles: Vec<_> = titles.iter().map(|it| &it["title"]["text"]).collect();
        assert_eq!(titles, ["Beans"]);
        // The first one, and the one that it can have made by itself.
        assert_eq!(garden.books(), [PLAN, "reply_round plan"]);
        assert_eq!(garden.stand.counted(), 2);
    }
}

/// Everything that the user can say no to while it waits. It counts for what would go
/// out next, also when they say yes to the question that was open.
#[test]
fn each_no_holds() {
    // The switch of the plan. A program that waits is not kept for that.
    let mut garden = Garden::new();
    garden.asks_in_the_middle(takes(&[beans()]));
    garden.stand.turn(false);
    garden.stand.wait_for_the_end_of_all();
    garden.go_on();
    assert_eq!(garden.stand.until_held(), "plan_off");
    has_got_nothing(&garden);
    assert_eq!(garden.stand.counted(), 1);
    garden.stop();

    // Reading files in this project, and the agent.
    garden.stand.turn(true);
    garden.asks_in_the_middle(takes(&[beans()]));
    garden.may_read(false);
    garden.go_on();
    garden.until_finished();
    assert_eq!(garden.last(), "agent: - (interrupted: reading_off)");
    garden.may_read(true);
    garden.nothing_is_left();
    garden.asks_in_the_middle(takes(&[beans()]));
    let other = json!({"id": garden.room.agents[0], "model": "other-model"});
    garden.stand.app.value("agent.update", other);
    garden.go_on();
    garden.until_finished();
    assert_eq!(garden.last(), "agent: - (interrupted: agent_changed)");
    garden.nothing_is_left();
    has_got_nothing(&garden);
    assert_eq!((garden.stand.answered(), garden.stand.counted()), (3, 3));
}

/// Another reply shows meanwhile that the plan is used up and usage credits pay. Nothing
/// goes on without a yes to that, and with one it is the same program that does.
#[test]
fn credits_need_a_yes_of_their_own() {
    let mut garden = Garden::new();
    let mut then = takes(&[beans()]);
    then.extend(answers("In May."));
    garden.asks_in_the_middle(then);
    let other = garden.stand.app.session(&garden.room.project);
    let mut shows = vec![begins(), credits(Value::Null)];
    shows.extend(answers("On credits").split_off(1));
    garden.reply(shows);
    garden.stand.app.say(&other, "Hello.");
    garden.until_finished();

    garden.go_on();
    assert_eq!(garden.stand.until_held(), "plan_usage_credits");
    has_got_nothing(&garden);
    assert_eq!(garden.stand.counted(), 2);
    garden.go_on();
    garden.until_finished();
    assert_eq!(garden.last(), "agent: In May.");
    assert_eq!((garden.stand.answered(), garden.stand.counted()), (2, 3));
    assert_eq!(
        garden.books(),
        [PLAN, "reply unknown", "reply_round unknown"]
    );
}

/// The limit of the day counts between two requests as well. When the user raises it, the
/// reply goes on where it was.
#[test]
fn the_day_has_an_end() {
    let mut garden = Garden::new();
    garden.stand.app.plan_limits(json!("off"), json!(1));
    garden.reply(one_look("In May."));
    garden.say("When do I sow them?");
    assert_eq!(garden.stand.until_held(), "plan_daily_stop");
    has_got_nothing(&garden);
    garden.go_on();
    assert_eq!(garden.stand.until_held(), "plan_daily_stop");
    has_got_nothing(&garden);
    garden.stand.app.plan_limits(json!("off"), json!(2));
    garden.go_on();
    garden.until_finished();
    assert_eq!(garden.last(), "agent: In May.");
    assert_eq!((garden.stand.answered(), garden.stand.counted()), (1, 2));
}

/// It never has enough, and pays no attention to how often it may ask. After ten rounds
/// there is one request for the answer, and none after that.
#[test]
fn it_never_has_enough() {
    let mut garden = Garden::new();
    let looks = (0..14).flat_map(|at| round("", &[reads(&format!("toolu_{at}"), "beans.md")]));
    garden.reply(looks.collect::<Vec<_>>());
    let end = garden.talk("Read it.");
    assert!(end.starts_with("agent: - (interrupted: "), "{end}");
    garden.nothing_is_left();
    assert_eq!(garden.given().len(), 10);
    assert_eq!((garden.stand.answered(), garden.stand.counted()), (1, 11));
}

/// A question can be open for longer than a program is kept. Then it is ended, however
/// often it says that it still waits, and somebody else has its place. What was written
/// stays written. After a yes another program goes on with what there is.
#[test]
fn a_question_has_an_end() {
    let mut garden = Garden::new();
    garden.may_write(true);
    // It is never silent for that long below, also on a busy machine.
    let limits = json!({"waits_ms": 2_000, "grace_ms": 200});
    garden.stand.set_up(limits);
    garden.stand.app.plan_limits(json!(2), json!("off"));
    let new = json!({"title": "The garden", "text": "Beans.\n"});
    let write = call("toolu_0", "create_document", new);
    let mut says = round("", &[write]);
    says.extend(asks("", &[beans()]));
    let still = still_waits(&beans());
    let again_and_again = format!("@sh while echo '{still}'; do /bin/sleep 0.02; done");
    says.push(json!(again_and_again));
    garden.reply(says);
    garden.say("Write it up.");
    assert_eq!(garden.stand.until_held(), "plan_ask_to_continue");
    // With this one both places are taken.
    let other = garden.stand.app.session(&garden.room.project);
    garden.stand.app.plan_limits(json!(1), json!("off"));
    let mut says = asks("", &[beans()]);
    says.push(for_ever());
    garden.reply(says);
    garden.stand.app.say(&other, "Read it.");
    assert_eq!(garden.stand.until_held(), "plan_ask_to_continue");
    garden.stand.wait_for_the_end_of_all();
    let third = garden.stand.app.session(&garden.room.project);
    garden.reply(answers("There is room."));
    garden.stand.app.say(&third, "Hello.");
    garden.until_finished();
    let lines = garden.stand.app.lines(&third);
    assert_eq!(lines[1], "agent: There is room.");

    assert_eq!(garden.question()["code"], "plan_ask_to_continue");
    let (given, read) = (garden.given().len(), garden.read().len());
    garden.reply(answers("It is all there."));
    garden.go_on();
    garden.until_finished();
    assert_eq!(garden.last(), "agent: It is all there.");
    assert_eq!(garden.given().len(), given, "nobody does it again");
    let next = Value::from(garden.read().split_off(read)).to_string();
    assert!(next.contains("Sow them"), "{next}");
    assert!(next.contains("The garden"), "{next}");
    assert_eq!(garden.documents().len(), 1);
    assert_eq!((garden.stand.answered(), garden.stand.counted()), (4, 5));
}

/// What was read is let go of even earlier, and the program that has it goes with that.
/// A yes begins the reply again.
#[test]
fn what_was_read_is_not_kept_in_a_program() {
    let mut garden = Garden::new();
    let live = |holds: u64| json!({"live": true, "call_ms": 120_000, "holds_for_ms": holds});
    garden.stand.app.run("fake.reading", live(1));
    garden.asks_in_the_middle([for_ever()]);
    garden.stand.app.until("burst.let_go");
    garden.stand.wait_for_the_end_of_all();
    garden.stand.app.run("fake.reading", live(600_000));
    let read = garden.read().len();
    garden.reply(answers("Which beans?"));
    garden.go_on();
    garden.until_finished();
    assert_eq!(garden.last(), "agent: Which beans?");
    has_got_nothing(&garden);
    let next = Value::from(garden.read().split_off(read)).to_string();
    assert!(!next.contains("Sow them"), "{next}");
}

/// All of a reply has an end too, whoever it is that takes so long.
#[test]
fn a_whole_reply_has_an_end() {
    for whole in SHORT {
        let mut garden = Garden::new();
        let limits = json!({"whole_ms": whole, "grace_ms": 200});
        garden.stand.set_up(limits);
        garden.stand.app.plan_limits(json!(1), json!("off"));
        let mut says = asks("", &[beans()]);
        says.push(for_ever());
        garden.reply(says);
        garden.say("Read it.");
        let held = garden.stand.app.until("burst.waiting");
        if held["data"]["code"] != "plan_ask_to_continue" {
            continue;
        }
        // Before anybody answers.
        garden.stand.wait_for_the_end_of_all();
        assert_eq!(garden.question()["code"], "plan_ask_to_continue");
        has_got_nothing(&garden);
        return;
    }
    panic!("never came so far");
}

/// The user stops the reply wherever it is.
#[test]
fn stop_ends_one_that_waits() {
    let mut garden = Garden::new();
    // During a question.
    garden.asks_in_the_middle(takes(&[beans()]));
    let deleted = json!({"id": garden.room.session});
    let deleted = garden.stand.app.try_run("session.purge", deleted);
    assert!(deleted.is_err(), "not while somebody answers");
    garden.stop();
    assert_eq!(garden.last(), "agent: - (interrupted: stopped)");
    garden.nothing_is_left();
    has_got_nothing(&garden);
    assert_eq!(garden.stand.counted(), 1);

    // Right after it has got an answer.
    let mut says = round("Let me look.", &[beans()]);
    says.extend([json!("@sh : >\"$say/got\""), for_ever()]);
    garden.reply(says);
    garden.say("What about the beans?");
    wait_for("its answer", || {
        garden.stand.says("got").exists().then_some(())
    });
    garden.stop();
    assert_eq!(garden.last(), "agent: - (interrupted: stopped)");
    garden.nothing_is_left();
    assert_eq!((garden.given().len(), garden.stand.counted()), (1, 3));

    // During a look.
    let own = slow_git(&garden);
    let mut says = asks("Let me look.", &[beans()]);
    says.extend(takes(&[beans()]));
    garden.reply(says);
    garden.say("What about the beans?");
    garden.stand.app.until("message.went_on");
    garden.stop();
    assert_eq!(garden.last(), "agent: - (interrupted: stopped)");
    garden.nothing_is_left();
    assert_eq!((garden.given().len(), garden.stand.counted()), (1, 4));
    std::fs::remove_file(own).expect("removes");
}

/// The engine is asked to end while the user is asked something.
#[test]
fn the_end_of_the_engine_ends_one_that_waits() {
    let mut garden = Garden::new();
    garden.asks_in_the_middle(takes(&[beans()]));
    garden.stand.engine.signal(Signal::SIGTERM);
    garden.stand.app.wait_for_the_end();
    garden.stand.wait_for_the_end_of_all();
    wait_for("the end of the engine", || {
        garden.stand.engine.log().contains(" stopped").then_some(())
    });
    has_got_nothing(&garden);
    assert_eq!(garden.stand.own("running").len(), 0);
    assert_eq!(garden.stand.own("texts").len(), 0);
}

/// What comes after a round fails or says nothing. Nobody tries it once more: it could
/// have been paid for, and the next one would read the files again.
#[test]
fn a_round_is_never_tried_again() {
    let mut garden = Garden::new();
    let overloaded = json!({
        "type": "assistant", "parent_tool_use_id": null, "error": "overloaded",
        "message": {"model": "<synthetic>", "content": [{"type": "text", "text": "-"}]},
    });
    let mut failed = result();
    failed["is_error"] = json!(true);
    let mut silent = vec![begins()];
    let stop = json!({"stop_reason": "end_turn"});
    silent.extend([
        event(json!({"type": "message_delta", "delta": stop, "usage": {"output_tokens": 0}})),
        event(json!({"type": "message_stop"})),
        result(),
    ]);
    let mut cut = vec![begins(), piece("In")];
    cut.push(json!("@sh exit 1"));
    for (at, (what, more)) in [
        ("an error", vec![overloaded, failed]),
        ("silence", silent),
        ("its end", vec![json!("@sh exit 1")]),
        ("its end in the middle", cut),
    ]
    .into_iter()
    .enumerate()
    {
        let mut says = round("Let me look.", &[beans()]);
        says.extend(more);
        garden.reply(says);
        let end = garden.talk("When do I sow them?");
        assert!(end.contains("(interrupted: "), "{what}: {end}");
        assert_eq!(garden.stand.answered(), at + 1, "{what}");
        assert_eq!(garden.stand.counted(), 2 * (at as u64 + 1), "{what}");
        garden.nothing_is_left();
    }
}
