//! macOS can ask the user at every read of a key, so the engine reads each one
//! once, however many agents write and however many requests that takes.

mod chat;
mod common;
mod delivery;
mod workspace;

use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

use chat::Talk;
use common::{Engine, play_the_engine_with_keys, temp_dir};
use delivery::Follower;
use goober_engine::{AppOrigin, Registry};
use goober_protocol::message::{Empty, ErrorBody};
use goober_secrets::{MemoryStore, Remembering, Secret, SecretError, SecretStore};
use serde_json::json;
use tempfile::TempDir;

/// The names of the keys that were read, as often as they were.
static READ: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A Keychain that has its keys from an earlier build, and writes down each
/// question that macOS could ask.
struct Keychain(MemoryStore);

impl SecretStore for Keychain {
    fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError> {
        self.0.set(name, secret)
    }

    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
        read.push(name.to_owned());
        self.0.get(name)
    }

    fn exists(&self, name: &str) -> Result<bool, SecretError> {
        self.0.exists(name)
    }

    fn delete(&self, name: &str) -> Result<bool, SecretError> {
        self.0.delete(name)
    }
}

/// Not a test. [`start_in`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    let keys = MemoryStore::new();
    for provider in ["openai", "anthropic"] {
        let key = Secret::new("fake-key".to_owned());
        keys.set(provider, &key).expect("sets");
    }
    // As the engine's program does it with the real one.
    let keys = Remembering::new(Keychain(keys));
    play_the_engine_with_keys(Arc::new(keys), |context, registry| {
        chat::add_methods(context, registry);
        add_methods(registry);
    });
}

fn add_methods(registry: &mut Registry) {
    registry.method("test.keys_read", |_: AppOrigin, _: Empty| async {
        let read = READ.lock().unwrap_or_else(PoisonError::into_inner);
        Ok::<_, ErrorBody>(read.clone())
    });
}

fn start_in(dir: TempDir) -> Engine {
    let command = Command::new(std::env::current_exe().expect("this binary"));
    Engine::played_by("engine_process", dir, command)
}

#[test]
fn a_key_is_read_once_for_all_messages() {
    let engine = start_in(temp_dir());
    let mut app = Follower::enter(&engine);
    let room = app.room(&["ana", "ben", "cleo@anthropic"]);
    app.no_limits();
    drop(app);
    // The next one has not been given a key by anybody. It has to look.
    engine.signal(nix::sys::signal::Signal::SIGKILL);
    let (_, dir) = engine.wait();
    let engine = start_in(dir);
    let mut app = Follower::enter(&engine);
    assert_eq!(app.call("test.keys_read", json!({})), json!([]));
    app.subscribe(0);
    for _ in 0..4 {
        app.talk(&room.session, None, "@ana @ben and?", &["Yes.", "No."]);
    }
    assert_eq!(app.requests("openai").len(), 8);
    assert_eq!(app.call("test.keys_read", json!({})), json!(["openai"]));

    // Each key for itself, and one that the user has replaced is known already.
    let key = json!({"provider": "openai", "key": "another-fake-key"});
    app.run("secrets.set", key);
    app.replies(&["Me too."]);
    app.say(&room.session, "@ana again?");
    app.until("burst.finished");
    app.script("anthropic", json!([{"text": ["And me."]}]));
    app.say(&room.session, "@cleo and you?");
    app.until("burst.finished");
    assert_eq!(
        app.call("test.keys_read", json!({})),
        json!(["openai", "anthropic"])
    );

    // Once it is deleted nobody writes with it any more.
    app.run("secrets.delete", json!({"provider": "openai"}));
    let before = app.requests("openai").len();
    app.say(&room.session, "@ana still there?");
    let waiting = app.until("burst.waiting");
    assert_eq!(waiting["data"]["code"], "no_key");
    assert_eq!(app.requests("openai").len(), before);
}
