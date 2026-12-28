//! What a build is told is for the coding tool and for the app. It is in no list of
//! events, no log and no error.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod workspace;

use std::collections::BTreeSet;

use goober_engine::describe_protocol;
use handoff::{Desk, TOOLS, confirmed, sent, start, with};
use projws::files_with;
use serde_json::{Value, json};
use workspace::{App, Canary, id};

#[test]
fn a_handoff_stays_private() {
    for tool in TOOLS {
        let mut desk = Desk::tracing(tool);
        let all: [Canary; 6] = std::array::from_fn(|_| Canary::new());
        let [brief, title, details, question, answer, other] = &all;
        desk.add_task_with(
            &format!("Do {}", title.0),
            json!({"details": format!("With {}", details.0)}),
        );
        let answers = [answer, other].map(|it| format!("Use {}", it.0));
        let answers = answers.each_ref().map(String::as_str);
        let decision = desk.ask(&format!("Why {}?", question.0), &answers);
        desk.choose(&decision, 1);
        let confirmation = desk.confirm_tasks();
        let brief_text = format!("Build {}", brief.0);
        let params = with(
            desk.params(&brief_text),
            json!({"tasks": confirmed(&confirmation)}),
        );

        // Everything that can be refused while it holds all of it.
        let mut failures = Vec::new();
        let mut called = BTreeSet::new();
        let mut fails = |desk: &mut Desk, method: &str, params: Value| {
            called.insert(method.to_owned());
            let answer = desk.app().ask(method, params);
            assert!(!answer["error"].is_null(), "{answer}");
            failures.push(answer["error"].to_string());
        };
        let long = format!("{brief_text} {}", "a ".repeat(40 * 1024));
        let source = json!({"kind": "text", "text": long});
        for wrong in [
            json!({ "brief_source": source }),
            json!({"brief_source": {"kind": "document", "text": brief_text}}),
            json!({"brief_source": {"kind": "text", "text": brief_text, "more": brief_text}}),
            json!({ "brief_source": brief_text }),
            json!({ "tool": brief_text }),
            json!({ "repository_id": brief_text }),
            json!({ "thread_id": brief_text }),
            json!({ "session_id": brief_text }),
            json!({"tasks": {"kind": "confirmed", "confirmation_id": brief_text}}),
            json!({"tasks": {"kind": brief_text}}),
            json!({"tasks": {"kind": "without_open", "task_ids": [brief_text]}}),
        ] {
            fails(&mut desk, "handoff.preview", with(params.clone(), wrong));
        }
        let shown = desk.preview_with(params.clone());
        for wrong in [
            json!({ "preview_id": brief_text }),
            json!({ "brief": brief_text }),
            json!({ "send_to": [brief_text] }),
        ] {
            fails(&mut desk, "handoff.confirm", with(start(&shown), wrong));
        }
        fails(&mut desk, "handoff.sends", json!({ "id": brief_text }));
        let here = json!({"session_id": desk.session});
        for (method, wrong) in [
            ("handoff.draft_price", json!({ "session_id": brief_text })),
            ("handoff.draft_price", json!({ "thread_id": brief_text })),
            ("handoff.draft", json!({ "agent_id": brief_text })),
            ("handoff.draft", json!({ "shown_micro_usd": brief_text })),
            ("handoff.draft", json!({ "brief": brief_text })),
            ("handoff.draft_stop", json!({ "draft_id": [brief_text] })),
        ] {
            fails(&mut desk, method, with(here.clone(), wrong));
        }
        let described = describe_protocol();
        let all_of_it = described["methods"].as_array().expect("methods").iter();
        let all_of_it = all_of_it.filter_map(|it| it["name"].as_str().map(str::to_owned));
        let all_of_it: BTreeSet<_> = all_of_it.filter(|it| it.starts_with("handoff.")).collect();
        assert_eq!(called, all_of_it, "none was forgotten");
        for failure in &failures {
            for canary in &all {
                assert!(!canary.is_in(failure.as_bytes()), "{failure}");
            }
        }

        let (begun, mut at_work) = desk.begin(&shown);
        let whole = sent(&at_work);
        for canary in &all[..5] {
            assert!(canary.is_in(whole.as_bytes()), "the tool is told");
        }
        assert!(!other.is_in(whole.as_bytes()), "but not of this");
        let answered = begun.to_string();
        for canary in &all {
            assert!(!canary.is_in(answered.as_bytes()), "{answered}");
        }
        let run = id(&begun["run"]);
        desk.quit(&run, &mut at_work);

        for event in desk
            .app()
            .query("SELECT kind || entity_id || payload FROM events")
        {
            for canary in &all {
                assert!(!canary.is_in(event[0].as_bytes()), "{event:?}");
            }
        }
        let log = desk.yard.scene.engine.log();
        assert!(log.contains("terminal started"), "the log was on");
        for canary in &all {
            assert!(!canary.is_in(log.as_bytes()), "the log has some of it");
        }

        // The tasks and the decisions go with the project. What the program was told
        // to do is the record of the run and stays, and the user hears that.
        let (project, session) = (desk.project.clone(), desk.session.clone());
        desk.app().value("project.close", json!({"id": project}));
        let purged = desk.app().value("project.purge", json!({"id": project}));
        assert_eq!(purged["kept"]["briefs"], 1, "{purged}");
        let but_brief: Vec<_> = all[1..].iter().collect();
        assert_eq!(files_with(&desk.yard.scene.engine, &but_brief), [""; 0]);
        let purged = desk.app().value("session.purge", json!({"id": session}));
        let copies = purged["copies"].as_array().expect("a list");
        assert_eq!(copies.len(), 1, "{purged}");
        assert_eq!(
            (&copies[0]["kind"], &copies[0]["id"]),
            (&json!("brief"), &json!(run))
        );
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    }
}

/// The same for a plan document. And no copy of it is made for the build, so nothing of
/// it is left in any file when the project is deleted for good.
#[test]
fn a_document_stays_private() {
    for tool in TOOLS {
        let mut desk = Desk::tracing(tool);
        let all: [Canary; 3] = std::array::from_fn(|_| Canary::new());
        let [title, first, second] = &all;
        let written = json!({"session_id": desk.session, "title": title.0, "text": first.0});
        let document = desk.app().value("docs.create", written);
        let saved = json!({"id": document["id"], "base_version": 1, "text": second.0});
        desk.app().value("docs.save", saved);
        let of = |more: Value| {
            let source = with(json!({"kind": "document", "id": document["id"]}), more);
            json!({"brief_source": source, "session_id": desk.session, "tasks": {"kind": "none"}})
        };
        let (params, old) = (of(json!({})), of(json!({"version": 1})));
        let unknown = of(json!({ "id": second.0 }));
        let long = format!("{} {}", second.0, "a ".repeat(32 * 1024 - 20));
        let mut failures = Vec::new();
        for wrong in [old, unknown] {
            failures.push(desk.app().ask("handoff.preview", wrong)["error"].to_string());
        }
        let shown = desk.preview_with(params.clone());
        let saved = json!({"id": document["id"], "base_version": 2, "text": long});
        desk.app().value("docs.save", saved);
        failures.push(desk.confirm(&shown).to_string());
        failures.push(desk.app().ask("handoff.preview", params.clone())["error"].to_string());
        assert!(failures.iter().all(|it| it != "null"), "{failures:?}");
        let saved = json!({"id": document["id"], "base_version": 3, "text": second.0});
        desk.app().value("docs.save", saved);
        let shown = desk.preview_with(params);
        let (begun, mut at_work) = desk.begin(&shown);
        failures.push(begun.to_string());
        let whole = sent(&at_work);
        assert!(title.is_in(whole.as_bytes()) && second.is_in(whole.as_bytes()));
        let run = id(&begun["run"]);
        desk.quit(&run, &mut at_work);

        let events = desk
            .app()
            .query("SELECT kind || entity_id || payload FROM events");
        failures.extend(events.concat());
        let log = desk.yard.scene.engine.log();
        assert!(log.contains("terminal started"), "the log was on");
        failures.push(log);
        for said in &failures {
            for canary in &all {
                assert!(!canary.is_in(said.as_bytes()), "{said}");
            }
        }

        let project = desk.project.clone();
        desk.app().value("project.close", json!({"id": project}));
        let purged = desk.app().value("project.purge", json!({"id": project}));
        assert_eq!(purged["kept"]["briefs"], 0, "{purged}");
        let none: [String; 0] = [];
        assert_eq!(
            files_with(&desk.yard.scene.engine, &[title, first, second]),
            none
        );
        let kickoff = desk.of_run(&run);
        assert_eq!(kickoff["document"]["title"], "purged");
        assert_eq!(
            (&kickoff["document"]["version"], &kickoff["purged"]),
            (&json!(4), &json!(true))
        );
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    }
}
