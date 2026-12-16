//! Who gets to see a terminal: a stream connection that belongs to the control
//! connection that attached to it, and nobody else.

mod common;
mod terminal;

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use common::{Client, Engine, hello, stream_hello, wait_for};
use goober_protocol::frame::{FrameKind, encode};
use serde_json::{Value, json};
use terminal::{App, MUCH, start};

fn bind(control: &mut Client) -> Value {
    control.call("terminal.bind_stream", json!({}))["binding"].clone()
}

/// What the engine says to a stream connection with this binding.
fn knock(engine: &Engine, binding: &Value) -> (Client, Value) {
    let mut client = engine.connect();
    client.send(&stream_hello(&engine.token(), binding));
    let reply = client.receive().expect("a reply");
    (client, reply)
}

#[track_caller]
fn assert_refused(engine: &Engine, binding: &Value) {
    let (mut client, reply) = knock(engine, binding);
    assert_eq!(reply["error"]["code"], "stream_not_bound", "{binding}");
    assert!(client.frame().is_none(), "the connection stays open");
}

#[test]
fn stream_bound_to_control() {
    let engine = start();

    // Without a control connection, or with something that looks like a
    // binding. The token alone is not enough.
    let mut client = engine.connect();
    let mut plain = hello(&engine.token());
    plain["channel"] = json!("stream");
    client.send(&plain);
    let reply = client.receive().expect("a reply");
    assert_eq!(reply["error"]["code"], "stream_not_bound");
    assert!(client.frame().is_none());
    for wrong in [
        json!(""),
        json!("0".repeat(64)),
        json!(null),
        json!(7),
        json!(engine.token()),
    ] {
        assert_refused(&engine, &wrong);
    }

    // The first app and its terminal.
    let mut first = App::enter(&engine);
    let id = first.spawn(&[
        "sh",
        "-c",
        "stty -echo; while read line; do echo \"<$line>\"; done",
    ]);
    let view = first.attach(&id, MUCH);
    first.input(&id, "one\r");
    first.read_to(view, "<one>");

    // A binding is good for one connection and only once.
    let binding = bind(&mut first.control);
    let (second_stream, reply) = knock(&engine, &binding);
    assert!(reply["welcome"].is_object());
    assert_refused(&engine, &binding);
    drop(second_stream);
    first.stream = engine.enter_stream(&mut first.control);
    let view = first.attach(&id, MUCH);

    // The second app has the token, both connections, and a name for
    // everything. None of it gets it to the first one's terminal.
    let mut second = App::enter(&engine);
    let listed = second.call("terminal.list", json!({}));
    assert_eq!(listed["items"][0]["id"], json!(id));
    for (method, params) in [
        ("attach", json!({"id": id, "view": 1, "credit": MUCH})),
        ("input", json!({"id": id, "data": "exit\r"})),
        ("resize", json!({"id": id, "cols": 10, "rows": 10})),
        ("kill", json!({"id": id})),
        ("close", json!({"id": id})),
    ] {
        let code = second.code(&format!("terminal.{method}"), params);
        assert_eq!(code, "terminal_in_use", "{method}");
    }
    // Nor do numbers of views that are not its own.
    second.grant(view, MUCH);
    second.call("terminal.detach", json!({ "view": view }));

    first.input(&id, "two\r");
    first.read_to(view, "<two>");
    assert!(!first.views[&view].shows("<exit>"));
    let heard = second.stream.frame_within(Duration::from_millis(500));
    assert!(heard.is_none(), "the second app got {heard:?}");

    // Once the first app has left, the second one can go on with it. That is
    // also how an app finds its terminals after it was restarted.
    drop(first);
    let attach = json!({"id": id, "view": 2, "credit": MUCH});
    wait_for("the first app to be gone", || {
        let answer = second.ask("terminal.attach", attach.clone());
        match answer["error"]["code"].as_str() {
            None => Some(()),
            Some(code) => {
                assert_eq!(code, "terminal_in_use");
                None
            }
        }
    });
    second.input(&id, "three\r");
    second.read_to(2, "<three>");
}

#[test]
fn a_binding_ends_with_either_connection() {
    let engine = start();

    // Asked for and not used.
    let mut control = engine.enter();
    let binding = bind(&mut control);
    drop(control);
    // The engine may need a moment to notice. One that gets in meanwhile is
    // thrown out again.
    wait_for("the binding to be worthless", || {
        let (mut client, reply) = knock(&engine, &binding);
        if reply["welcome"].is_object() {
            assert!(client.frame().is_none(), "a stream without its control");
        }
        Some(())
    });
    assert_refused(&engine, &binding);

    // In use when the control connection ends.
    let mut app = App::enter(&engine);
    let id = app.spawn(&["yes"]);
    let view = app.attach(&id, MUCH);
    app.read_to(view, "y\r\ny");
    let App {
        control,
        mut stream,
        ..
    } = app;
    drop(control);
    // What was on its way may still come, and then the end.
    while stream.frame().is_some() {}

    // The other way round. The terminal does not wait for a view that is gone,
    // and the app can open another stream connection.
    let mut app = App::enter(&engine);
    wait_for("the terminal to be free", || {
        let answer = app.ask("terminal.resize", json!({"id": id, "cols": 90, "rows": 24}));
        answer["error"].is_null().then_some(())
    });
    app.attach(&id, 0);
    app.stream = engine.enter_stream(&mut app.control);
    let printed = |app: &mut App| app.look(&id)["output_bytes"].as_u64().expect("a number");
    let before = printed(&mut app);
    wait_for("the terminal to go on", || {
        (printed(&mut app) > before + 8 * 1024 * 1024).then_some(())
    });
    let view = app.attach(&id, 1_000);
    let seen = app.read_until(view, |seen| seen.live().len() >= 1_000);
    assert_eq!(seen.live().len(), 1_000);
}

/// Without a stream connection there is nowhere to send output to.
#[test]
fn a_view_needs_a_stream_connection() {
    let engine = start();
    let mut app = App::enter(&engine);
    let id = app.spawn(&["cat"]);
    app.stream.finish_sending();
    while app.stream.frame().is_some() {}
    let mut view = 0;
    wait_for("the engine to notice", || {
        view += 1;
        let attach = json!({"id": id, "view": view, "credit": 0});
        let answer = app.ask("terminal.attach", attach);
        (answer["error"]["code"] == "no_stream").then_some(())
    });
}

/// Even a word that was overheard is useless to another process.
#[test]
fn a_binding_is_for_the_process_that_asked() {
    let engine = start();
    let mut control = engine.enter();
    let binding = bind(&mut control);
    let wire = stream_hello(&engine.token(), &binding).to_string();
    let wire = encode(FrameKind::Control, &[wire.as_bytes()]).expect("encodes");
    let mut other = Command::new("/usr/bin/nc")
        .arg("-U")
        .arg(engine.run_dir().join("engine.sock"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("starts nc");
    let mut stdin = other.stdin.take().expect("a pipe");
    stdin.write_all(&wire).expect("writes");
    // It ends when the engine hangs up.
    let output = other.wait_with_output().expect("ends").stdout;
    drop(stdin);
    let reply = String::from_utf8_lossy(&output);
    assert!(reply.contains("stream_not_bound"), "{reply}");
    // And it was the one attempt there was.
    assert_refused(&engine, &binding);
}
