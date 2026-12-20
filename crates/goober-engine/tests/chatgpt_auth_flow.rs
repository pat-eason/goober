//! Signing in with ChatGPT through the engine, against a stub authorization
//! server on this Mac. Nothing here reaches OpenAI, and no real account is used.

mod common;
mod terminal;

use std::fs;
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;
use std::process::Command;

use common::{Engine, play_the_engine, temp_dir, wait_for};
use goober_chatgpt_auth::testing::{Script, Stub};
use goober_chatgpt_auth::{ACCOUNT, HOST_ID};
use goober_engine::{AppOrigin, Context, Registry};
use goober_protocol::message::{Empty, ErrorBody};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use terminal::App;

/// Not a test. [`start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    play_the_engine(|context, registry| {
        terminal::add_methods(context, registry);
        peek(context, registry);
    });
}

/// What the Keychain of a test engine holds. Only this test binary has it.
fn peek(context: &Context, registry: &mut Registry) {
    let secrets = context.secrets.clone();
    registry.method("test.chatgpt_keychain", move |_: AppOrigin, _: Empty| {
        let read = |name| {
            secrets
                .get(name)
                .ok()
                .flatten()
                .map(|it| it.expose().to_owned())
        };
        let seen = json!({"host_id": read(HOST_ID), "account": read(ACCOUNT)});
        async { Ok::<_, ErrorBody>(seen) }
    });
}

fn start() -> Engine {
    terminal::start_as("engine_process", temp_dir(), |command| {
        command.env("GOOBER_LOG", "trace");
    })
}

fn query(address: &str) -> std::collections::BTreeMap<String, String> {
    let (_, query) = address.split_once('?').expect("a query");
    url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

/// Ask for the notice and start with its ticket. The address and the port.
fn begin(app: &mut App) -> (String, u16) {
    let notice = app.call("chatgpt.sign_in_notice", json!({}));
    let started = app.call("chatgpt.sign_in_start", json!({"ticket": notice["ticket"]}));
    let address = started["address"].as_str().expect("an address").to_owned();
    let redirect = &query(&address)["redirect_uri"];
    let port = redirect
        .strip_prefix("http://127.0.0.1:")
        .and_then(|it| it.strip_suffix("/auth/callback"))
        .and_then(|it| it.parse().ok())
        .expect("a port");
    (address, port)
}

fn use_stub(app: &mut App, stub: &Stub, window_ms: Option<u64>) {
    let params = json!({"port": stub.address().port(), "window_ms": window_ms});
    app.call("fake_chatgpt.stub", params);
}

fn state(app: &mut App) -> Value {
    app.call("chatgpt.sign_in_state", json!({}))
}

fn wait_for_phase(app: &mut App, phase: &str) -> Value {
    wait_for(phase, || {
        let state = state(app);
        (state["phase"] == phase).then_some(state)
    })
}

/// The TCP and UDP sockets of a process, as `lsof` names them.
fn sockets(pid: u32, which: &[&str]) -> Vec<String> {
    let mut command = Command::new("/usr/sbin/lsof");
    command
        .args(["-nP", "-a", "-p", &pid.to_string()])
        .args(which)
        .arg("-Fn");
    let out = command.output().expect("lsof runs");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.lines()
        .filter_map(|line| line.strip_prefix('n'))
        .map(str::to_owned)
        .collect()
}

fn listening(engine: &Engine) -> Vec<String> {
    sockets(engine.pid(), &["-iTCP", "-sTCP:LISTEN"])
}

fn udp(engine: &Engine) -> Vec<String> {
    sockets(engine.pid(), &["-iUDP"])
}

fn is_open(port: u16) -> bool {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok()
}

#[test]
fn chatgpt_flow_engine() {
    let engine = start();
    let mut app = App::enter(&engine);
    let stub = Stub::start(Script::default());
    use_stub(&mut app, &stub, None);
    assert!(listening(&engine).is_empty(), "{:?}", listening(&engine));
    assert_eq!(state(&mut app)["phase"], "signed_out");

    let (address, port) = begin(&mut app);
    // During the window, exactly this one, and no UDP.
    assert_eq!(listening(&engine), [format!("127.0.0.1:{port}")]);
    assert!(udp(&engine).is_empty());
    assert_eq!(state(&mut app)["phase"], "waiting");

    let callback = stub.approve(&address).expect("a valid address");
    assert_eq!(
        callback.send().expect("answered"),
        goober_chatgpt_auth::PAGE
    );
    let signed_in = wait_for_phase(&mut app, "signed_in");
    assert_eq!(signed_in["account"], "Stub Person");
    assert!(signed_in["error"].is_null());
    // After it, none.
    assert!(listening(&engine).is_empty());
    assert!(!is_open(port));

    let keychain = app.call("test.chatgpt_keychain", json!({}));
    let account: Value =
        serde_json::from_str(keychain["account"].as_str().expect("stored")).expect("JSON");
    assert_eq!(account["client_id"], "oaiapp_stub0001");
    assert_eq!(account["access_token"], "stub-access-token");

    // Signing in again uses the issued client and keeps the account.
    let (address, _) = begin(&mut app);
    assert_eq!(query(&address)["client_id"], "oaiapp_stub0001");
    stub.approve(&address)
        .expect("valid")
        .send()
        .expect("answered");
    wait_for("signed in again", || {
        let state = state(&mut app);
        (state["phase"] == "signed_in" && stub.token_requests() == 2).then_some(())
    });
}

#[test]
fn chatgpt_window_closes_only_as_it_should() {
    let engine = start();
    let mut app = App::enter(&engine);
    let stub = Stub::start(Script::default());
    use_stub(&mut app, &stub, None);

    // A second start while one is open gets the same window.
    let (address, port) = begin(&mut app);
    let (again, port_again) = begin(&mut app);
    assert_eq!((address.as_str(), port), (again.as_str(), port_again));
    assert_eq!(listening(&engine).len(), 1);

    // Cancel closes it.
    assert_eq!(
        app.call("chatgpt.sign_in_cancel", json!({}))["cancelled"],
        true
    );
    let ended = wait_for_phase(&mut app, "signed_out");
    assert_eq!(ended["error"], "chatgpt_cancelled");
    assert!(!is_open(port));
    assert!(listening(&engine).is_empty());
    assert_eq!(
        app.call("chatgpt.sign_in_cancel", json!({}))["cancelled"],
        false
    );
    // A callback after the window closed reaches nothing.
    assert!(stub.approve(&address).expect("valid").send().is_err());

    // Five minutes, here shortened, close it.
    use_stub(&mut app, &stub, Some(1_500));
    let (_, port) = begin(&mut app);
    let ended = wait_for_phase(&mut app, "signed_out");
    assert_eq!(ended["error"], "chatgpt_timed_out");
    assert!(!is_open(port));

    // The end of the engine closes it.
    use_stub(&mut app, &stub, Some(600_000));
    let (_, port) = begin(&mut app);
    assert!(is_open(port));
    engine.signal(Signal::SIGTERM);
    let (status, _dir) = engine.wait();
    assert!(status.success(), "{status:?}");
    assert!(!is_open(port));
    assert_eq!(stub.token_requests(), 0);
}

#[test]
fn chatgpt_sign_in_needs_the_notice() {
    let engine = start();
    let mut app = App::enter(&engine);
    let stub = Stub::start(Script::default());
    use_stub(&mut app, &stub, None);
    for params in [
        json!({"ticket": ""}),
        json!({"ticket": "0".repeat(64)}),
        json!({"ticket": "x"}),
    ] {
        assert_eq!(
            app.code("chatgpt.sign_in_start", params),
            "chatgpt_notice_not_shown"
        );
    }
    assert_eq!(app.code("chatgpt.sign_in_start", json!({})), "bad_params");
    assert!(listening(&engine).is_empty());

    // A ticket is good once.
    let notice = app.call("chatgpt.sign_in_notice", json!({}));
    assert_eq!(
        notice["training"],
        goober_protocol::chatgpt_auth::ChatGptNotice::TRAINING
    );
    assert_eq!(
        notice["credits"],
        goober_protocol::chatgpt_auth::ChatGptNotice::CREDITS
    );
    let ticket = json!({"ticket": notice["ticket"]});
    app.call("chatgpt.sign_in_start", ticket.clone());
    app.call("chatgpt.sign_in_cancel", json!({}));
    wait_for_phase(&mut app, "signed_out");
    assert_eq!(
        app.code("chatgpt.sign_in_start", ticket),
        "chatgpt_notice_not_shown"
    );
    // The protocol lists the methods for the app's connection only.
    let methods = goober_engine::describe_protocol()["methods"]
        .as_array()
        .expect("methods")
        .clone();
    for name in [
        "chatgpt.sign_in_cancel",
        "chatgpt.sign_in_notice",
        "chatgpt.sign_in_start",
        "chatgpt.sign_in_state",
    ] {
        let method = methods.iter().find(|it| it["name"] == name).expect(name);
        assert_eq!(method["origin"], "app");
    }
}

#[test]
fn chatgpt_class3_start() {
    let registry = include_str!("../../../tools/registry/U61.toml");
    let entries: Vec<&str> = registry.split("[[entry]]").skip(1).collect();
    assert_eq!(entries.len(), 4);
    for entry in entries {
        assert!(entry.contains("\nclass = 3\n"), "{entry}");
        assert!(entry.contains("\nreason = \"secret\"\n"), "{entry}");
        assert!(
            entry.contains("mcp_look = false, mcp_change = false"),
            "{entry}"
        );
    }
    // An outside tool's connection is not let in at all.
    let engine = start();
    let mut client = engine.connect();
    let mut hello = common::hello(&engine.token());
    hello["client_kind"] = json!("mcp");
    client.send(&hello);
    let reply = client.receive().expect("a reply");
    assert!(reply["welcome"].is_null(), "{reply}");
}

/// Exact texts and any 16 characters of them, so that a piece is found too.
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
        if path.is_dir() {
            files_under(&path, out);
        } else if path.is_file()
            && let Ok(bytes) = fs::read(&path)
        {
            out.push((path.display().to_string(), bytes));
        }
    }
}

#[test]
fn chatgpt_token_only_in_keychain() {
    let engine = start();
    let mut app = App::enter(&engine);
    // Each with random letters of its own, so that no two share a piece.
    let canary = |kind: &str| {
        let mut bytes = [0_u8; 12];
        getrandom::fill(&mut bytes).expect("randomness");
        let random: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("{kind}-{random}")
    };
    let script = Script {
        access_token: canary("access"),
        refresh_token: canary("refresh"),
        issued_client: format!("oaiapp_{}", canary("client")),
        code_prefix: canary("code"),
        name: Some("Canary Name qzxv".to_owned()),
        ..Script::default()
    };
    let stub = Stub::start(script.clone());
    use_stub(&mut app, &stub, None);
    let mut to_the_page = Vec::new();
    to_the_page.push(state(&mut app));

    // One that works, and one whose token endpoint repeats the request.
    let (first, _) = begin(&mut app);
    stub.approve(&first)
        .expect("valid")
        .send()
        .expect("answered");
    to_the_page.push(wait_for_phase(&mut app, "signed_in"));
    stub.script(|it| it.echo_request = true);
    let notice = app.call("chatgpt.sign_in_notice", json!({}));
    to_the_page.push(notice.clone());
    let started = app.call("chatgpt.sign_in_start", json!({"ticket": notice["ticket"]}));
    let second = started["address"].as_str().expect("an address").to_owned();
    stub.approve(&second)
        .expect("valid")
        .send()
        .expect("answered");
    let failed = wait_for("the refused exchange", || {
        let state = state(&mut app);
        (!state["error"].is_null()).then_some(state)
    });
    assert_eq!(failed["error"], "chatgpt_token_refused");
    assert_eq!(failed["provider_code"], "unknown");
    to_the_page.push(failed);
    to_the_page.push(app.call("chatgpt.sign_in_cancel", json!({})));

    // A program in a terminal, started after all of it.
    let out = temp_dir();
    let env_file = out.path().join("env");
    let argv = json!(["sh", "-c", "env >$0; ps -o args= -p $PPID >>$0", env_file]);
    let id = app.spawn_with(json!({"argv": argv, "cols": 80, "rows": 24}));
    app.wait_for_state(&id, "exited");

    let keychain = app.call("test.chatgpt_keychain", json!({}));
    let host_id = keychain["host_id"].as_str().expect("a host id").to_owned();
    let forms = stub.forms();
    let id_tokens = stub.id_tokens();
    let mut secrets = vec![
        ("access token", script.access_token.clone()),
        ("refresh token", script.refresh_token.clone()),
        ("client id", script.issued_client.clone()),
        ("host id", host_id),
        (
            "id token",
            id_tokens[0]
                .rsplit('.')
                .next()
                .expect("a signature")
                .to_owned(),
        ),
    ];
    for (attempt, address) in [first, second].iter().enumerate() {
        let query = query(address);
        secrets.push(("state", query["state"].clone()));
        secrets.push(("nonce", query["nonce"].clone()));
        secrets.push(("code", forms[attempt]["code"].clone()));
        secrets.push(("verifier", forms[attempt]["code_verifier"].clone()));
    }

    // Every method of the sign-in was called here; `workspace_secrets.rs`
    // leaves them to this test.
    let described = goober_engine::describe_protocol();
    let methods = described["methods"].as_array().expect("methods").iter();
    let names = methods.filter_map(|it| it["name"].as_str());
    for name in names.filter(|it| it.starts_with("chatgpt.") || it.starts_with("fake_chatgpt.")) {
        assert!(app.called.contains(name), "{name} was not called");
    }

    // Not in the database, its WAL, the log at trace, or what a terminal got.
    let mut files = Vec::new();
    files_under(engine.data_dir().parent().expect("a parent"), &mut files);
    files_under(out.path(), &mut files);
    assert!(
        files.iter().any(|(name, _)| name.ends_with("goober.db")),
        "{:?}",
        files.iter().map(|it| &it.0).collect::<Vec<_>>()
    );
    assert!(files.iter().any(|(name, _)| name.ends_with("env")));
    let log = engine.log();
    assert!(
        log.contains("chatgpt sign-in ended"),
        "the log is not at trace"
    );
    let mut leaks = Vec::new();
    for (file, bytes) in &files {
        for (what, secret) in &secrets {
            if found(bytes, secret) {
                leaks.push(format!("{what} in {file}"));
            }
        }
        if found(bytes, "Canary Name qzxv") {
            leaks.push(format!("account name in {file}"));
        }
    }
    // Not in anything that a page can be given.
    for answer in &to_the_page {
        let text = answer.to_string();
        for (what, secret) in &secrets {
            if found(text.as_bytes(), secret) {
                leaks.push(format!("{what} in an answer {}", answer["phase"]));
            }
        }
    }
    // The address for the main process has only what the browser needs.
    let address = started["address"].as_str().expect("an address");
    let never = [
        "access token",
        "refresh token",
        "id token",
        "code",
        "verifier",
    ];
    for (what, secret) in secrets.iter().filter(|(what, _)| never.contains(what)) {
        assert!(!found(address.as_bytes(), secret), "{what} in the address");
    }
    assert!(leaks.is_empty(), "{leaks:?}");
}
