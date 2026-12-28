//! A session without a title is known by its first words. They are something
//! that was said in it, so whoever may read titles must not get them.

use std::sync::Arc;

use goober_protocol::search::{PreviewOf, SearchKind, SearchPreview};
use goober_protocol::workspace::{CreateSession, ListSessions, RenameSession};
use goober_secrets::MemoryStore;
use goober_store::{Actor, Id};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::FirstWords;
use crate::database::Database;
use crate::services::Context;
use crate::services::chat::{ChatError, NewMessage, Place, store_message};
use crate::services::search::{Query, Scope, Search};
use crate::services::workspace::Workspace;

const SAID: &str = "gkwtzqxh jbvcpmdf";

fn params<T: DeserializeOwned>(params: Value) -> T {
    serde_json::from_value(params).expect("parameters")
}

fn told<T: Serialize>(answer: T) -> String {
    serde_json::to_string(&answer).expect("json")
}

/// What a search says about the session that its results are in: of the message,
/// as it is found, and beside every kind of result that has sessions with it.
/// What the message itself says is left out.
async fn all_found(search: &Search, session: &str, project: &str) -> Vec<(&'static str, String)> {
    let query = Query {
        text: SAID.to_owned(),
        kinds: SearchKind::ALL.to_vec(),
        scope: Scope::Everything,
        limit: 10,
        near: None,
    };
    let found = search.find(query).await.expect("searches");
    let [group] = found.groups.try_into().expect("one kind");
    let [hit] = group.hits.try_into().expect("one message");
    let mut answers = vec![("find", told(&hit.session_first_words))];
    for (what, kind, id) in [
        ("preview of a session", SearchKind::Session, session),
        ("preview of a message", SearchKind::Message, hit.id.as_str()),
        ("preview of a project", SearchKind::Project, project),
    ] {
        let id = id.to_owned();
        let shown = search.preview(PreviewOf { kind, id }).await.expect("shown");
        let sessions = match shown.value {
            SearchPreview::Session { session, .. } | SearchPreview::Message { session, .. } => {
                vec![session]
            }
            SearchPreview::Project { sessions, .. } => sessions,
            other => panic!("{what}: {other:?}"),
        };
        let [session] = sessions.try_into().expect("one session");
        answers.push((what, told(&session.first_words)));
    }
    answers
}

/// Everything this service says about a session, as somebody who is not the
/// user asks for it.
async fn all_answers(workspace: &Workspace, session: &str) -> Vec<(&'static str, String)> {
    let who = Actor::Assistant;
    let id = || session.to_owned();
    let list = ListSessions::default();
    let rename: RenameSession = params(json!({"id": session, "title": ""}));
    vec![
        (
            "get",
            told(workspace.session(id()).await.expect("is there")),
        ),
        (
            "list",
            told(workspace.sessions(list).await.expect("a list")),
        ),
        (
            "rename",
            told(workspace.rename_session(who, rename).await.expect("done")),
        ),
        (
            "close",
            told(workspace.close_session(who, id()).await.expect("done")),
        ),
        (
            "archive",
            told(workspace.archive_session(who, id()).await.expect("done")),
        ),
        (
            "reopen",
            told(workspace.reopen_session(who, id()).await.expect("done")),
        ),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_app_is_told_how_a_session_began() {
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
    let session = session.value.id;
    let limits = params(json!({"burst_ask": "off", "daily_stop": "off"}));
    context.chat.set_limits(user, limits).await.expect("set");

    let place = Place::main(Id::parse(&session).expect("an id"));
    let message = NewMessage {
        place,
        kind: "chat",
        text: SAID.to_owned(),
        to: None,
    };
    let stored = context.database.run(move |store| {
        store.write(move |tx| {
            store_message(tx, user, message)?;
            Ok::<_, ChatError>(())
        })
    });
    stored.await.expect("stored");

    for (method, answer) in all_answers(workspace, &session).await {
        assert!(!answer.contains(SAID), "{method}: {answer}");
        assert!(answer.contains(r#""first_words":null"#), "{method}");
    }
    // Whoever acts for the user searches with this one.
    let project = project.value.id;
    for (what, answer) in all_found(&context.search, &session, &project).await {
        assert_eq!(answer, "null", "{what}");
    }
    // The same questions with what only an `AppOrigin` gives. So the checks
    // above would have seen it.
    let app = Workspace {
        first_words: FirstWords(true),
        ..workspace.clone()
    };
    for (method, answer) in all_answers(&app, &session).await {
        assert!(answer.contains(SAID), "{method}: {answer}");
    }
    let mut search = context.search.clone();
    search.workspace = app;
    for (what, answer) in all_found(&search, &session, &project).await {
        assert_eq!(answer, told(SAID), "{what}");
    }
}
