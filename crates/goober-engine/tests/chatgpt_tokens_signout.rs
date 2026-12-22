//! Signing out of ChatGPT, and Cancel: the end, whatever is running at that
//! moment. Against a stub on this Mac; nothing here reaches OpenAI.

mod chatgpt_tokens;
mod common;
mod terminal;

use std::fs;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;

use chatgpt_tokens::{Goober, Patience, TOKEN, each_was_sent_once};
use common::{temp_dir, wait_for};
use goober_chatgpt_auth::stub::{Script, Stub};
use goober_protocol::chatgpt_tokens::ChatGptWords;
use serde_json::{Value, json};
use terminal::App;

/// Nobody is signed in, here and in the Keychain, now and after a restart.
#[track_caller]
fn nobody_is_signed_in(mut goober: Goober) -> Goober {
    for _ in 0..2 {
        let state = goober.state();
        assert_eq!(state["phase"], "signed_out", "{state}");
        assert_eq!(state["account"], Value::Null);
        assert_eq!(state["again"], Value::Null);
        assert_eq!(goober.no_token().0, "chatgpt_signed_out");
        assert_eq!(goober.entry(), None);
        goober = goober.killed();
    }
    goober
}

fn sign_out(goober: &mut Goober) -> Value {
    goober.call("chatgpt.sign_out", json!({}))
}

#[track_caller]
fn is_confirmed(signed_out: &Value) {
    let expected = json!({
        "revocation": "confirmed",
        "cleared": true,
        "text": ChatGptWords::REVOKED,
    });
    assert_eq!(signed_out, &expected);
}

#[track_caller]
fn is_unconfirmed(signed_out: &Value) {
    let expected = json!({
        "revocation": "unconfirmed",
        "cleared": true,
        "text": ChatGptWords::NOT_REVOKED,
    });
    assert_eq!(signed_out, &expected);
}

/// The port of an open sign-in.
fn port(address: &str) -> u16 {
    let (_, query) = address.split_once('?').expect("a query");
    let mut query = url::form_urlencoded::parse(query.as_bytes());
    let redirect = query.find(|(name, _)| name == "redirect_uri");
    let redirect = redirect.expect("a redirect address").1.into_owned();
    let rest = redirect.strip_prefix("http://127.0.0.1:").expect("a port");
    let (port, _) = rest.split_once('/').expect("a path");
    port.parse().expect("a number")
}

fn is_open(port: u16) -> bool {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// A sign-in whose code is at the stub, which keeps its answer back.
fn in_the_exchange(goober: &mut Goober) {
    goober.stub.script(|it| it.hold_token = true);
    let before = goober.stub.token_requests();
    let address = goober.begin();
    goober.approve(&address);
    wait_for("the code at the stub", || {
        (goober.stub.token_requests() == before + 1).then_some(())
    });
}

/// Wait until so many Cancels have ended a sign-in, whether or not they have
/// their answer yet.
fn wait_for_cancel(goober: &Goober, count: usize) {
    wait_for("a Cancel", || {
        let log = goober.engine.log();
        let seen = log.matches("chatgpt sign-in cancelled").count();
        (seen == count).then_some(())
    });
}

fn wait_for_revocations(goober: &Goober, expected: &[&str]) {
    wait_for("the revocations", || {
        (goober.stub.revocations() == expected).then_some(())
    });
}

#[test]
fn chatgpt_sign_out_wins_during_a_refresh() {
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let request = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    let leaving = goober.later("chatgpt.sign_out", json!({}));
    // It counts at once, before OpenAI has said anything.
    goober.wait_for_phase("signed_out");
    assert_eq!(goober.no_token().0, "chatgpt_signed_out");
    goober.stub.script(|it| it.hold_token = false);
    assert_eq!(request.get().expect_err("no token").0, "chatgpt_signed_out");
    // The tokens that came too late are given back. The old one is spent.
    is_confirmed(&leaving.get().expect("an answer"));
    let late = format!("{TOKEN}-r1");
    assert_eq!(goober.stub.revocations(), [late]);
    assert_eq!(goober.stub.renewals(), [TOKEN]);
    assert!(goober.stub.good().is_empty());
    // They were never in the Keychain.
    assert_eq!(
        goober.log(),
        [&format!("has {TOKEN}"), "ended unfinished", "deleted"]
    );
    assert_eq!(goober.state()["signed_out"]["revocation"], "confirmed");
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_during_a_refresh_whose_answer_is_lost() {
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| {
        it.hold_token = true;
        it.hang_up = true;
    });
    let _request = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    let leaving = goober.later("chatgpt.sign_out", json!({}));
    goober.wait_for_phase("signed_out");
    goober.stub.script(|it| it.hold_token = false);
    // OpenAI may have a new token on its list, and nobody here knows it.
    is_unconfirmed(&leaving.get().expect("an answer"));
    assert!(goober.stub.revocations().is_empty());
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_before_the_token_is_sent() {
    let mut goober = Goober::signed_in(0);
    goober.tell_keychain(json!({"hold": "before"}));
    let request = goober.later("test.access", json!({}));
    goober.wait_for_held_write();
    let leaving = goober.later("chatgpt.sign_out", json!({}));
    goober.wait_for_phase("signed_out");
    goober.tell_keychain(json!({"hold": "not"}));
    assert_eq!(request.get().expect_err("no token").0, "chatgpt_signed_out");
    is_confirmed(&leaving.get().expect("an answer"));
    // It was not traded any more, only given back.
    assert!(goober.stub.renewals().is_empty());
    assert_eq!(goober.stub.revocations(), [TOKEN]);
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_while_new_tokens_are_written() {
    for hold in ["before", "after"] {
        let mut goober = Goober::signed_in(0);
        goober.stub.script(|it| it.hold_token = true);
        let request = goober.later("test.access", json!({}));
        goober.wait_for_renewals(1);
        goober.tell_keychain(json!({ "hold": hold }));
        goober.stub.script(|it| it.hold_token = false);
        let access = request.get().expect("a token");
        goober.wait_for_held_write();
        let leaving = goober.later("chatgpt.sign_out", json!({}));
        goober.wait_for_phase("signed_out");
        // Whoever uses the new token already has to stop.
        wait_for("the request to stop", || {
            let stopped = goober.call("test.stopped", json!({"id": access["id"]}));
            (stopped == true).then_some(())
        });
        goober.tell_keychain(json!({"hold": "not"}));
        is_confirmed(&leaving.get().expect("an answer"));
        assert_eq!(goober.stub.revocations(), [format!("{TOKEN}-r1")]);
        assert_eq!(goober.log().last().expect("a step"), "deleted");
        nobody_is_signed_in(goober);
    }
}

#[test]
fn chatgpt_sign_out_wins_during_the_exchange() {
    let mut goober = Goober::start(Script::default());
    in_the_exchange(&mut goober);
    let leaving = goober.later("chatgpt.sign_out", json!({}));
    let state = goober.wait_for_phase("signed_out");
    assert_eq!(state["error"], "chatgpt_cancelled");
    goober.stub.script(|it| it.hold_token = false);
    is_confirmed(&leaving.get().expect("an answer"));
    assert_eq!(goober.stub.revocations(), [TOKEN]);
    assert!(goober.log().is_empty(), "{:?}", goober.log());
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_cancel_during_the_exchange() {
    let mut goober = Goober::start(Script::default());
    in_the_exchange(&mut goober);
    // Cancel does not wait for OpenAI.
    let cancelled = goober.call("chatgpt.sign_in_cancel", json!({}));
    assert_eq!(cancelled["cancelled"], true);
    let state = goober.state();
    assert_eq!(state["phase"], "signed_out");
    assert_eq!(state["error"], "chatgpt_cancelled");
    goober.stub.script(|it| it.hold_token = false);
    wait_for_revocations(&goober, &[TOKEN]);
    assert!(goober.log().is_empty(), "{:?}", goober.log());
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_over_an_open_window() {
    let mut goober = Goober::start(Script::default());
    let address = goober.begin();
    assert!(is_open(port(&address)));
    let signed_out = sign_out(&mut goober);
    assert_eq!(signed_out["revocation"], "nobody");
    assert_eq!(signed_out["text"], ChatGptWords::NOBODY);
    assert!(!is_open(port(&address)));
    let callback = goober.stub.approve(&address).expect("a valid address");
    assert!(callback.send().is_err());
    assert_eq!(goober.stub.token_requests(), 0);

    // Somebody who is signed in signs in again and then signs out: both end.
    goober.sign_in();
    let address = goober.begin();
    is_confirmed(&sign_out(&mut goober));
    assert!(!is_open(port(&address)));
    assert_eq!(goober.stub.revocations(), [TOKEN]);
    // The Mac keeps its own number.
    assert_eq!(goober.tell_keychain(json!({}))["host_id"], true);
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_while_an_account_is_written() {
    for method in ["chatgpt.sign_out", "chatgpt.sign_in_cancel"] {
        for hold in ["before", "after"] {
            let mut goober = Goober::start(Script::default());
            goober.tell_keychain(json!({ "hold": hold }));
            let address = goober.begin();
            goober.approve(&address);
            goober.wait_for_held_write();
            let ending = goober.later(method, json!({}));
            match method {
                "chatgpt.sign_out" => wait_for("the sign-out", || {
                    goober.engine.log().contains("signing out").then_some(())
                }),
                _ => wait_for_cancel(&goober, 1),
            }
            // A second click waits as well.
            let second = goober.later("chatgpt.sign_in_cancel", json!({}));
            let clicks = if method == "chatgpt.sign_out" { 1 } else { 2 };
            wait_for_cancel(&goober, clicks);
            goober.tell_keychain(json!({"hold": "not"}));
            assert_eq!(second.get().expect("an answer")["cancelled"], true);
            // When it answers, nothing is left.
            assert_eq!(goober.entry(), None, "{method} {hold}");
            let ended = ending.get().expect("an answer");
            match method {
                "chatgpt.sign_out" => is_confirmed(&ended),
                _ => assert_eq!(ended["cancelled"], true),
            }
            wait_for_revocations(&goober, &[TOKEN]);
            assert_eq!(goober.state()["error"], "chatgpt_cancelled");
            assert_eq!(goober.log(), [&format!("has {TOKEN}"), "deleted"]);
            nobody_is_signed_in(goober);
        }
    }
}

#[test]
fn chatgpt_sign_out_wins_when_everything_happens_at_once() {
    // A renewal and a second sign-in are at OpenAI, and then Cancel and two
    // sign-outs come from different places.
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let request = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    goober
        .stub
        .script(|it| it.refresh_token = "another".to_owned());
    in_the_exchange(&mut goober);
    let leaving = [
        goober.later("chatgpt.sign_out", json!({})),
        goober.later("chatgpt.sign_in_cancel", json!({})),
        goober.later("chatgpt.sign_out", json!({})),
    ];
    goober.wait_for_phase("signed_out");
    goober.stub.script(|it| it.hold_token = false);
    assert_eq!(request.get().expect_err("no token").0, "chatgpt_signed_out");
    for one in leaving {
        one.get().expect("an answer");
    }
    // Both sets came, and both were given back.
    wait_for("both revocations", || {
        let mut gone = goober.stub.revocations();
        gone.sort();
        gone.dedup();
        (gone == ["another".to_owned(), format!("{TOKEN}-r1")]).then_some(())
    });
    assert!(goober.stub.good().is_empty());
    assert_eq!(goober.log().last().expect("a step"), "deleted");
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_sign_out_wins_in_any_order() {
    // The same without holding anything back, so that the order is another one
    // each time.
    let mut goober = Goober::start(Script::default());
    for round in 0..15 {
        goober.stub.script(|it| {
            it.refresh_token = format!("round-{round}");
            it.expires_in = 0;
        });
        goober.sign_in();
        let address = goober.begin();
        let many = goober.later("test.access_many", json!({"n": 3}));
        if round % 3 == 0 {
            goober.approve(&address);
        }
        let cancel = goober.later("chatgpt.sign_in_cancel", json!({}));
        if round % 2 == 0 {
            many.get().expect("answers");
        }
        let leaving = goober.later("chatgpt.sign_out", json!({}));
        cancel.get().expect("an answer");
        let left = leaving.get().expect("an answer");
        assert_eq!(left["cleared"], true, "{left}");
        let state = goober.state();
        assert_eq!(state["phase"], "signed_out", "round {round}: {state}");
        assert_eq!(goober.entry(), None, "round {round}");
        each_was_sent_once(&goober.stub);
    }
    nobody_is_signed_in(goober);
}

#[test]
fn cancel_leaves_the_account_that_was_there_before() {
    // The user is signed in, and a renewal is on its way while they cancel a
    // second sign-in. That ends the second sign-in and nothing else.
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_token = true);
    let request = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    let cancelled = goober.call("chatgpt.sign_in_cancel", json!({}));
    assert_eq!(cancelled["cancelled"], false);
    goober.begin();
    let cancelled = goober.call("chatgpt.sign_in_cancel", json!({}));
    assert_eq!(cancelled["cancelled"], true);
    goober.stub.script(|it| it.hold_token = false);
    let token = request.get().expect("a token");
    assert_eq!(token["token"], "stub-access-token-r1");
    assert_eq!(goober.state()["phase"], "signed_in");
    assert!(goober.stub.revocations().is_empty());

    // Cancelled while its account is written: the first one is written back.
    // What came for the second one is only dropped, because it belongs to the
    // same client as the one that is in use.
    goober
        .stub
        .script(|it| it.refresh_token = "another".to_owned());
    wait_for("the renewed tokens in the Keychain", || {
        let last = goober.log().pop();
        (last == Some(format!("has {TOKEN}-r1"))).then_some(())
    });
    goober.tell_keychain(json!({"hold": "after"}));
    let address = goober.begin();
    goober.approve(&address);
    goober.wait_for_held_write();
    assert_eq!(
        goober.entry().expect("an entry")["refresh_token"],
        "another"
    );
    let ending = goober.later("chatgpt.sign_in_cancel", json!({}));
    wait_for_cancel(&goober, 2);
    goober.tell_keychain(json!({"hold": "not"}));
    ending.get().expect("an answer");
    let kept = format!("{TOKEN}-r1");
    assert_eq!(
        goober.entry().expect("an entry")["refresh_token"],
        kept.as_str()
    );
    assert_eq!(goober.token(), "stub-access-token-r1");
    assert!(goober.stub.revocations().is_empty());
}

#[test]
fn a_refresh_does_not_undo_a_new_sign_in() {
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hold_renewal = true);
    let request = goober.later("test.access", json!({}));
    goober.wait_for_renewals(1);
    // The user signs in again before OpenAI has answered to the renewal.
    goober.stub.script(|it| {
        it.refresh_token = "another".to_owned();
        it.access_token = "another-access-token".to_owned();
    });
    goober.sign_in();
    assert_eq!(goober.token(), "another-access-token");
    // And then it comes. Whoever waited for it gets the token there is now.
    goober.stub.script(|it| it.hold_renewal = false);
    let token = request.get().expect("a token");
    assert_eq!(token["token"], "another-access-token");
    wait_for("the end of the late tokens", || {
        let log = goober.engine.log();
        log.contains("chatgpt tokens dropped").then_some(())
    });
    assert!(goober.stub.revocations().is_empty());
    assert_eq!(goober.token(), "another-access-token");
    assert_eq!(
        goober.entry().expect("an entry")["refresh_token"],
        "another"
    );
    let mut goober = goober.killed();
    assert_eq!(goober.token(), "another-access-token");
}

#[test]
fn chatgpt_sign_out_wins_and_stops_what_runs() {
    let mut goober = Goober::signed_in(3600);
    let first = goober.access().expect("a token");
    let id = json!({"id": first["id"]});
    // A renewal and a Cancel are no reason to stop.
    let second = goober.ask("test.refused", id.clone()).expect("a token");
    goober.begin();
    goober.call("chatgpt.sign_in_cancel", json!({}));
    assert_eq!(goober.call("test.stopped", id.clone()), false);

    sign_out(&mut goober);
    for access in [&first, &second] {
        let id = json!({"id": access["id"]});
        wait_for("the request to stop", || {
            (goober.call("test.stopped", id.clone()) == true).then_some(())
        });
        // And when OpenAI refuses its token now, it gets no other one.
        let refused = goober.ask("test.refused", id);
        assert_eq!(refused.expect_err("no token").0, "chatgpt_signed_out");
    }
    // Not even after somebody signs in again: that is not its sign-in.
    goober
        .stub
        .script(|it| it.refresh_token = "another".to_owned());
    goober.sign_in();
    let refused = goober.ask("test.refused", id);
    assert_eq!(refused.expect_err("no token").0, "chatgpt_signed_out");
    assert_eq!(goober.token(), "stub-access-token");
}

#[test]
fn chatgpt_signed_out_paths_sign_out() {
    let mut goober = Goober::signed_in(3600);
    goober.stub.script(|it| it.hold_revoke = true);
    let leaving = goober.later("chatgpt.sign_out", json!({}));
    wait_for_revocations(&goober, &[TOKEN]);
    // When OpenAI hears of it, the Keychain is empty already. So a Goober that
    // stops in the middle is signed out too.
    assert_eq!(goober.entry(), None);
    goober.stub.script(|it| it.hold_revoke = false);
    is_confirmed(&leaving.get().expect("an answer"));
    is_confirmed(&goober.state()["signed_out"]);
    // The next sign-in is a first one.
    goober.stub.script(|it| {
        it.issued_client = "oaiapp_stub0002".to_owned();
        it.refresh_token = "another".to_owned();
    });
    goober.sign_in();
    assert_eq!(goober.state()["signed_out"], Value::Null);
    let entry = goober.entry().expect("an entry");
    assert_eq!(entry["client_id"], "oaiapp_stub0002");

    goober.stub.script(|it| it.hold_revoke = true);
    let _lost = goober.later("chatgpt.sign_out", json!({}));
    wait_for_revocations(&goober, &[TOKEN, "another"]);
    let goober = goober.killed();
    goober.stub.script(|it| it.hold_revoke = false);
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_signed_out_paths_not_confirmed() {
    // OpenAI says no, or says nothing that helps.
    for (status, body, tries) in [
        (400, "{}".to_owned(), 1),
        (401, json!({"error": "invalid_client"}).to_string(), 1),
        (503, "<html>".to_owned(), 3),
    ] {
        let mut goober = Goober::signed_in(3600);
        goober
            .stub
            .script(|it| it.revoke_answer = Some((status, body)));
        is_unconfirmed(&sign_out(&mut goober));
        is_unconfirmed(&goober.state()["signed_out"]);
        assert_eq!(goober.stub.revocations().len(), tries, "{status}");
        nobody_is_signed_in(goober);
    }

    // OpenAI can't be reached.
    let mut goober = Goober::signed_in(3600);
    let nobody = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let port = nobody.local_addr().expect("an address").port();
    drop(nobody);
    goober.use_port(port, Patience::default());
    is_unconfirmed(&sign_out(&mut goober));
    assert!(goober.stub.revocations().is_empty());
    goober.use_stub(Patience::default());
    nobody_is_signed_in(goober);

    // It takes its time. The user gets an answer before, and the state has what
    // came of it.
    let mut goober = Goober::signed_in(3600);
    goober.use_stub(Patience {
        wait_ms: Some(200),
        ..Patience::default()
    });
    goober.stub.script(|it| it.hold_revoke = true);
    assert_eq!(sign_out(&mut goober)["revocation"], "unconfirmed");
    assert_eq!(goober.state()["signed_out"], Value::Null);
    goober.stub.script(|it| it.hold_revoke = false);
    let signed_out = wait_for("the answer", || {
        Some(goober.state()["signed_out"].take()).filter(|it| !it.is_null())
    });
    is_confirmed(&signed_out);
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_signed_out_paths_after_the_end() {
    // OpenAI has ended the sign-in before. Whether it still has something of it
    // is not known, so Goober does not say that it is gone.
    let mut goober = Goober::signed_in(0);
    goober.stub.script(|it| it.hang_up = true);
    goober.no_token();
    goober.stub.script(|it| it.hang_up = false);
    assert!(goober.entry().is_some());
    is_unconfirmed(&sign_out(&mut goober));
    assert!(goober.stub.revocations().is_empty());
    // Nobody is there, and nobody is asked.
    let nobody = json!({
        "revocation": "nobody",
        "cleared": true,
        "text": ChatGptWords::NOBODY,
    });
    assert_eq!(sign_out(&mut goober), nobody);
    let mut goober = nobody_is_signed_in(goober);
    assert_eq!(sign_out(&mut goober), nobody);
    assert!(goober.stub.revocations().is_empty());
}

#[test]
fn chatgpt_signed_out_paths_right_after_a_start() {
    // Nobody has asked for the account yet when the user signs out.
    let goober = Goober::signed_in(3600);
    let mut goober = goober.killed();
    is_confirmed(&sign_out(&mut goober));
    assert_eq!(goober.stub.revocations(), [TOKEN]);
    nobody_is_signed_in(goober);

    // The Keychain does not let Goober read it, and lets it delete it.
    let goober = Goober::signed_in(3600);
    let mut goober = goober.killed();
    goober.tell_keychain(json!({"refuse_get": true}));
    let state = goober.ask("chatgpt.sign_in_state", json!({}));
    assert_eq!(state.expect_err("no state").0, "chatgpt_keychain");
    let access = goober.no_token();
    let expected = ("chatgpt_keychain", ChatGptWords::KEYCHAIN);
    assert_eq!((access.0.as_str(), access.1.as_str()), expected);
    is_unconfirmed(&sign_out(&mut goober));
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_signed_out_paths_keychain_keeps_it() {
    let mut goober = Goober::signed_in(3600);
    goober.tell_keychain(json!({"refuse_delete": true}));
    let signed_out = sign_out(&mut goober);
    assert_eq!(signed_out["revocation"], "confirmed");
    assert_eq!(signed_out["cleared"], false);
    let text = format!("{} {}", ChatGptWords::REVOKED, ChatGptWords::NOT_CLEARED);
    assert_eq!(signed_out["text"], text);
    assert_eq!(goober.state()["signed_out"], signed_out);
    // It is over here all the same.
    assert_eq!(goober.state()["phase"], "signed_out");
    assert_eq!(goober.no_token().0, "chatgpt_signed_out");
    // Once more, as the sentence says.
    goober.tell_keychain(json!({"refuse_delete": false}));
    let signed_out = sign_out(&mut goober);
    assert_eq!(signed_out["cleared"], true, "{signed_out}");
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_signed_out_paths_keychain_keeps_what_was_cancelled() {
    let mut goober = Goober::start(Script::default());
    goober.tell_keychain(json!({"hold": "after", "refuse_delete": true}));
    let address = goober.begin();
    goober.approve(&address);
    goober.wait_for_held_write();
    let ending = goober.later("chatgpt.sign_in_cancel", json!({}));
    wait_for_cancel(&goober, 1);
    goober.tell_keychain(json!({"hold": "not"}));
    assert_eq!(ending.get().expect("an answer")["cancelled"], true);
    // Goober does not use it, and says that it is still there.
    let state = goober.state();
    assert_eq!(state["phase"], "signed_out");
    assert_eq!(state["notice"], ChatGptWords::NOT_CLEARED);
    assert_eq!(goober.no_token().0, "chatgpt_signed_out");
    assert!(goober.entry().is_some());
    wait_for_revocations(&goober, &[TOKEN]);
    goober.tell_keychain(json!({"refuse_delete": false}));
    assert_eq!(sign_out(&mut goober)["cleared"], true);
    assert_eq!(goober.state()["notice"], Value::Null);
    nobody_is_signed_in(goober);
}

#[test]
fn a_second_sign_out_has_the_answer_of_the_first() {
    let mut goober = Goober::signed_in(3600);
    goober.stub.script(|it| {
        it.hold_revoke = true;
        it.revoke_answer = Some((400, "{}".to_owned()));
    });
    let first = goober.later("chatgpt.sign_out", json!({}));
    wait_for_revocations(&goober, &[TOKEN]);
    // Two more: one that has nothing to end, and one that ends a sign-in which
    // was opened meanwhile. Neither says that nobody was there.
    let second = goober.later("chatgpt.sign_out", json!({}));
    goober.begin();
    let third = goober.later("chatgpt.sign_out", json!({}));
    goober.wait_for_phase("signed_out");
    goober.stub.script(|it| it.hold_revoke = false);
    for one in [first, second, third] {
        is_unconfirmed(&one.get().expect("an answer"));
    }
    is_unconfirmed(&goober.state()["signed_out"]);
    assert_eq!(goober.stub.revocations(), [TOKEN]);
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_disabled_no_refresh_and_still_signs_out() {
    let mut goober = Goober::signed_in(0);
    goober.call("test.switch", json!({"on": false}));
    is_confirmed(&sign_out(&mut goober));
    assert!(goober.stub.renewals().is_empty());
    assert_eq!(goober.stub.revocations(), [TOKEN]);
    goober.call("test.switch", json!({"on": true}));
    nobody_is_signed_in(goober);
}

#[test]
fn chatgpt_class3_signout() {
    // That it is class 3, for the user only, is for
    // scripts/check-tool-registry.sh to say, which holds every `chatgpt.sign_*`
    // method to that. Here: it is there for the app's connection, and an outside
    // tool's connection is not let in at all.
    let described = goober_engine::describe_protocol();
    let mut methods = described["methods"].as_array().expect("methods").iter();
    let method = methods.find(|it| it["name"] == "chatgpt.sign_out");
    assert_eq!(method.expect("the method")["origin"], "app");

    let mut goober = Goober::signed_in(3600);
    let mut client = goober.engine.connect();
    let mut hello = common::hello(&goober.engine.token());
    hello["client_kind"] = json!("mcp");
    client.send(&hello);
    client.send(&json!({"id": 1, "method": "chatgpt.sign_out", "params": {}}));
    let reply = client.receive().expect("a reply");
    assert!(reply["welcome"].is_null(), "{reply}");
    assert!(client.receive().is_none());
    assert_eq!(goober.state()["phase"], "signed_in");
}

// Leaks -----------------------------------------------------------------------

/// Any 16 characters of it, so that a piece is found too.
fn found(haystack: &[u8], needle: &str) -> bool {
    let needle = needle.as_bytes();
    let width = needle.len().min(16);
    needle
        .windows(width)
        .any(|piece| haystack.windows(width).any(|it| it == piece))
}

fn files_under(dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).expect("lists") {
        let path = entry.expect("an entry").path();
        // The Keychain of the test is where they belong.
        if path.is_dir() && !path.ends_with("keychain") {
            files_under(&path, out);
        } else if path.is_file()
            && let Ok(bytes) = fs::read(&path)
        {
            out.push((path.display().to_string(), bytes));
        }
    }
}

#[test]
fn chatgpt_renewed_tokens_only_in_keychain() {
    // Each with random letters of its own, so that no two share a piece.
    let canary = |kind: &str| {
        let mut bytes = [0_u8; 12];
        getrandom::fill(&mut bytes).expect("randomness");
        let random: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("{kind}-{random}")
    };
    let script = |round: u8| Script {
        access_token: canary(&format!("access{round}")),
        refresh_token: canary(&format!("refresh{round}")),
        issued_client: format!("oaiapp_{}", canary("client")),
        expires_in: 0,
        ..Script::default()
    };
    let first = script(1);
    let stub = Stub::start(first.clone());
    let mut goober = Goober::start_in(temp_dir(), stub, Patience::default());
    let mut told = Vec::new();

    // Renewed, not saved, refused with an answer that repeats the request, and
    // signed out.
    goober.sign_in();
    let access = goober.access().expect("a token");
    // A request gets its token before it is saved. If the Keychain refused that
    // already, there would be nothing in it to hold on to.
    let saved = Some(format!("has {}-r1", first.refresh_token));
    wait_for("the renewed tokens in the Keychain", || {
        (goober.log().pop() == saved).then_some(())
    });
    goober.tell_keychain(json!({"refuse_set": true}));
    let again = goober.ask("test.refused", json!({"id": access["id"]}));
    // The Keychain kept the token, so it was not sent.
    told.push(json!(again.expect_err("refused")));
    goober.tell_keychain(json!({"refuse_set": false}));
    goober.stub.script(|it| it.echo_request = true);
    told.push(json!(goober.no_token()));
    told.push(goober.state());
    told.push(sign_out(&mut goober));

    // Signed out with an answer that repeats the token.
    let second = script(2);
    let echo = format!("no such token: {}", second.refresh_token);
    let next = second.clone();
    goober.stub.script(|it| {
        *it = next;
        it.revoke_answer = Some((400, echo));
    });
    goober.sign_in();
    told.push(goober.state());
    told.push(sign_out(&mut goober));
    told.push(goober.state());

    // A program in a terminal, started after all of it, and the engine's argv.
    let out = temp_dir();
    let env_file = out.path().join("env");
    let argv = json!(["sh", "-c", "env >$0; ps -o args= -p $PPID >>$0", env_file]);
    let mut app = App::enter(&goober.engine);
    let id = app.spawn_with(json!({"argv": argv, "cols": 80, "rows": 24}));
    app.wait_for_state(&id, "exited");

    let log = goober.engine.log();
    for line in ["chatgpt renewal ended", "chatgpt tokens revoked"] {
        assert!(log.contains(line), "no {line:?} in the log");
    }
    let mut places = Vec::new();
    let data = goober.engine.data_dir();
    files_under(data.parent().expect("a parent"), &mut places);
    files_under(out.path(), &mut places);
    for name in ["goober.db", "env"] {
        assert!(places.iter().any(|(path, _)| path.ends_with(name)));
    }
    places.push(("the log".to_owned(), log.into_bytes()));
    for answer in told {
        let text = answer.to_string();
        places.push((format!("an answer: {}", text.len()), text.into_bytes()));
    }
    let mut leaks = Vec::new();
    for script in [&first, &second] {
        // The next tokens begin with the ones before, so their pieces are too.
        for (what, secret) in [
            ("access token", &script.access_token),
            ("refresh token", &script.refresh_token),
            ("client id", &script.issued_client),
        ] {
            let places = places.iter().filter(|(_, bytes)| found(bytes, secret));
            leaks.extend(places.map(|(place, _)| format!("{what} in {place}")));
        }
    }
    assert!(leaks.is_empty(), "{leaks:?}");
}
