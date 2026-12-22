//! Nothing that a user writes, and no name of a file, gets into the log, into an
//! event or into a refusal of the methods about the work area.

mod agents;
mod common;
mod delivery;
mod layout;
mod projws;
mod workspace;

use std::collections::BTreeSet;

use agents::Yard;
use common::is_of_the_work_area;
use goober_engine::describe_protocol;
use layout::{drawer, file_tab, folder_of, new_id, session, split, stack, tab};
use projws::write;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

#[test]
fn work_area_nothing_logged() {
    let mut yard = Yard::with(|command| {
        command.env("GOOBER_LOG", "trace");
    });
    let canary = Canary::new();
    let word = &canary.0;
    let project = yard.project.clone();
    write(&yard.folder.join(word), "one\n");
    let app = &mut yard.scene.app;
    let agent = app.agent("sage");
    let made = json!({"project_id": project, "agents": [agent], "title": word});
    let own = id(&app.value("session.create", made.clone()));
    let next = id(&app.value("session.create", made));
    let folder = folder_of(app, &project);
    let shell = json!({
        "argv": ["/bin/cat"], "project_id": project, "cols": 80, "rows": 24,
    });
    let [terminal, loose] = [(); 2].map(|()| id(&app.value("terminal.spawn", shell.clone())));

    let mut called = BTreeSet::new();
    let mut failures = Vec::new();
    let mut ask = |method: &str, params: Value| {
        called.insert(method.to_owned());
        let answer = app.ask(method, params);
        if answer["error"].is_object() {
            failures.push(answer["error"].to_string());
        }
        answer["result"].clone()
    };

    for terminal in [&terminal, &loose] {
        ask("terminal.rename", json!({"id": terminal, "name": word}));
    }
    ask(
        "terminal.rename",
        json!({"id": terminal, "name": word.repeat(5)}),
    );
    let place = session(&own);
    let first = ask("work_layout.get", json!({ "place": place }));
    let open = |path: &str| json!({"session_id": own, "folder_id": folder, "path": path});
    let file = ask("work_layout.file_ref", open(word));
    assert_eq!(file["path"], json!({ "text": word }), "its caller gets it");
    for path in [
        format!("{word}.gone"),
        format!("../{word}"),
        format!("/{word}"),
        format!(".git/{word}"),
        word.repeat(100),
        format!("{word}/x"),
        format!("{word}\0"),
    ] {
        ask("work_layout.file_ref", open(&path));
    }
    for field in ["session_id", "folder_id", "more"] {
        let mut bad = open(word);
        bad[field] = json!(word);
        ask("work_layout.file_ref", bad);
    }

    let tabs = [
        tab("session", &*own),
        tab("terminal", &*terminal),
        file_tab(&file, false),
    ];
    let set = |layout: Value, drawer: Value, base: &Value| json!({"place": place, "layout": layout, "drawer": drawer, "base_version": base});
    let selected = drawer(json!({"selection": file["ref"]}));
    let good = set(stack(&tabs), selected, &first["version"]);
    let kept = ask("work_layout.set", good.clone());
    assert!(kept["version"].as_i64().expect("a version") > 0);
    ask("work_layout.set", good);
    for field in ["id", "kind", "ref", "flags", "title"] {
        let mut bad = tab("terminal", &*loose);
        bad[field] = json!(word);
        let layout = split(stack(&tabs), stack(&[bad]));
        ask(
            "work_layout.set",
            set(layout, Value::Null, &kept["version"]),
        );
    }
    for field in ["part", "selection", "compare", "folder", "width", "title"] {
        let mut bad = drawer(json!({}));
        bad[field] = json!(word);
        let params = set(kept["layout"].clone(), bad, &kept["version"]);
        ask("work_layout.set", params);
    }
    for method in ["get", "touch"] {
        let method = format!("work_layout.{method}");
        for place in [
            place.clone(),
            json!("home"),
            json!(word),
            json!({ "session": word }),
            json!({ "new": word }),
            json!({ word: word }),
        ] {
            ask(&method, json!({ "place": place }));
        }
    }
    for of in [&project, word] {
        for method in [
            "work_layout.last",
            "work_layout.marks",
            "work_layout.elsewhere",
            "workspace.folders",
        ] {
            ask(method, json!({"project_id": of}));
        }
        let adopt = json!({"project_id": of, "session_id": next});
        ask("work_layout.adopt", adopt);
    }
    let listed = ask("work_layout.elsewhere", json!({"project_id": project}));
    assert_eq!(listed[0]["name"], json!({ "text": word }));
    for (kind, of) in [("terminal", &*loose), ("terminal", word), (word, &*loose)] {
        ask("work_layout.find", json!({"kind": kind, "ref": of}));
        let take = |stack: &Value| {
            json!({
                "kind": kind, "ref": of, "place": place, "stack": stack,
                "base_version": kept["version"],
            })
        };
        ask("work_layout.take", take(&json!(word)));
        ask("work_layout.take", take(&json!(new_id())));
        ask("work_layout.take", take(&kept["layout"]["stack"]["id"]));
    }

    let described = describe_protocol();
    let all = described["methods"].as_array().expect("methods").iter();
    let all = all.map(|it| it["name"].as_str().expect("a name").to_owned());
    let all: BTreeSet<_> = all.filter(|it| is_of_the_work_area(it)).collect();
    assert_eq!(all.len(), 11);
    called.remove("terminal.rename");
    assert_eq!(called, all, "none was forgotten");

    assert!(failures.len() > 35, "{}", failures.len());
    for failure in &failures {
        assert!(!canary.is_in(failure.as_bytes()), "{failure}");
        assert!(!failure.contains("\"internal\""), "{failure}");
    }
    let events = app.query("SELECT kind || entity_id || payload FROM events");
    assert!(events.len() > 10);
    for event in events.iter().flatten() {
        assert!(!canary.is_in(event.as_bytes()), "{event}");
    }
    let log = yard.scene.engine.log();
    assert!(log.contains("work_layout.set"), "{log}");
    assert!(!canary.is_in(log.as_bytes()), "{log}");
}
