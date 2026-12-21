//! An engine whose Keychain does what a test tells it to, signed in with a stub
//! of OpenAI's sign-in server on this Mac. Nothing here reaches OpenAI, and no
//! test uses the real Keychain.
#![allow(dead_code)] // Not every test binary uses all of it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{fs, io, thread};

use goober_chatgpt_auth::stub::{Script, Stub};
use goober_chatgpt_auth::{ACCOUNT, HOST_ID};
use goober_engine::chatgpt_tokens::{Access, ChatGptTokens, NoAccess};
use goober_engine::{AppOrigin, Context, Registry, run_with, settings};
use goober_protocol::message::{Empty, ErrorBody};
use goober_secrets::{Secret, SecretError, SecretStore};
use goober_store::Actor;
use nix::sys::signal::Signal;
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::common::{Client, Engine, PLAY_THE_ENGINE, temp_dir, trash, wait_for};
use crate::terminal;

pub const SWITCH: &str = "providers.chatgpt.enabled";

/// What the stub gives first.
pub const TOKEN: &str = "stub-refresh-token";

/// Where the test Keychain is.
const ENV_KEYCHAIN: &str = "GOOBER_TEST_KEYCHAIN";

// The Keychain ----------------------------------------------------------------

/// Where a write waits until the test lets it go on.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Hold {
    #[default]
    Not,
    /// Nothing is written yet.
    Before,
    /// It is written, and whoever wrote it does not know yet.
    After,
}

#[derive(Default)]
struct Control {
    refuse_set: AtomicBool,
    refuse_delete: AtomicBool,
    refuse_get: AtomicBool,
    hold: Mutex<Hold>,
    waiting: AtomicBool,
    /// What was done to the account's entry, in order.
    log: Mutex<Vec<String>>,
}

/// Keeps secrets in files, so that they are there for the next engine too.
struct TestKeychain {
    dir: PathBuf,
    control: Arc<Control>,
}

impl TestKeychain {
    fn open(dir: PathBuf, control: Arc<Control>) -> Self {
        fs::create_dir_all(&dir).expect("makes the test keychain");
        Self { dir, control }
    }

    fn path(&self, name: &str) -> PathBuf {
        assert!(!name.contains('/'), "{name}");
        self.dir.join(name)
    }

    fn wait(&self, hold: Hold) {
        while *lock(&self.control.hold) == hold {
            self.control.waiting.store(true, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(1));
        }
        self.control.waiting.store(false, Ordering::SeqCst);
    }

    fn note(&self, name: &str, what: impl FnOnce() -> String) {
        if name == ACCOUNT {
            lock(&self.control.log).push(what());
        }
    }
}

/// What macOS says when the user clicks "Deny".
const DENIED: SecretError = SecretError::Denied(-128);

fn refuse(when: &AtomicBool) -> Result<(), SecretError> {
    match when.load(Ordering::SeqCst) {
        true => Err(DENIED),
        false => Ok(()),
    }
}

fn failed(err: &io::Error) -> SecretError {
    SecretError::DataDir(err.kind())
}

impl SecretStore for TestKeychain {
    fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError> {
        if name == ACCOUNT {
            self.wait(Hold::Before);
        }
        refuse(&self.control.refuse_set).inspect_err(|_| {
            self.note(name, || "refused".to_owned());
        })?;
        // In one step, as the Keychain does it.
        let new = self.path("new");
        fs::write(&new, secret.expose()).map_err(|err| failed(&err))?;
        fs::rename(&new, self.path(name)).map_err(|err| failed(&err))?;
        self.note(name, || kind(secret.expose()));
        if name == ACCOUNT {
            self.wait(Hold::After);
        }
        Ok(())
    }

    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        refuse(&self.control.refuse_get)?;
        match fs::read_to_string(self.path(name)) {
            Ok(text) => Ok(Some(Secret::new(text))),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(failed(&err)),
        }
    }

    fn exists(&self, name: &str) -> Result<bool, SecretError> {
        Ok(self.path(name).exists())
    }

    fn delete(&self, name: &str) -> Result<bool, SecretError> {
        refuse(&self.control.refuse_delete)?;
        let existed = self.path(name).exists();
        if existed {
            fs::remove_file(self.path(name)).map_err(|err| failed(&err))?;
            self.note(name, || "deleted".to_owned());
        }
        Ok(existed)
    }
}

/// The entry of an account in a word or two.
fn kind(entry: &str) -> String {
    let entry: Value = serde_json::from_str(entry).expect("JSON");
    match (entry["ended"].as_str(), entry["refresh_token"].as_str()) {
        (Some(over), None) => format!("ended {over}"),
        (None, Some(token)) => format!("has {token}"),
        _ => panic!("an entry of another kind"),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// The engine ------------------------------------------------------------------

/// Not a test. [`Goober::start`] runs this binary again with only this in it.
#[test]
#[ignore = "started by other tests"]
fn engine_process() {
    if std::env::var_os(PLAY_THE_ENGINE).is_none() {
        return;
    }
    let dir = PathBuf::from(std::env::var_os(ENV_KEYCHAIN).expect("a test keychain"));
    let control = Arc::new(Control::default());
    let keychain = TestKeychain::open(dir, Arc::clone(&control));
    let keys = |_: &Path| Ok(Arc::new(keychain) as _);
    let ended = run_with(false, keys, trash, |context, registry| {
        terminal::add_methods(context, registry);
        add_methods(context, registry, control);
    });
    if let Err(err) = &ended {
        eprintln!("{err}");
    }
    std::process::exit(i32::from(ended.is_err()));
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tell {
    refuse_set: Option<bool>,
    refuse_delete: Option<bool>,
    refuse_get: Option<bool>,
    hold: Option<Hold>,
}

#[derive(Deserialize)]
struct Nth {
    id: usize,
}

#[derive(Deserialize)]
struct Many {
    n: usize,
}

#[derive(Deserialize)]
struct On {
    on: bool,
}

/// The tokens that were given out, and whether each has been told to stop.
type Given = Arc<Mutex<Vec<(Arc<Access>, Arc<AtomicBool>)>>>;

fn give(given: &Given, access: Result<Access, NoAccess>) -> Result<Value, ErrorBody> {
    let access = access.map_err(|no| ErrorBody::new(no.code(), no.text()))?;
    // Nothing of the token, however it is printed.
    assert!(!format!("{access:?}").contains(access.token().expose()));
    let (access, stopped) = (Arc::new(access), Arc::new(AtomicBool::new(false)));
    let token = access.token().expose().to_owned();
    let mut all = lock(given);
    all.push((Arc::clone(&access), Arc::clone(&stopped)));
    // The part of a running request that waits for a sign-out.
    tokio::spawn(async move {
        access.signed_out().await;
        stopped.store(true, Ordering::SeqCst);
    });
    Ok(json!({"id": all.len() - 1, "token": token}))
}

fn add_methods(context: &Context, registry: &mut Registry, control: Arc<Control>) {
    let secrets = context.secrets.clone();
    registry.method("test.keychain", move |_: AppOrigin, tell: Tell| {
        let flags = [
            (&control.refuse_set, tell.refuse_set),
            (&control.refuse_delete, tell.refuse_delete),
            (&control.refuse_get, tell.refuse_get),
        ];
        for (flag, value) in flags {
            if let Some(value) = value {
                flag.store(value, Ordering::SeqCst);
            }
        }
        if let Some(hold) = tell.hold {
            *lock(&control.hold) = hold;
        }
        let seen = json!({
            "waiting": control.waiting.load(Ordering::SeqCst),
            "log": *lock(&control.log),
            "host_id": secrets.exists(HOST_ID).expect("answers"),
        });
        async { Ok::<_, ErrorBody>(seen) }
    });

    let given = Given::default();
    let chatgpt = context.chatgpt.clone();
    let (tokens, all): (ChatGptTokens, _) = (chatgpt.clone(), Arc::clone(&given));
    registry.method("test.access", move |_: AppOrigin, _: Empty| {
        let (tokens, all) = (tokens.clone(), Arc::clone(&all));
        async move { give(&all, tokens.access().await) }
    });
    let (tokens, all) = (chatgpt.clone(), Arc::clone(&given));
    registry.method("test.access_many", move |_: AppOrigin, many: Many| {
        let (tokens, all) = (tokens.clone(), Arc::clone(&all));
        async move {
            let ask = |_| {
                let tokens = tokens.clone();
                tokio::spawn(async move { tokens.access().await })
            };
            let asked: Vec<_> = (0..many.n).map(ask).collect();
            let mut answers = Vec::new();
            for one in asked {
                let answer = give(&all, one.await.expect("ran"));
                answers.push(match answer {
                    Ok(answer) => answer["token"].clone(),
                    Err(err) => json!(err.code),
                });
            }
            Ok::<_, ErrorBody>(answers)
        }
    });
    let (tokens, all) = (chatgpt, Arc::clone(&given));
    registry.method("test.refused", move |_: AppOrigin, nth: Nth| {
        let (tokens, all) = (tokens.clone(), Arc::clone(&all));
        async move {
            let access = Arc::clone(&lock(&all)[nth.id].0);
            give(&all, tokens.refused(&access).await)
        }
    });
    registry.method("test.stopped", move |_: AppOrigin, nth: Nth| {
        let stopped = lock(&given)[nth.id].1.load(Ordering::SeqCst);
        async move { Ok::<_, ErrorBody>(stopped) }
    });

    let database = context.database.clone();
    registry.method("test.switch", move |_: AppOrigin, params: On| {
        let database = database.clone();
        async move {
            let on = json!(params.on);
            let set = database.run(move |store| {
                store.write(move |tx| settings::set_own(tx, Actor::User, SWITCH, &on))
            });
            set.await.map(|_| Empty {}).map_err(ErrorBody::from)
        }
    });
}

// The tests' side -------------------------------------------------------------

/// A refusal: its code and its message.
pub type No = (String, String);

/// An engine, a connection to it, and the stub.
pub struct Goober {
    pub engine: Engine,
    pub app: Client,
    pub stub: Stub,
    next_id: u64,
}

/// A request on a connection of its own, whose answer comes later.
pub struct Later {
    app: Client,
    method: String,
}

fn answered(mut answer: Value) -> Result<Value, No> {
    if answer["error"].is_null() {
        return Ok(answer["result"].take());
    }
    let part = |name: &str| {
        answer["error"][name]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    Err((part("code"), part("message")))
}

impl Later {
    pub fn get(mut self) -> Result<Value, No> {
        let answer = self.app.receive();
        answered(answer.unwrap_or_else(|| panic!("no answer to {}", self.method)))
    }
}

/// How the engine is told about the stub, beside its port.
#[derive(Clone, Copy, Default)]
pub struct Patience {
    /// For a renewal and a revocation.
    pub answer_ms: Option<u64>,
    /// For a sign-out and Cancel.
    pub wait_ms: Option<u64>,
}

impl Goober {
    pub fn start(script: Script) -> Self {
        Self::start_in(temp_dir(), Stub::start(script), Patience::default())
    }

    /// Start one in a directory that another one has left, with the same stub.
    pub fn start_in(dir: TempDir, stub: Stub, patience: Patience) -> Self {
        let keychain = dir.path().join("keychain");
        let engine = terminal::start_as("chatgpt_tokens::engine_process", dir, |command| {
            command
                .env("GOOBER_LOG", "trace")
                .env(ENV_KEYCHAIN, keychain);
        });
        let app = engine.enter();
        let mut goober = Self {
            engine,
            app,
            stub,
            next_id: 1_000,
        };
        goober.use_stub(patience);
        goober
    }

    pub fn use_stub(&mut self, patience: Patience) {
        let port = self.stub.address().port();
        self.use_port(port, patience);
    }

    pub fn use_port(&mut self, port: u16, patience: Patience) {
        let params = json!({
            "port": port,
            "patience_ms": patience.answer_ms,
            // Longer than any test takes, however slow the machine is.
            "wait_ms": patience.wait_ms.unwrap_or(3_600_000),
        });
        self.call("fake_chatgpt.stub", params);
    }

    /// Signed in, with an access token that ends after `expires_in` seconds.
    /// Every later one is good for an hour.
    pub fn signed_in(expires_in: u64) -> Self {
        let mut goober = Self::start(Script {
            expires_in,
            ..Script::default()
        });
        goober.sign_in();
        goober.stub.script(|it| it.expires_in = 3600);
        goober
    }

    pub fn ask(&mut self, method: &str, params: Value) -> Result<Value, No> {
        self.next_id += 1;
        let request = json!({"id": self.next_id, "method": method, "params": params});
        self.app.send(&request);
        let answer = self.app.receive().expect("an answer");
        assert_eq!(answer["id"], self.next_id);
        answered(answer)
    }

    #[track_caller]
    pub fn call(&mut self, method: &str, params: Value) -> Value {
        let answer = self.ask(method, params);
        answer.unwrap_or_else(|(code, message)| panic!("{method}: {code}: {message}"))
    }

    /// Ask on another connection and go on.
    pub fn later(&self, method: &str, params: Value) -> Later {
        let mut app = self.engine.enter();
        app.send(&json!({"id": 1_000_000, "method": method, "params": params}));
        Later {
            app,
            method: method.to_owned(),
        }
    }

    pub fn state(&mut self) -> Value {
        self.call("chatgpt.sign_in_state", json!({}))
    }

    #[track_caller]
    pub fn wait_for_phase(&mut self, phase: &str) -> Value {
        wait_for(phase, || {
            let state = self.state();
            (state["phase"] == phase).then_some(state)
        })
    }

    /// Open a sign-in. The address for the browser.
    pub fn begin(&mut self) -> String {
        let notice = self.call("chatgpt.sign_in_notice", json!({}));
        let ticket = json!({"ticket": notice["ticket"]});
        let started = self.call("chatgpt.sign_in_start", ticket);
        started["address"].as_str().expect("an address").to_owned()
    }

    /// Say yes in the browser. The engine then trades the code.
    pub fn approve(&mut self, address: &str) {
        let callback = self.stub.approve(address).expect("a valid address");
        callback.send().expect("answered");
    }

    pub fn sign_in(&mut self) {
        let address = self.begin();
        self.approve(&address);
        self.wait_for_phase("signed_in");
    }

    pub fn access(&mut self) -> Result<Value, No> {
        self.ask("test.access", json!({}))
    }

    /// The access token that a request would get.
    #[track_caller]
    pub fn token(&mut self) -> String {
        let access = self.access().expect("a token");
        access["token"].as_str().expect("a text").to_owned()
    }

    /// The code of the refusal that a request would get.
    #[track_caller]
    pub fn no_token(&mut self) -> No {
        self.access().expect_err("no token")
    }

    pub fn tell_keychain(&mut self, tell: Value) -> Value {
        self.call("test.keychain", tell)
    }

    /// What was done to the account's entry, in order.
    pub fn log(&mut self) -> Vec<String> {
        let log = self.tell_keychain(json!({}))["log"].take();
        serde_json::from_value(log).expect("texts")
    }

    pub fn wait_for_held_write(&mut self) {
        wait_for("a write to the Keychain", || {
            let seen = self.tell_keychain(json!({}));
            (seen["waiting"] == true).then_some(())
        });
    }

    /// The account's entry, as it is on disk now.
    pub fn entry(&self) -> Option<Value> {
        let dir = self.engine.data_dir();
        entry_in(dir.parent().expect("a parent"))
    }

    /// Wait until so many renewals have reached the stub.
    pub fn wait_for_renewals(&self, count: usize) {
        wait_for("a renewal", || {
            (self.stub.renewals().len() == count).then_some(())
        });
    }

    /// End the engine at once, and start another one in its place.
    pub fn killed(self) -> Self {
        self.engine.signal(Signal::SIGKILL);
        self.next_engine()
    }

    pub fn stopped(self) -> Self {
        self.engine.signal(Signal::SIGTERM);
        self.next_engine()
    }

    fn next_engine(self) -> Self {
        let (_, dir) = self.engine.wait();
        Self::start_in(dir, self.stub, Patience::default())
    }
}

/// The account's entry of the test Keychain that belongs to this directory.
pub fn entry_in(dir: &Path) -> Option<Value> {
    let text = fs::read_to_string(dir.join("keychain").join(ACCOUNT)).ok()?;
    Some(serde_json::from_str(&text).expect("JSON"))
}

/// Fails when a refresh token was sent to be renewed twice.
#[track_caller]
pub fn each_was_sent_once(stub: &Stub) {
    let mut sent = stub.renewals();
    let count = sent.len();
    sent.sort();
    sent.dedup();
    assert_eq!(sent.len(), count, "{:?}", stub.renewals());
}
