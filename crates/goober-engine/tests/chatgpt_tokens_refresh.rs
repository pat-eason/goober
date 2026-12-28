//! Staying signed in with ChatGPT: renewing tokens once, whatever breaks on the
//! way. Against a stub on this Mac; nothing here reaches OpenAI.

mod chatgpt_tokens;
mod common;
mod terminal;

use std::net::{Ipv4Addr, TcpListener};
use std::thread;
use std::time::Duration;

use chatgpt_tokens::{Goober, Patience, SWITCH, TOKEN, each_was_sent_once};
use common::wait_for;
use goober_protocol::chatgpt_tokens::{ChatGptWords, SignInOver};
use serde_json::{Value, json};

/// The words for a sign-in that is over, as its state and a request get them.
#[track_caller]
fn is_over(goober: &mut Goober, over: SignInOver) {
    let state = goober.state();
    assert_eq!(state["phase"], "signed_out", "{state}");
    assert_eq!(state["again"]["reason"], json!(over), "{state}");
    assert_eq!(state["again"]["text"], over.text());
    // Whose it was, and nothing that is only for somebody who is signed in.
    assert_eq!(state["account"], "Stub Person");
    assert_eq!(state["notice"], Value::Null);
    let expected = ("chatgpt_sign_in_again".to_owned(), over.text().to_owned());
    assert_eq!(goober.no_token(), expected);
    // Asking again asks nobody.
    let before = goober.stub.token_requests();
    for _ in 0..3 {
        assert_eq!(goober.no_token(), expected);
    }
    assert_eq!(goober.stub.token_requests(), before);
    // No token is left in the Keychain. Whoever asked hears of the end before it
    // is written there.
    let entry = wait_for("the reason in the Keychain", || {
        goober.entry().filter(|it| it["ended"] == json!(over))
    });
    assert!(!entry.to_string().contains("token"), "{entry}");
}

#[test]
fn chatgpt_refresh_serialised() {
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    // Twenty at once in the engine, and some that come while it waits.
    let many = goober.later("test.access_many", json!({"n": 20}));
    goober.wait_for_renewals(1);
    let more: Vec<_> = (0..4)
        .map(|_| goober.later("test.access", json!({})))
        .collect();
    // While it is on its way, the old token is nowhere any more.
    assert_eq!(goober.entry().expect("an entry")["ended"], "unfinished");
    assert_eq!(goober.state()["phase"], "signed_in");
    goober.stub.script(|it| it.hold_token = false);

    let tokens = many.get().expect("answers");
    let tokens = tokens.as_array().expect("a list");
    assert_eq!(tokens.len(), 20);
    assert!(tokens.iter().all(|it| it == "stub-access-token-r1"));
    for one in more {
        assert_eq!(one.get().expect("a token")["token"], "stub-access-token-r1");
    }
    assert_eq!(goober.stub.renewals(), [TOKEN]);
    // It lasts, so nobody asks again.
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);
    let stored = format!("has {TOKEN}-r1");
    wait_for("the new tokens in the Keychain", || {
        (goober.log().last() == Some(&stored)).then_some(())
    });
    assert_eq!(
        goober.log(),
        [
            format!("has {TOKEN}"),
            "ended unfinished".to_owned(),
            stored
        ]
    );

    // And from now on each of them ends at once. One after the other, each new
    // refresh token is sent once.
    goober.stub.script(|it| it.expires_in = 0);
    let first = goober.access().expect("a token");
    let renewed = goober.ask("test.refused", json!({"id": first["id"]}));
    assert_eq!(renewed.expect("renewed")["token"], "stub-access-token-r2");
    for number in 3..=8 {
        assert_eq!(goober.token(), format!("stub-access-token-r{number}"));
    }
    assert_eq!(goober.stub.renewals().len(), 8);
    each_was_sent_once(&goober.stub);
    assert_eq!(goober.stub.good(), [format!("{TOKEN}-r8")]);
}

#[test]
fn chatgpt_refresh_serialised_when_the_answer_is_lost() {
    // OpenAI has changed the token, and hangs up.
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hang_up = true);
    let codes = goober.call("test.access_many", json!({"n": 5}));
    assert!(
        codes
            .as_array()
            .expect("a list")
            .iter()
            .all(|it| it == "chatgpt_sign_in_again"),
        "{codes}"
    );
    goober.stub.script(|it| it.hang_up = false);
    is_over(&mut goober, SignInOver::Unfinished);
    assert_eq!(goober.stub.renewals(), [TOKEN]);
    // A new start changes nothing about it.
    let mut goober = goober.stopped();
    is_over(&mut goober, SignInOver::Unfinished);
    assert_eq!(goober.stub.renewals(), [TOKEN]);

    // Signing in again is with the client that OpenAI knows, and all is well.
    goober
        .stub
        .script(|it| it.refresh_token = "another".to_owned());
    goober.sign_in();
    let state = goober.state();
    assert_eq!(state["again"], Value::Null);
    let last = goober.stub.forms().pop().expect("a form");
    assert_eq!(last["client_id"], "oaiapp_stub0001");
    assert_eq!(goober.token(), "stub-access-token");
}

#[test]
fn chatgpt_refresh_serialised_when_nobody_knows() {
    // No answer in time, and answers that do not say what became of the token.
    let mut late = Goober::signed_in(0);
    late.use_stub(Patience {
        answer_ms: Some(300),
        ..Patience::default()
    });
    late.stub.script(|it| it.hold_token = true);
    assert_eq!(late.no_token().0, "chatgpt_sign_in_again");
    is_over(&mut late, SignInOver::Unfinished);
    // On a slow machine the time can be over before the stub has read it.
    assert!(late.stub.renewals().len() <= 1);

    for (status, body) in [
        (500, "<html>".to_owned()),
        (429, json!({"error": "rate_limited"}).to_string()),
        (200, "{}".to_owned()),
    ] {
        let mut goober = Goober::signed_in(0);
        goober
            .stub
            .script(|it| it.token_answer = Some((status, body)));
        assert_eq!(goober.no_token().0, "chatgpt_sign_in_again", "{status}");
        goober.stub.script(|it| it.token_answer = None);
        is_over(&mut goober, SignInOver::Unfinished);
        assert_eq!(goober.stub.renewals(), [TOKEN]);
    }
}

#[test]
fn chatgpt_refresh_serialised_across_a_crash() {
    // Killed while OpenAI has the token and before its answer.
    let goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let _lost = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    let mut goober = goober.killed();
    goober.stub.script(|it| it.hold_token = false);
    is_over(&mut goober, SignInOver::Unfinished);
    assert_eq!(goober.stub.renewals(), [TOKEN]);

    // Killed after the answer and before the new tokens are stored.
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let waiting = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    goober.tell_keychain(json!({"hold": "before"}));
    goober.stub.script(|it| it.hold_token = false);
    goober.wait_for_held_write();
    // Nobody waits for the Keychain to use the new token.
    let token = waiting.get().expect("a token");
    assert_eq!(token["token"], "stub-access-token-r1");
    let mut goober = goober.killed();
    is_over(&mut goober, SignInOver::Unfinished);
    assert_eq!(goober.stub.renewals(), [TOKEN]);

    // Killed right after they are stored: signed in, with the new ones.
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let _lost = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    goober.tell_keychain(json!({"hold": "after"}));
    goober.stub.script(|it| it.hold_token = false);
    goober.wait_for_held_write();
    let mut goober = goober.killed();
    assert_eq!(goober.state()["phase"], "signed_in");
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);
}

#[test]
fn chatgpt_refresh_serialised_when_the_engine_ends() {
    // An engine that is asked to end waits some seconds for the answer. On a
    // very busy machine that can be too short. Then it says so at the next
    // start, and the old token is not used again either.
    let goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let _lost = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    goober.engine.signal(nix::sys::signal::Signal::SIGTERM);
    goober.stub.script(|it| it.hold_token = false);
    let mut goober = goober.stopped();
    if goober.state()["phase"] == "signed_in" {
        assert_eq!(goober.token(), "stub-access-token-r1");
    } else {
        is_over(&mut goober, SignInOver::Unfinished);
    }
    assert_eq!(goober.stub.renewals(), [TOKEN]);
}

#[test]
fn chatgpt_rotation_not_saved() {
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let waiting = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    // OpenAI has changed the token, and now the Keychain says no.
    goober.tell_keychain(json!({"refuse_set": true}));
    goober.stub.script(|it| it.hold_token = false);
    let token = waiting.get().expect("a token");
    assert_eq!(token["token"], "stub-access-token-r1");
    let state = wait_for("the notice", || {
        let state = goober.state();
        state["notice"].is_string().then_some(state)
    });
    assert_eq!(state["phase"], "signed_in");
    assert_eq!(state["notice"], ChatGptWords::NOT_SAVED);
    // It is used from memory, and the old one is not sent again.
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);
    // Even for further renewals, as long as this engine runs.
    goober.stub.script(|it| it.expires_in = 0);
    let last = goober.access().expect("a token");
    let renewed = goober.ask("test.refused", json!({"id": last["id"]}));
    assert_eq!(renewed.expect("renewed")["token"], "stub-access-token-r2");
    goober.stub.script(|it| it.expires_in = 3600);
    assert_eq!(goober.token(), "stub-access-token-r3");
    each_was_sent_once(&goober.stub);
    assert_eq!(goober.entry().expect("an entry")["ended"], "unfinished");

    // The next use tries to write it again.
    goober.tell_keychain(json!({"refuse_set": false}));
    assert_eq!(goober.token(), "stub-access-token-r3");
    wait_for("the write", || {
        goober.state()["notice"].is_null().then_some(())
    });
    let stored = format!("{TOKEN}-r3");
    assert_eq!(
        goober.entry().expect("an entry")["refresh_token"],
        stored.as_str()
    );
    // After that a restart does no harm.
    let mut goober = goober.killed();
    assert_eq!(goober.token(), "stub-access-token-r3");
    assert_eq!(goober.stub.renewals().len(), 3);

    // And before it, the restart is what the notice was about.
    goober.stub.script(|it| it.hold_token = true);
    let last = goober.access().expect("a token");
    let _waiting = goober.later("test.refused", json!({"id": last["id"]}));
    goober.wait_for_renewals(4);
    goober.tell_keychain(json!({"refuse_set": true}));
    goober.stub.script(|it| it.hold_token = false);
    wait_for("the notice", || {
        goober.state()["notice"].is_string().then_some(())
    });
    let mut goober = goober.killed();
    is_over(&mut goober, SignInOver::Unfinished);
    each_was_sent_once(&goober.stub);
}

#[test]
fn a_token_that_the_keychain_does_not_let_go_of_is_not_sent() {
    let mut goober = Goober::signed_in(0);
    goober.tell_keychain(json!({"refuse_set": true}));
    let (code, text) = goober.no_token();
    assert_eq!(code, "chatgpt_keychain");
    assert_eq!(text, ChatGptWords::KEYCHAIN);
    assert!(goober.stub.renewals().is_empty());
    // Still signed in, and what the Keychain has is right.
    let state = goober.state();
    assert_eq!(state["phase"], "signed_in");
    assert_eq!(state["notice"], Value::Null);
    assert_eq!(goober.entry().expect("an entry")["refresh_token"], TOKEN);
    goober.tell_keychain(json!({"refuse_set": false}));
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);
}

#[test]
fn without_a_network_the_sign_in_stays() {
    let mut goober = Goober::signed_in(0);
    let nobody = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = nobody.local_addr().expect("an address").port();
    drop(nobody);
    goober.use_port(port, Patience::default());
    for _ in 0..3 {
        let (code, text) = goober.no_token();
        assert_eq!(code, "chatgpt_unreachable");
        assert_eq!(text, ChatGptWords::UNREACHABLE);
    }
    assert_eq!(goober.state()["phase"], "signed_in");
    // Never sent, so it is kept, here and in the Keychain, and is good later.
    let kept = format!("has {TOKEN}");
    wait_for("the token in the Keychain", || {
        (goober.log().last() == Some(&kept)).then_some(())
    });
    let mut goober = goober.killed();
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);
}

#[test]
fn a_renewal_begins_early_and_failing_then_does_no_harm() {
    // Good for two more minutes of an hour.
    let mut goober = Goober::signed_in(3600);
    assert_eq!(goober.token(), "stub-access-token");
    assert!(goober.stub.renewals().is_empty());
    let mut entry = goober.entry().expect("an entry");
    let now = goober_chatgpt_auth::now();
    entry["obtained_at"] = json!(now - 3480);
    entry["expires_at"] = json!(now + 120);
    let path = goober.engine.data_dir();
    let path = path.parent().expect("a parent").join("keychain");
    std::fs::write(path.join(goober_chatgpt_auth::ACCOUNT), entry.to_string()).expect("written");
    let mut goober = goober.killed();

    let nobody = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = nobody.local_addr().expect("an address").port();
    drop(nobody);
    goober.use_port(port, Patience::default());
    assert_eq!(goober.token(), "stub-access-token");
    goober.use_stub(Patience::default());
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);
}

#[test]
fn chatgpt_signed_out_paths() {
    for (status, code, over) in [
        (401, "refresh_token_reused", SignInOver::Reused),
        // Not used for 30 days.
        (401, "refresh_token_expired", SignInOver::Lapsed),
        (400, "token_expired", SignInOver::Lapsed),
        // Goober was removed in ChatGPT's settings.
        (401, "refresh_token_invalidated", SignInOver::Disconnected),
        (400, "invalid_grant", SignInOver::Disconnected),
    ] {
        let mut goober = Goober::signed_in(0);
        let refusal = json!({"error": code, "error_description": "do not show this"});
        goober
            .stub
            .script(|it| it.token_answer = Some((status, refusal.to_string())));
        assert_eq!(goober.no_token().1, over.text(), "{code}");
        goober.stub.script(|it| it.token_answer = None);
        is_over(&mut goober, over);
        assert_eq!(goober.stub.renewals(), [TOKEN]);
        let mut goober = goober.killed();
        is_over(&mut goober, over);
    }
}

#[test]
fn chatgpt_signed_out_paths_client_gone() {
    // OpenAI does not know the client any more, so the next sign-in is a first
    // one.
    let mut goober = Goober::signed_in(0);
    let refusal = json!({"error": "invalid_client"}).to_string();
    goober
        .stub
        .script(|it| it.token_answer = Some((401, refusal)));
    goober.no_token();
    goober.stub.script(|it| {
        it.token_answer = None;
        it.issued_client = "oaiapp_stub0002".to_owned();
        it.refresh_token = "another".to_owned();
    });
    is_over(&mut goober, SignInOver::Disconnected);
    goober.sign_in();
    let entry = goober.entry().expect("an entry");
    assert_eq!(entry["client_id"], "oaiapp_stub0002");
}

/// What was asked for in one sign-in never goes out with the next. When it is another
/// person's, what still runs ends as well.
#[test]
fn a_request_stays_with_its_sign_in() {
    for (subject, is_another) in [("user-stub-0001", false), ("user-stub-0002", true)] {
        let mut goober = Goober::signed_in(3600);
        let ask = |goober: &mut Goober| {
            let access = goober.access().expect("a token");
            json!({"id": access["id"]})
        };
        let (runs, refused) = (ask(&mut goober), ask(&mut goober));
        // OpenAI has forgotten Goober, which is the only way for somebody else to
        // sign in without a sign-out before.
        let gone = json!({"error": "invalid_client"}).to_string();
        goober.stub.script(|it| it.token_answer = Some((401, gone)));
        let over = goober.ask("test.refused", refused.clone());
        assert_eq!(over.expect_err("no token").0, "chatgpt_sign_in_again");
        goober.stub.script(|it| {
            it.token_answer = None;
            it.subject = subject.to_owned();
            it.issued_client = "oaiapp_stub0002".to_owned();
            it.access_token = "token-of-the-next".to_owned();
            it.refresh_token = "another".to_owned();
        });
        goober.sign_in();

        for one in [&runs, &refused] {
            let answer = goober.ask("test.refused", one.clone());
            assert_eq!(answer.expect_err("no token").0, "chatgpt_signed_out");
        }
        if is_another {
            wait_for("the request to stop", || {
                (goober.call("test.stopped", runs.clone()) == true).then_some(())
            });
        } else {
            assert_eq!(goober.call("test.stopped", runs.clone()), false);
        }
        // Whoever asks from now on gets the new one, and can have it renewed.
        assert_eq!(goober.token(), "token-of-the-next");
        let next = ask(&mut goober);
        let renewed = goober.ask("test.refused", next).expect("a token");
        assert_eq!(renewed["token"], "token-of-the-next-r1");
    }
}

#[test]
fn chatgpt_signed_out_paths_unexpected_401() {
    let mut goober = Goober::signed_in(3600);
    let first = goober.access().expect("a token");
    assert_eq!(first["token"], "stub-access-token");
    // Two requests with the same token are refused. It is renewed once.
    let again = json!({"id": first["id"]});
    let two = [
        goober.later("test.refused", again.clone()),
        goober.later("test.refused", again.clone()),
    ];
    for one in two {
        assert_eq!(one.get().expect("a token")["token"], "stub-access-token-r1");
    }
    // One that hears of it later gets the new one too.
    let second = goober.ask("test.refused", again).expect("a token");
    assert_eq!(second["token"], "stub-access-token-r1");
    assert_eq!(goober.stub.renewals(), [TOKEN]);

    // OpenAI refuses the new token as well, so that is the end. No loop.
    let refused = goober.ask("test.refused", json!({"id": second["id"]}));
    let (code, text) = refused.expect_err("no token");
    assert_eq!(code, "chatgpt_sign_in_again");
    assert_eq!(text, ChatGptWords::DISCONNECTED);
    is_over(&mut goober, SignInOver::Disconnected);
    assert_eq!(goober.stub.renewals(), [TOKEN]);
}

#[test]
fn a_token_that_ran_out_before_it_was_used_ends_nothing() {
    // The Mac slept between giving the token out and sending the request, twice
    // in a row. OpenAI refuses both, and only because their time was over.
    let mut goober = Goober::signed_in(3600);
    goober.stub.script(|it| it.expires_in = 2);
    let first = goober.access().expect("a token");
    let second = goober.ask("test.refused", json!({"id": first["id"]}));
    let second = second.expect("a token");
    assert_eq!(second["token"], "stub-access-token-r1");
    thread::sleep(Duration::from_secs(3));
    goober.stub.script(|it| it.expires_in = 3600);
    let third = goober.ask("test.refused", json!({"id": second["id"]}));
    let third = third.expect("a token");
    assert_eq!(third["token"], "stub-access-token-r2");
    assert_eq!(goober.stub.renewals().len(), 2);

    // This one is fresh, so a refusal means what it says.
    let refused = goober.ask("test.refused", json!({"id": third["id"]}));
    assert_eq!(refused.expect_err("no token").0, "chatgpt_sign_in_again");
    is_over(&mut goober, SignInOver::Disconnected);
}

/// The user alone turns it, and what runs goes on. Nobody is signed out, and OpenAI
/// hears nothing.
#[test]
fn chatgpt_switch_ends_nothing() {
    let mut goober = Goober::signed_in(3600);
    let access = goober.access().expect("a token");
    let (before, entry) = (goober.stub.token_requests(), goober.entry());
    let of_key = |on: bool| json!({"key": SWITCH, "value": on});
    let refused = goober.ask("settings.set", of_key(false));
    assert_eq!(refused.expect_err("refused").0, "setting_user_only");
    for wrong in [json!({}), json!({"enabled": "no"}), json!({"on": false})] {
        assert!(goober.ask("chatgpt.set_enabled", wrong).is_err());
    }
    assert_eq!(goober.token(), "stub-access-token");

    goober.switch(false);
    goober.switch(false);
    assert_eq!(goober.no_token().0, "chatgpt_off");
    // A request with this token would be running now.
    let stopped = goober.call("test.stopped", json!({"id": access["id"]}));
    assert_eq!(stopped, json!(false));
    assert_eq!(goober.state()["phase"], "signed_in");
    assert_eq!(goober.entry(), entry);
    goober.switch(true);
    assert_eq!(goober.token(), access["token"]);
    assert_eq!(goober.stub.token_requests(), before);
    assert!(goober.stub.revocations().is_empty());
}

#[test]
fn chatgpt_disabled_no_refresh() {
    let mut goober = Goober::signed_in(0);
    let access = goober.access().expect("a token");
    goober.stub.script(|it| it.expires_in = 0);
    let before = goober.stub.token_requests();
    goober.switch(false);
    let off = ("chatgpt_off".to_owned(), ChatGptWords::OFF.to_owned());
    for _ in 0..3 {
        assert_eq!(goober.no_token(), off);
        let refused = goober.ask("test.refused", json!({"id": access["id"]}));
        assert_eq!(refused, Err(off.clone()));
    }
    let notice = goober.call("chatgpt.sign_in_notice", json!({}));
    let ticket = json!({"ticket": notice["ticket"]});
    let start = goober.ask("chatgpt.sign_in_start", ticket.clone());
    assert_eq!(start, Err(off));
    assert_eq!(goober.stub.token_requests(), before);
    assert_eq!(goober.state()["phase"], "signed_in");

    // On again, everything goes on where it was, also with the same ticket.
    goober.switch(true);
    let renewed = goober.ask("test.refused", json!({"id": access["id"]}));
    assert_eq!(renewed.expect("a token")["token"], "stub-access-token-r2");
    goober.call("chatgpt.sign_in_start", ticket);
    goober.call("chatgpt.sign_in_cancel", json!({}));
}
