//! Renewing and revoking tokens against a stub authorization server on this
//! Mac. Nothing here reaches OpenAI.

use std::net::{Ipv4Addr, TcpListener};
use std::time::Duration;

use goober_chatgpt_auth::stub::{Script, Stub};
use goober_chatgpt_auth::{
    Account, AuthError, Endpoints, NotRenewed, Over, RESOURCE, SCOPES, Window, refresh, revoke,
};
use goober_secrets::{MemoryStore, Secret};

/// Somebody who signed in with the stub.
async fn signed_in(stub: &Stub) -> Account {
    let host = goober_chatgpt_auth::host_id(&MemoryStore::new()).expect("a host id");
    let window = Window::open(stub.endpoints(), &host, None)
        .await
        .expect("open");
    let callback = stub.approve(window.address().expose()).expect("valid");
    let waiting = tokio::spawn(window.wait());
    tokio::task::spawn_blocking(move || callback.send())
        .await
        .expect("ran")
        .expect("answered");
    let arrived = waiting.await.expect("ran");
    arrived.exchange().await.expect("an account")
}

async fn renew(stub: &Stub, account: &mut Account) -> Result<(), NotRenewed> {
    renew_at(&stub.endpoints(), account).await
}

async fn renew_at(endpoints: &Endpoints, account: &mut Account) -> Result<(), NotRenewed> {
    let token = account.take_refresh_token().expect("a refresh token");
    let renewed = refresh(endpoints, &account.client_id, token, account.obtained_at).await?;
    account.renew(renewed);
    Ok(())
}

/// An address on this Mac where nobody listens.
fn nobody() -> Endpoints {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    let address = port.local_addr().expect("an address");
    Endpoints::stub(address)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_renewal_replaces_both_tokens_and_asks_for_nothing_else() {
    let stub = Stub::start(Script::default());
    let mut account = signed_in(&stub).await;
    renew(&stub, &mut account).await.expect("renewed");
    renew(&stub, &mut account).await.expect("renewed again");
    assert_eq!(account.access_token.expose(), "stub-access-token-r2");
    assert_eq!(account.refresh_token.expose(), "stub-refresh-token-r2");
    assert_eq!(account.scope, SCOPES.join(" "));
    assert_eq!(account.expires_at, account.obtained_at + 3600);
    // Each token was sent once, and the last one is left.
    assert_eq!(
        stub.renewals(),
        ["stub-refresh-token", "stub-refresh-token-r1"]
    );
    assert_eq!(stub.good(), ["stub-refresh-token-r2"]);
    let form = &stub.forms()[1];
    let fields: Vec<_> = form.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(
        fields,
        [
            ("client_id", "oaiapp_stub0001"),
            ("grant_type", "refresh_token"),
            ("refresh_token", "stub-refresh-token"),
            ("resource", RESOURCE),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_token_comes_back_only_when_nothing_was_sent() {
    let stub = Stub::start(Script::default());
    let mut account = signed_in(&stub).await;
    match renew_at(&nobody(), &mut account).await {
        Err(NotRenewed::NotSent(token, AuthError::Unreachable)) => {
            assert_eq!(token.expose(), "stub-refresh-token");
        }
        other => panic!("{other:?}"),
    }
}

/// What becomes of a renewal after this change of the script.
async fn after(change: impl FnOnce(&mut Script)) -> (Stub, NotRenewed) {
    let stub = Stub::start(Script::default());
    let mut account = signed_in(&stub).await;
    stub.script(change);
    let not = renew(&stub, &mut account).await.expect_err("not renewed");
    assert!(!account.has_refresh_token());
    assert_eq!(stub.renewals(), ["stub-refresh-token"]);
    (stub, not)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_an_answer_nobody_knows_and_the_token_is_gone() {
    // OpenAI changed the token and the answer was lost.
    let (stub, not) = after(|it| it.hang_up = true).await;
    assert!(
        matches!(not, NotRenewed::Unknown(AuthError::Unanswered)),
        "{not:?}"
    );
    assert_eq!(stub.good(), ["stub-refresh-token-r1"]);
    // It took too long.
    let stub = Stub::start(Script::default());
    let mut account = signed_in(&stub).await;
    stub.script(|it| it.hold_token = true);
    let short = stub.endpoints().with_patience(Duration::from_millis(500));
    let not = renew_at(&short, &mut account).await.expect_err("no answer");
    assert!(
        matches!(not, NotRenewed::Unknown(AuthError::Unanswered)),
        "{not:?}"
    );
    assert!(!account.has_refresh_token());
    // An answer that says nothing about the token.
    let answers = [
        (503, r#"{"error":"server_error"}"#),
        (429, r#"{"error":"rate_limited"}"#),
        (500, "<html>"),
        (200, ""),
        (200, "{}"),
        // The new tokens without a new refresh token.
        (
            200,
            r#"{"access_token":"a","token_type":"Bearer","expires_in":3600}"#,
        ),
    ];
    for (status, body) in answers {
        let (_stub, not) = after(|it| it.token_answer = Some((status, body.to_owned()))).await;
        assert!(
            matches!(not, NotRenewed::Unknown(_)),
            "{status} {body}: {not:?}"
        );
    }
    let (_stub, not) = after(|it| it.token_redirect = true).await;
    assert!(
        matches!(not, NotRenewed::Unknown(AuthError::TokenRedirect)),
        "{not:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refusal_says_why() {
    let stub = Stub::start(Script::default());
    let mut account = signed_in(&stub).await;
    let over = |not: NotRenewed| match not {
        NotRenewed::Refused {
            over, client_gone, ..
        } => (over, client_gone),
        other => panic!("{other:?}"),
    };
    renew(&stub, &mut account).await.expect("renewed");
    // A copy of the first one, as after a backup was restored.
    account.refresh_token = Secret::new("stub-refresh-token".to_owned());
    let not = renew(&stub, &mut account).await.expect_err("refused");
    assert_eq!(over(not), (Over::Reused, false));

    account.refresh_token = Secret::new("stub-refresh-token-r1".to_owned());
    account.client_id = "oaiapp_another".to_owned();
    let not = renew(&stub, &mut account).await.expect_err("refused");
    assert_eq!(over(not), (Over::Disconnected, true));

    // Tokens for something else than what was asked for are not used.
    for scope in ["openid", "openid api.admin"] {
        let (_stub, not) = after(|it| it.renewed_scope = Some(scope.to_owned())).await;
        assert_eq!(over(not), (Over::Disconnected, false), "{scope}");
    }
    // An answer that repeats the request leaves nothing of it in the error.
    let (_stub, not) = after(|it| it.echo_request = true).await;
    assert!(!format!("{not:?}").contains("stub-refresh"), "{not:?}");
    assert_eq!(not.code(), "chatgpt_token_refused");
}

fn token() -> Secret {
    Secret::new("stub-refresh-token".to_owned())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoking_is_confirmed_or_it_is_not() {
    let stub = Stub::start(Script::default());
    let account = signed_in(&stub).await;
    let client = account.client_id.as_str();
    revoke(&stub.endpoints(), client, token())
        .await
        .expect("confirmed");
    assert!(stub.good().is_empty());
    assert_eq!(stub.revocations(), ["stub-refresh-token"]);

    // A server that fails is asked again, and not for ever.
    stub.script(|it| it.revoke_answer = Some((503, String::new())));
    let not = revoke(&stub.endpoints(), client, token()).await;
    assert_eq!(not, Err(AuthError::NotRevoked));
    assert_eq!(stub.revocations().len(), 1 + 3);
    // Nothing but a 200 is a yes, and a no is not asked again.
    for status in [202, 204, 400, 404] {
        let before = stub.revocations().len();
        stub.script(|it| it.revoke_answer = Some((status, String::new())));
        let not = revoke(&stub.endpoints(), client, token()).await;
        assert_eq!(not, Err(AuthError::NotRevoked), "{status}");
        assert_eq!(stub.revocations().len(), before + 1, "{status}");
    }
    let redirected = Some((302, String::new()));
    stub.script(|it| it.revoke_answer = redirected);
    let not = revoke(&stub.endpoints(), client, token()).await;
    assert_eq!(not, Err(AuthError::TokenRedirect));

    let not = revoke(&nobody(), client, token()).await;
    assert_eq!(not, Err(AuthError::Unreachable));
}
