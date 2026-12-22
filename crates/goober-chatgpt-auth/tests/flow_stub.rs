//! Whole sign-ins against a stub authorization server on this Mac. Nothing here
//! reaches OpenAI.

use std::time::Duration;

use goober_chatgpt_auth::stub::{Script, Stub};
use goober_chatgpt_auth::{ACCOUNT, Account, AuthError, Entry, HOST_ID, Known, Window};
use goober_secrets::{MemoryStore, SecretStore};
use serde_json::json;

/// Whose sign-in the store has.
fn known(store: &MemoryStore) -> Option<Known> {
    match goober_chatgpt_auth::entry(store).expect("reads")? {
        Entry::SignedIn(account) => Some(account.known()),
        Entry::Ended(ended) => ended.known(),
    }
}

/// One sign-in to its end, with the stub as browser and server. The account is
/// stored the way the engine stores it: only when everything passed.
async fn sign_in(stub: &Stub, store: &MemoryStore) -> Result<Account, AuthError> {
    let host = goober_chatgpt_auth::host_id(store).expect("a host id");
    let before = known(store);
    let window = Window::open(stub.endpoints(), &host, before).await?;
    let callback = stub
        .approve(window.address().expose())
        .expect("a valid address");
    let waiting = tokio::spawn(window.wait());
    let page = tokio::task::spawn_blocking(move || callback.send())
        .await
        .expect("ran")
        .expect("answered");
    assert_eq!(page, goober_chatgpt_auth::PAGE);
    let arrived = tokio::time::timeout(Duration::from_secs(30), waiting)
        .await
        .expect("closed")
        .expect("ran");
    let account = arrived.exchange().await?;
    store.set(ACCOUNT, &account.entry()).expect("stored");
    Ok(account)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flow_stub_registers_once_and_reuses_the_issued_client() {
    let stub = Stub::start(Script::default());
    let store = MemoryStore::new();
    let account = sign_in(&stub, &store).await.expect("signed in");
    assert_eq!(account.client_id, "oaiapp_stub0001");
    assert_eq!(account.subject, "user-stub-0001");
    assert_eq!(account.label.as_deref(), Some("Stub Person"));
    assert_eq!(account.access_token.expose(), "stub-access-token");
    assert_eq!(account.refresh_token.expose(), "stub-refresh-token");
    let forms = stub.forms();
    assert_eq!(forms.len(), 1);
    // PKCE: the verifier was sent to the token endpoint and fit the challenge
    // (the stub refuses it otherwise), and with the issued client.
    assert_eq!(forms[0]["client_id"], "oaiapp_stub0001");
    assert_eq!(forms[0]["grant_type"], "authorization_code");
    assert_eq!(forms[0]["resource"], "https://api.openai.com/v1");
    assert_eq!(forms[0]["code_verifier"].len(), 43);
    assert!(!forms[0].contains_key("client_secret"));
    assert_eq!(stub.key_requests(), 1);

    // Stored in the store, and nowhere else this crate could put it.
    let stored = known(&store).expect("an account");
    assert_eq!(
        stored,
        Known {
            client_id: "oaiapp_stub0001".to_owned(),
            subject: "user-stub-0001".to_owned(),
            label: Some("Stub Person".to_owned()),
        }
    );
    let host = store.get(HOST_ID).expect("reads").expect("a host id");

    // A second sign-in uses the issued client, sends no name hint (the stub
    // refuses one), and the same host id.
    stub.script(|it| it.issued_client = "oaiapp_never_used".to_owned());
    let again = sign_in(&stub, &store).await.expect("signed in again");
    assert_eq!(again.client_id, "oaiapp_stub0001");
    assert_eq!(stub.forms()[1]["client_id"], "oaiapp_stub0001");
    let host_again = store.get(HOST_ID).expect("reads").expect("a host id");
    assert_eq!(host.expose(), host_again.expose());
}

/// A sign-in whose exchange fails stores nothing, not even the client id.
async fn fails(script: Script) -> AuthError {
    let stub = Stub::start(script);
    let store = MemoryStore::new();
    let err = sign_in(&stub, &store).await.expect_err("refused");
    assert!(
        !store.exists(ACCOUNT).expect("answers"),
        "stored after {err}"
    );
    err
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn flow_stub_checks_the_scope() {
    let missing = Script {
        scope: "openid profile email offline_access".to_owned(),
        ..Script::default()
    };
    assert_eq!(fails(missing).await, AuthError::ScopeMissing);
    let more = Script {
        scope: format!("{} api.admin", goober_chatgpt_auth::SCOPES.join(" ")),
        ..Script::default()
    };
    assert_eq!(
        fails(more).await,
        AuthError::ScopeUnknown("api.admin".to_owned())
    );
    let odd = Script {
        callback_scope: Some("openid <b>".to_owned()),
        ..Script::default()
    };
    assert_eq!(
        fails(odd).await,
        AuthError::ScopeUnknown("unknown".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chatgpt_identity_checked_through_the_flow() {
    let cases = [
        (
            json!({"iss": "https://auth.openai.com.evil.example"}),
            "id_token_issuer",
        ),
        (json!({"aud": "oaiapp_someone_else"}), "id_token_audience"),
        (json!({"nonce": "x"}), "id_token_nonce"),
        (json!({"exp": 1_000_000_000}), "id_token_expired"),
        (json!({"iat": 4_000_000_000_u64}), "id_token_not_yet"),
    ];
    for (claims, code) in cases {
        let err = fails(Script {
            claims,
            ..Script::default()
        })
        .await;
        assert_eq!(err.code(), code);
    }
    let none = fails(Script {
        header: Some(json!({"alg": "none", "kid": "stub-key-1"})),
        ..Script::default()
    })
    .await;
    assert_eq!(none.code(), "id_token_algorithm");
    let foreign = fails(Script {
        keys: Some(goober_chatgpt_auth::stub::Signer::new("stub-key-1").key_set()),
        ..Script::default()
    })
    .await;
    assert_eq!(foreign.code(), "id_token_signature");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chatgpt_unknown_code_from_the_token_endpoint() {
    let plain = fails(Script {
        token_answer: Some((
            400,
            r#"{"error":"invalid_grant","error_description":"x"}"#.to_owned(),
        )),
        ..Script::default()
    })
    .await;
    assert_eq!(plain, AuthError::TokenRefused("invalid_grant".to_owned()));
    // A code that is not plain is not shown, and nothing else of the answer is.
    let odd = fails(Script {
        token_answer: Some((
            400,
            r#"{"error":"<img src=x> code=stub-code-1"}"#.to_owned(),
        )),
        ..Script::default()
    })
    .await;
    assert_eq!(odd, AuthError::TokenRefused("unknown".to_owned()));
    assert!(!odd.to_string().contains("stub-code"));
    let empty = fails(Script {
        token_answer: Some((500, "not json".to_owned())),
        ..Script::default()
    })
    .await;
    assert_eq!(empty, AuthError::TokenRefused("unknown".to_owned()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_redirect_from_the_token_endpoint_is_not_followed() {
    let err = fails(Script {
        token_redirect: true,
        ..Script::default()
    })
    .await;
    assert_eq!(err, AuthError::TokenRedirect);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_account_is_refused_on_a_later_sign_in() {
    let stub = Stub::start(Script::default());
    let store = MemoryStore::new();
    sign_in(&stub, &store).await.expect("signed in");
    stub.script(|it| it.subject = "user-stub-0002".to_owned());
    let err = sign_in(&stub, &store).await.expect_err("refused");
    assert_eq!(err, AuthError::AccountChanged);
    // What was there stays.
    let stored = known(&store).expect("an account");
    assert_eq!(stored.subject, "user-stub-0001");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_first_sign_in_without_an_issued_client_is_refused() {
    let stub = Stub::start(Script::default());
    let store = MemoryStore::new();
    let host = goober_chatgpt_auth::host_id(&store).expect("a host id");
    let window = Window::open(stub.endpoints(), &host, None)
        .await
        .expect("open");
    let mut callback = stub.approve(window.address().expose()).expect("valid");
    // The browser comes back without the client id.
    callback.target = callback
        .target
        .split('&')
        .filter(|it| !it.starts_with("client_id="))
        .collect::<Vec<_>>()
        .join("&");
    let waiting = tokio::spawn(window.wait());
    tokio::task::spawn_blocking(move || callback.send())
        .await
        .expect("ran")
        .expect("answered");
    let arrived = waiting.await.expect("ran");
    assert_eq!(
        arrived.exchange().await.err(),
        Some(AuthError::ClientIdMissing)
    );
    assert_eq!(stub.token_requests(), 0);
}
