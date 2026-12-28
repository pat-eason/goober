//! A thread without a title is known by its first words. They are something that
//! was said in it, so whoever may read titles must not get them. For sessions the
//! same is in `workspace/sessions_tests.rs`.

use std::sync::Arc;

use goober_protocol::search::{PreviewOf, SearchKind, SearchPreview};
use goober_protocol::threads::{ListThreads, RenameThread, Thread};
use goober_protocol::workspace::CreateSession;
use goober_secrets::MemoryStore;
use goober_store::{Actor, Id, Reader};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::{BranchPoint, FirstWords, NewThread, Threads, fork_thread, select};
use crate::database::Database;
use crate::services::Context;
use crate::services::chat::{ChatError, NewMessage, Place, store_message};
use crate::services::search::Search;

const SAID: &str = "gkwtzqxh jbvcpmdf";

fn params<T: DeserializeOwned>(params: Value) -> T {
    serde_json::from_value(params).expect("parameters")
}

fn told<T: Serialize>(answer: T) -> String {
    serde_json::to_string(&answer).expect("json")
}

/// Everything this service says about a thread, as somebody who is not the user
/// asks for it.
async fn all_answers(threads: &Threads, of: &Thread) -> Vec<(&'static str, String)> {
    let who = Actor::Assistant;
    let id = || of.id.clone();
    let list = || params::<ListThreads>(json!({"session_id": of.session_id}));
    let rename: RenameThread = params(json!({"id": of.id, "title": ""}));
    vec![
        ("get", told(threads.thread(id()).await.expect("is there"))),
        (
            "list",
            told(threads.threads(list(), true).await.expect("a list")),
        ),
        (
            "list_open",
            told(threads.threads(list(), false).await.expect("a list")),
        ),
        (
            "rename",
            told(threads.rename(who, rename).await.expect("done")),
        ),
        ("park", told(threads.park(who, id()).await.expect("done"))),
        (
            "reopen",
            told(threads.reopen(who, id()).await.expect("done")),
        ),
    ]
}

/// What a search says about the thread that a result is or is in. What the
/// message itself says is left out.
async fn all_found(search: &Search, thread: &str, message: &str) -> Vec<Option<String>> {
    let mut answers = Vec::new();
    for (kind, id) in [(SearchKind::Thread, thread), (SearchKind::Message, message)] {
        let id = id.to_owned();
        let shown = search.preview(PreviewOf { kind, id }).await.expect("shown");
        let thread = match shown.value {
            SearchPreview::Thread { thread, .. } => Some(thread),
            SearchPreview::Message { thread, .. } => thread,
            other => panic!("{other:?}"),
        };
        answers.push(thread.expect("a thread").first_words);
    }
    answers
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_app_is_told_the_first_words_of_a_thread() {
    let dir = || {
        let mut dir = tempfile::Builder::new();
        dir.prefix("gb-").tempdir_in("/tmp").expect("a directory")
    };
    let dirs: [TempDir; 2] = [dir(), dir()];
    let database = Database::open(&dirs[0].path().join("d")).expect("opens");
    let trash = Arc::new(goober_trash::FolderTrash::new(dirs[0].path().join("trash")));
    let secrets = Arc::new(MemoryStore::new());
    let context = Context::new(database, secrets, trash, dirs[0].path());
    let (workspace, user) = (&context.workspace, Actor::User);
    let agent = params(json!({
        "handle": "ana", "name": "Ana", "provider": "openai", "model": "m",
    }));
    let agent = workspace.create_agent(user, agent).await.expect("an agent");
    let channel = params(json!({"name": "Garden", "agents": [agent.value.agent.id]}));
    let channel = workspace.create_channel(user, channel).await.expect("made");
    let path = dirs[1].path().canonicalize().expect("exists");
    let project = params(json!({
        "channel_id": channel.value.id, "name": "Pond",
        "workspace": {"kind": "folder", "path": path},
    }));
    let project = workspace
        .create_project(None, user, project)
        .await
        .expect("made");
    let new: CreateSession = params(json!({"project_id": project.value.id}));
    let session = workspace.create_session(user, new).await.expect("made");
    let session = Id::parse(&session.value.id).expect("an id");
    let limits = params(json!({"burst_ask": "off", "daily_stop": "off"}));
    context.chat.set_limits(user, limits).await.expect("set");

    let from = Place::main(session.clone());
    let stored = context.database.run(move |store| {
        store.write(move |tx| {
            let new = NewThread {
                from,
                at: BranchPoint::End,
                title: None,
                origin: None,
            };
            let thread = fork_thread(tx, user, new)?;
            let place = Place {
                session,
                thread: Some(thread.clone()),
            };
            let message = NewMessage {
                place,
                kind: "chat",
                text: format!("@ana {SAID}"),
                to: None,
            };
            let message = store_message(tx, user, message)?;
            Ok::<_, ChatError>((thread, message.value.id))
        })
    });
    let (thread, message) = stored.await.expect("stored").value;

    let threads = &context.threads;
    let of = threads.thread(thread.to_string()).await.expect("is there");
    let of = of.value;
    for (method, answer) in all_answers(threads, &of).await {
        assert!(!answer.contains(SAID), "{method}: {answer}");
        assert!(answer.contains(r#""first_words":null"#), "{method}");
    }
    let found = all_found(&context.search, &of.id, &message).await;
    assert_eq!(found, [None, None]);
    let merges = &context.thread_merges;
    let preview = told(merges.preview(of.id.clone()).await.expect("shown"));
    assert!(!preview.contains(SAID), "{preview}");
    let discarded = told(merges.discard(user, of.id.clone()).await.expect("done"));
    assert!(!discarded.contains(SAID), "{discarded}");

    // The same questions with what only an `AppOrigin` gives. So the checks
    // above would have seen it.
    let restored = context.database.run(move |store| {
        store.write(move |tx| {
            crate::services::thread_restore::restore(tx, user, &thread, FirstWords::TOLD)
        })
    });
    let restored = restored.await.expect("restored").value;
    assert_eq!(restored.thread.first_words.as_deref(), Some(SAID));
    let app = Threads {
        first_words: FirstWords::TOLD,
        ..threads.clone()
    };
    for (method, answer) in all_answers(&app, &of).await {
        assert!(answer.contains(SAID), "{method}: {answer}");
    }
    let mut search = context.search.clone();
    search.threads = app;
    let words = Some(SAID.to_owned());
    let found = all_found(&search, &of.id, &message).await;
    assert_eq!(found, [words.clone(), words]);
}

/// The list of threads is read whenever somebody looks at a session. The first
/// message of each is found without a look at the others, however many there are.
#[tokio::test]
async fn the_first_words_are_found_with_the_index() {
    let dir = tempfile::Builder::new();
    let dir = { dir }
        .prefix("gb-")
        .tempdir_in("/tmp")
        .expect("a directory");
    let database = Database::open(&dir.path().join("d")).expect("opens");
    let plan = database.run(|store| {
        store.read(|r: &Reader<'_>| {
            let sql = format!("EXPLAIN QUERY PLAN {}", select(FirstWords::TOLD));
            r.query(&sql, [], |row| row.get::<_, String>(3))
        })
    });
    let plan: Vec<String> = plan.await.expect("a plan");
    let reads: Vec<_> = plan.iter().filter(|it| it.contains(" m ")).collect();
    assert!(reads.len() >= 2, "{plan:?}");
    for read in reads {
        assert!(
            read.contains("message_order (session_id=? AND thread_id=?"),
            "{plan:?}"
        );
    }
}
