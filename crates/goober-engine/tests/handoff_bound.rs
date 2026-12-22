//! What the user saw is what starts, or nothing starts and the answer says what is
//! different.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod workspace;

use std::fs;

use common::wait_for;
use delivery::Follower;
use handoff::{Desk, TOOLS, confirmed, ids, session, start, text, with, without};
use projws::git;
use serde_json::{Value, json};
use workspace::{App, id};

const STALE: &str = "preview_stale";
const TASKS: &str = "tasks_changed";

/// Everything outside of the plan that a build starts with.
#[test]
fn handoff_bound_to_preview() {
    for tool in TOOLS {
        let mut desk = Desk::in_checkout(tool);
        let folder = desk.folder.clone();
        let brief = "Do it.";

        // Another branch, and none.
        let shown = desk.preview(brief);
        assert_eq!(shown["folder"]["branch"], "work");
        git(&folder, &["switch", "-q", "main"]);
        desk.is_changed(&shown, STALE, &["branch"]);
        let shown = desk.preview(brief);
        git(&folder, &["switch", "-q", "--detach"]);
        desk.is_changed(&shown, STALE, &["branch"]);
        let shown = desk.preview(brief);
        assert_eq!(shown["folder"]["branch"], Value::Null);
        git(&folder, &["switch", "-q", "work"]);
        desk.is_changed(&shown, STALE, &["branch"]);

        // The same tool in another version, which is found when it is about to start.
        let shown = desk.preview(brief);
        let other = match tool {
            "claude" => "2.1.400 (Claude Code)\n",
            _ => "codex-cli 0.180.0\n",
        };
        fs::write(desk.yard.home().join("version"), other).expect("writes");
        desk.is_changed(&shown, STALE, &["tool"]);
        // And the same version from another place, which the user has just named.
        let shown = desk.preview(brief);
        assert_ne!(shown["tool"]["version"], Value::Null);
        let place = desk.yard.home().join("elsewhere").join(tool);
        fs::create_dir(place.parent().expect("a parent")).expect("creates");
        fs::rename(desk.yard.home().join("bin").join(tool), &place).expect("renames");
        let path = json!({"tool": tool, "path": place});
        desk.app().value("coding_tool.set_path", path);
        desk.is_changed(&shown, STALE, &["tool"]);

        // The folder is in another place, and the project knows nothing of it.
        let shown = desk.preview(brief);
        let away = folder.with_file_name("away");
        fs::rename(&folder, &away).expect("renames");
        desk.is_changed(&shown, STALE, &["folder"]);
        fs::rename(&away, &folder).expect("renames");
        // Or it is no folder that a build can be in now.
        let shown = desk.preview(brief);
        let workspace = shown["folder"]["id"].clone();
        let gone = json!({"workspace": workspace, "state": "removing"});
        desk.app().call("test.become", gone);
        desk.is_changed(&shown, STALE, &["folder"]);
        let back = json!({"workspace": workspace, "state": "ready"});
        desk.app().call("test.become", back);

        desk.nothing_was_started();
        let shown = desk.preview(brief);
        assert_eq!(desk.confirm(&shown)["outcome"], "started");
    }
}

/// The project's own tool is the one that was shown, and not the one that it has
/// by then.
#[test]
fn another_tool() {
    for (tool, other) in [("claude", "codex"), ("codex", "claude")] {
        let mut desk = Desk::new(tool);
        let bin = desk.yard.home().join("bin");
        match other {
            "codex" => codex::install(&bin.join(other)),
            _ => desk.yard.install(&bin.join(other)),
        }
        let choose = |desk: &mut Desk, tool: &str| {
            let tool = json!({"id": desk.project, "coding_tool": tool});
            desk.app().value("project.update", tool);
        };
        desk.add_task("One");
        let confirmation = desk.confirm_tasks();
        let shown = desk.preview_tasks("Do it.", &confirmation);
        choose(&mut desk, other);
        desk.is_changed(&shown, STALE, &["tasks", "tool"]);
        // The tasks were confirmed for the first one, and the other one reads some
        // characters in another way. So the user has to look at them again.
        let confirmation = {
            choose(&mut desk, tool);
            desk.confirm_tasks()
        };
        choose(&mut desk, other);
        let tasks = json!({"tasks": confirmed(&confirmation)});
        let params = with(desk.params("Do it."), tasks);
        assert_eq!(desk.preview_refused(params), TASKS);

        // With a tool of its own, a build does not care what the project has.
        let tasks = json!({"tasks": confirmed(&desk.confirm_tasks()), "tool": tool});
        let named = with(desk.params("Do it."), tasks);
        let shown = desk.preview_with(named);
        assert_eq!(shown["tool"]["id"], tool);
        choose(&mut desk, tool);
        choose(&mut desk, other);
        let (begun, _at_work) = desk.begin(&shown);
        assert_eq!(begun["run"]["tool"], tool);
    }
}

/// Any change of a task that was shown.
#[test]
fn a_task_that_changes() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let one = desk.add_task("One");
        let two = desk.add_task("Two");
        let session = desk.session.clone();
        let project = desk.project.clone();
        type Change = fn(&mut Desk, &Value);
        let at = |task: &Value| json!({"task_id": task["id"], "revision": task["revision"]});
        let changes: [(&str, Change); 4] = [
            ("edited", |desk, task| {
                desk.edit_task(task, "One, and more");
            }),
            ("moved", |desk, task| {
                let params = json!({
                    "task_id": task["id"], "revision": task["revision"],
                    "from_session": desk.session, "to_session": null,
                });
                desk.app().value("tasks.move", params);
            }),
            ("done", |desk, task| {
                let at = json!({"task_id": task["id"], "revision": task["revision"]});
                desk.app().value("tasks.mark_done", at);
            }),
            ("purged", |desk, task| {
                let text = format!(
                    "SELECT title_content_id FROM task_version WHERE task_id = '{}'",
                    id(task)
                );
                let text = desk.app().query(&text).concat();
                desk.app().call("test.purge", json!({ "ids": text }));
            }),
        ];
        for (name, change) in changes {
            let task = desk.add_task(name);
            let confirmation = desk.confirm_tasks();
            let shown = desk.preview_tasks("Do it.", &confirmation);
            assert_eq!(ids(&shown["tasks"]).len(), 3, "{name}");
            change(&mut desk, &task);
            desk.is_changed(&shown, TASKS, &["tasks"]);
            // Nor does the confirmation count any more, also when somebody changes it
            // back.
            let tasks = json!({"tasks": confirmed(&confirmation)});
            let params = with(desk.params("Do it."), tasks);
            assert_eq!(desk.preview_refused(params), "preview_over", "{name}");
            let task = desk.task(&task);
            if task["state"] == "open" && task["plan_session_id"] == json!(session) {
                desk.app().value("tasks.drop", at(&task));
            }
        }
        let shown = confirmed(&desk.confirm_tasks());
        let shown = desk.preview_with(with(desk.params("Do it."), json!({ "tasks": shown })));
        assert_eq!(ids(&shown["tasks"]), [id(&one), id(&two)]);
        desk.nothing_was_started();
        assert_eq!(project, desk.project);
    }
}

/// A decision that was shown is as it was, also when the user has left it out. One
/// that came later is named.
#[test]
fn handoff_decision_change_voids_preview() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        type Change = fn(&mut Desk, &Value);
        fn at(decision: &Value) -> Value {
            json!({"decision_id": decision["id"], "revision": decision["revision"]})
        }
        /// As the screen says which one it shows.
        fn as_shown(decision: &Value) -> Value {
            let shown = json!({
                "state": decision["state"], "position": decision["decided"]["position"],
            });
            with(at(decision), shown)
        }
        fn now(desk: &mut Desk, decision: &Value) -> Value {
            let params = json!({"id": decision["id"]});
            desk.app().value("decisions.get", params)
        }
        let changes: [(&str, bool, Change); 6] = [
            ("answered", false, |desk, it| {
                desk.choose(it, 1);
            }),
            ("edited", false, |desk, it| {
                let question = format!("Another than {}?", id(it));
                let more = json!({"question": question, "answers": ["Yes", "No"]});
                desk.app().value("decisions.edit", with(at(it), more));
            }),
            ("dropped", false, |desk, it| {
                desk.app().value("decisions.drop", as_shown(it));
            }),
            ("reopened", true, |desk, it| {
                desk.app().value("decisions.reopen", as_shown(it));
            }),
            ("moved", true, |desk, it| {
                let more = json!({"from_session": desk.session, "to_session": null});
                desk.app().value("decisions.move", with(at(it), more));
            }),
            ("purged", true, |desk, it| {
                let text = format!(
                    "SELECT question_content_id FROM decision_version WHERE decision_id = '{}'",
                    id(it)
                );
                let text = desk.app().query(&text).concat();
                desk.app().call("test.purge", json!({ "ids": text }));
            }),
        ];
        for (name, decided, change) in changes {
            for left_out in [false, true] {
                let mut it = desk.ask(&format!("{name}, {left_out}?"), &["Yes", "No"]);
                if decided {
                    desk.choose(&it, 2);
                    it = now(&mut desk, &it);
                }
                let leave_out: Vec<_> = left_out.then(|| id(&it)).into_iter().collect();
                let params = json!({ "leave_out_decisions": leave_out });
                let shown = desk.preview_with(with(desk.params("Do it."), params));
                change(&mut desk, &it);
                desk.is_changed(&shown, STALE, &["decisions"]);
            }
        }
        desk.nothing_was_started();

        let shown = desk.preview("Do it.");
        let later = desk.ask("What else?", &["This", "That"]);
        let decided = desk.ask("And then?", &["This", "That"]);
        desk.choose(&decided, 1);
        let (begun, at_work) = desk.begin(&shown);
        assert_eq!(handoff::sent(&at_work), text(&shown["text"]));
        assert_eq!(ids(&begun["decisions_since"]["open"]), [id(&later)]);
        assert_eq!(ids(&begun["decisions_since"]["decided"]), [id(&decided)]);
        for it in [later, decided] {
            assert_eq!(now(&mut desk, &it)["builds"], json!([]));
        }
    }
}

/// Which session and which thread the user was looking at is a part of it.
#[test]
fn preview_binds_session_and_thread() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let thread = desk.thread();
        let of_thread = with(desk.params("Do it."), json!({ "thread_id": thread }));
        let shown = desk.preview_with(of_thread.clone());
        assert_eq!(shown["thread_id"], json!(thread));
        desk.app().value("thread.park", json!({ "id": thread }));
        desk.is_changed(&shown, STALE, &["thread"]);
        assert_eq!(desk.preview_refused(of_thread.clone()), "thread_parked");
        desk.app().value("thread.reopen", json!({ "id": thread }));
        let shown = desk.preview_with(of_thread.clone());
        desk.app().value("thread.discard", json!({ "id": thread }));
        desk.is_changed(&shown, STALE, &["thread"]);
        assert_eq!(desk.preview_refused(of_thread), "thread_closed");
        let none = with(desk.params("Do it."), json!({"thread_id": desk.session}));
        assert_eq!(desk.preview_refused(none), "thread_not_found");

        // A thread of another session.
        let project = desk.project.clone();
        let mine = std::mem::take(&mut desk.session);
        desk.session = session(desk.app(), &project);
        let theirs = desk.thread();
        let other = std::mem::replace(&mut desk.session, mine);
        let wrong = with(desk.params("Do it."), json!({ "thread_id": theirs }));
        assert_eq!(desk.preview_refused(wrong), "thread_not_found");

        // A session that is over has no builds any more.
        let shown = desk.preview("Do it.");
        let close = json!({"id": desk.session});
        desk.app().value("session.close", close);
        assert_eq!(desk.confirm_refused(&shown), "session_not_open");
        assert_eq!(
            desk.preview_refused(desk.params("Do it.")),
            "session_not_open"
        );
        desk.session = other;
        assert_eq!(desk.preview("Do it.")["session_id"], json!(desk.session));
        desk.nothing_was_started();
    }
}

/// The plan of one session, and no other.
#[test]
fn handoff_session_scope() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let project = desk.project.clone();
        let other = session(desk.app(), &project);
        let mine = desk.add_task("Mine");
        let decision = desk.ask("Mine?", &["Yes", "No"]);
        let session = std::mem::replace(&mut desk.session, other);
        let theirs = desk.add_task("Theirs");
        desk.ask("Theirs?", &["Yes", "No"]);
        let confirmation = desk.confirm_tasks();
        let other = std::mem::replace(&mut desk.session, session);

        // A confirmation of the other session.
        let tasks = json!({"tasks": confirmed(&confirmation)});
        let wrong = with(desk.params("Do it."), tasks);
        assert_eq!(desk.preview_refused(wrong), "confirmation_other_session");
        for nothing in ["nothing", &project] {
            let tasks = json!({"tasks": confirmed(nothing)});
            let wrong = with(desk.params("Do it."), tasks);
            assert_eq!(desk.preview_refused(wrong), "confirmation_not_found");
        }
        let both = json!({"tasks": without(&[&mine, &theirs])});
        assert_eq!(
            desk.preview_refused(with(desk.params("Do it."), both)),
            TASKS
        );

        let confirmation = desk.confirm_tasks();
        let shown = desk.preview_tasks("Do it.", &confirmation);
        let whole = text(&shown["text"]);
        assert!(
            whole.contains("Mine?") && !whole.contains("Theirs"),
            "{whole}"
        );
        assert_eq!(ids(&shown["tasks"]), [id(&mine)]);
        assert_eq!(ids(&shown["decisions"]["open"]), [id(&decision)]);
        // The user hears that there is more.
        let more = json!({"no_session": 0, "other_sessions": 1});
        assert_eq!(shown["outside_scope"], more);
        let (begun, _at_work) = desk.begin(&shown);
        assert_eq!(begun["run"]["session_id"], json!(desk.session));
        assert_ne!(begun["run"]["session_id"], json!(other));
        assert_eq!(desk.task(&theirs)["state"], "open");
        // It was used, and is over.
        let tasks = json!({"tasks": confirmed(&confirmation)});
        let again = with(desk.params("Do it."), tasks);
        assert_eq!(desk.preview_refused(again), "preview_over");
    }
}

/// The engine has looked at everything and waits for the tool to say its version.
/// What changes in that moment counts as well.
#[test]
fn a_change_at_the_last_moment() {
    type Change = fn(&mut Desk, [&Value; 2], &str);
    let changes: [(&str, &str, Change); 4] = [
        ("tasks", TASKS, |desk, [task, _], _| {
            desk.edit_task(task, "Another");
        }),
        ("decisions", STALE, |desk, [_, decision], _| {
            desk.choose(decision, 1);
        }),
        ("branch", STALE, |desk, _, _| {
            git(&desk.folder, &["switch", "-q", "main"]);
        }),
        ("thread", STALE, |desk, _, thread| {
            desk.app().value("thread.park", json!({ "id": thread }));
        }),
    ];
    for tool in TOOLS {
        let mut desk = Desk::in_checkout(tool);
        let task = desk.add_task("One");
        let decision = desk.ask("Which color?", &["Red", "Blue"]);
        let thread = desk.thread();
        let version = desk.yard.home().join("version");
        for (what, code, change) in changes {
            let confirmation = desk.confirm_tasks();
            let more = json!({"tasks": confirmed(&confirmation), "thread_id": thread});
            let shown = desk.preview_with(with(desk.params("Do it."), more));
            let asked = desk.yard.asked();
            nix::unistd::mkfifo(&version, nix::sys::stat::Mode::S_IRWXU).expect("a pipe");
            let click = desk.app().send("handoff.confirm", start(&shown));
            wait_for("it is asked for its version", || {
                (desk.yard.asked() > asked).then_some(())
            });
            change(&mut desk, [&task, &decision], &thread);
            let same = match tool {
                "claude" => "2.1.348 (Claude Code)\n",
                _ => "codex-cli 0.179.0\n",
            };
            fs::write(&version, same).expect("writes");
            fs::remove_file(&version).expect("removes");
            let answer = desk.app().answer(click);
            let expected = json!({"outcome": "changed", "code": code, "what": [what]});
            assert_eq!(answer["result"]["value"], expected, "{answer}");
        }
        desk.nothing_was_started();
        let confirmation = desk.confirm_tasks();
        let shown = desk.preview_tasks("Do it.", &confirmation);
        desk.begin(&shown);
    }
}

/// Used once, for a while, and by one engine.
#[test]
fn a_preview_ends() {
    let mut desk = Desk::new("claude");
    let shown = desk.preview("Do it.");
    desk.app().call("fake.let_pass", json!({"minutes": 29}));
    desk.app().call("fake.let_pass", json!({"minutes": 1}));
    assert_eq!(desk.confirm_refused(&shown), "preview_over");

    // No longer than the tasks that were confirmed for it.
    desk.add_task("One");
    let confirmation = desk.confirm_tasks();
    desk.app().call("fake.let_pass", json!({"minutes": 20}));
    let shown = desk.preview_tasks("Do it.", &confirmation);
    let left = shown["expires_in_ms"].as_u64().expect("a time");
    assert!(left <= 10 * 60_000, "{left}");
    desk.app().call("fake.let_pass", json!({"minutes": 10}));
    assert_eq!(desk.confirm_refused(&shown), "preview_over");

    let confirmation = desk.confirm_tasks();
    let shown = desk.preview_tasks("Do it.", &confirmation);
    for wrong in [json!("nothing"), json!(confirmation), json!(desk.project)] {
        let params = with(start(&shown), json!({ "preview_id": wrong }));
        assert_eq!(desk.app().code("handoff.confirm", params), "preview_over");
    }
    let mut desk = desk.next_engine(false);
    assert_eq!(desk.confirm_refused(&shown), "preview_over");
    desk.nothing_was_started();
}

/// A mistake of the screen's is none of the user's, who can still start it.
#[test]
fn a_wrong_size_costs_nothing() {
    let mut desk = Desk::new("claude");
    let shown = desk.preview("Do it.");
    for (side, wrong) in [("rows", 0), ("cols", 0), ("cols", u16::MAX)] {
        let params = with(start(&shown), json!({ side: wrong }));
        let code = desk.app().code("handoff.confirm", params);
        assert_eq!(code, "size_out_of_range", "{side}: {wrong}");
    }
    desk.nothing_was_started();
    desk.begin(&shown);
}

/// Two clicks at the same moment, in one window and in two.
#[test]
fn one_preview_is_one_build() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let shown = desk.preview("Do it.");
        let first = desk.app().send("handoff.confirm", start(&shown));
        let second = desk.app().send("handoff.confirm", start(&shown));
        one_of(&desk.app().answers([first, second]));

        let (project, _folder) = desk.yard.another("other");
        desk.use_tool(&project);
        desk.session = session(desk.app(), &project);
        desk.project = project;
        let mut window = Follower::enter(&desk.scene().engine);
        let shown = desk.preview("Do it.");
        let first = desk.app().send("handoff.confirm", start(&shown));
        let second = window.send("handoff.confirm", start(&shown));
        one_of(&[desk.app().answer(first), window.answer(second)]);
        assert_eq!(desk.count("coding_run"), 2);
        assert_eq!(desk.count("task_kickoff"), 2);
    }
}

/// One is started, and the other one hears that it was used.
fn one_of(answers: &[Value; 2]) {
    let started = |it: &&Value| it["result"]["value"]["outcome"] == "started";
    let over = |it: &&Value| it["error"]["code"] == "preview_over";
    assert_eq!(answers.iter().filter(started).count(), 1, "{answers:?}");
    assert_eq!(answers.iter().filter(over).count(), 1, "{answers:?}");
}

/// Two sessions plan for the same folder. The second click is told of the first
/// build and changes nothing.
#[test]
fn a_build_runs_already() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let one = desk.add_task("One");
        let confirmation = desk.confirm_tasks();
        let with_task = desk.preview_tasks("First.", &confirmation);
        let project = desk.project.clone();
        let other = session(desk.app(), &project);
        let second = with(desk.params("Second."), json!({ "session_id": other }));
        let second = desk.preview_with(second);
        assert_eq!(second["running"], Value::Null);
        let (begun, mut at_work) = desk.begin(&second);
        let run = id(&begun["run"]);

        let answer = desk.confirm(&with_task);
        assert_eq!(answer["outcome"], "build_in_progress", "{answer}");
        assert_eq!(answer["run"]["id"], json!(run));
        assert_eq!(answer["placements"], json!([]));
        assert_eq!(desk.count("coding_run"), 1);
        assert_eq!(desk.count("task_kickoff"), 1);
        assert_eq!(desk.count("task_asked"), 0);
        assert_eq!(desk.task(&one)["state"], "open");
        assert_eq!(desk.started(), 1);

        // Who looks now sees it before they click.
        let third = desk.preview_tasks("First.", &confirmation);
        assert_eq!(third["running"]["run"]["id"], json!(run));
        desk.quit(&run, &mut at_work);
        // The confirmation is still good for its time.
        let again = desk.preview_tasks("First.", &confirmation);
        assert_eq!(again["running"], Value::Null);
        assert_eq!(desk.confirm(&again)["outcome"], "started");
        assert_eq!(desk.task(&one)["state"], "asked");
    }
}
