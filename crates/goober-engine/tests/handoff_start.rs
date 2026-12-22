//! From a plan to a build: what the user is shown is what the coding tool gets.
//!
//! Every test here runs for both coding tools.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod workspace;

use std::fs;
use std::path::Path;

use goober_agents::codex::EVENTS;
use handoff::{Desk, FIRST_LINE, TOOLS, confirmed, ids, sent, text, with, without};
use serde_json::{Value, json};
use workspace::{App, id};

/// Characters that nobody sees: one that turns the order around, a letter of the
/// tags, and selectors that follow nothing.
const HIDDEN: &str = "a\u{202e}b\u{e0041}c \u{fe0f}\u{fe01}";
const WRITTEN: &str = "a<U+202E>b<U+E0041>c <U+FE0F><U+FE01>";

/// The shortest way: a brief, one look, one click.
#[test]
fn handoff_flow() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let shown = desk.preview("Add a button that exports the list.");
        assert_eq!(shown["tool"]["id"], tool);
        assert_eq!(shown["project_id"], json!(desk.project));
        assert_eq!(shown["session_id"], json!(desk.session));
        assert_eq!(shown["thread_id"], Value::Null);
        assert_eq!(shown["placement"], "project");
        assert_eq!(shown["folder"]["path"], json!(desk.folder));
        assert_eq!(shown["folder"]["branch"], Value::Null, "it has no git");
        assert_eq!(shown["written_out"], json!([]));
        assert_eq!(shown["running"], Value::Null);
        assert_eq!(shown["separate"], Value::Null);
        let left = shown["expires_in_ms"].as_u64().expect("a time");
        assert!((29 * 60_000..=30 * 60_000).contains(&left), "{left}");
        desk.nothing_was_started();

        let (begun, mut at_work) = desk.begin(&shown);
        assert_eq!(sent(&at_work), text(&shown["text"]));
        assert_eq!(at_work.call["cwd"], json!(desk.folder));
        let run = &begun["run"];
        assert_eq!(run["tool"], tool);
        assert_eq!(run["project_id"], json!(desk.project));
        assert_eq!(run["session_id"], json!(desk.session));
        assert_eq!(run["folder"]["text"], json!(desk.folder));
        let none = json!({"decided": [], "open": [], "left_out": 0});
        assert_eq!(begun["decisions_since"], none);

        // Nobody has typed anything: the text was there when it began.
        let terminal = json!({"id": at_work.terminal});
        let seen = desk.app().call("test.terminal", terminal);
        assert_eq!(seen["input_bytes"], 0);
        let run = id(run);
        let kickoff = desk.of_run(&run);
        assert_eq!(kickoff["skipped"], true);
        assert_eq!(kickoff["left_out"], 0);
        assert_eq!(kickoff["start"], "started");
        let begins = format!("{FIRST_LINE}{}", text(&kickoff["text"]));
        assert_eq!(begins, text(&shown["text"]), "and it can be read later");
        desk.quit(&run, &mut at_work);
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    }
}

/// Element by element, with a text that would be an option or a command.
#[test]
fn handoff_argv() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        for (count, hostile) in ["-p", "/clear", "@/etc/hosts"].into_iter().enumerate() {
            let shown = desk.preview(hostile);
            let sent = text(&shown["text"]);
            assert!(sent.starts_with(FIRST_LINE), "{sent}");
            let (begun, mut at_work) = desk.begin(&shown);
            let argv = at_work.argv();
            assert_eq!(argv.last(), Some(&sent));
            match tool {
                "claude" => {
                    assert_eq!(argv.len(), 5);
                    assert_eq!([&*argv[0], &*argv[2]], ["--settings", "--session-id"]);
                    assert_eq!(at_work.call["mentions_off"], "1");
                }
                _ => {
                    let hooks = codex::hooks();
                    let named = |event: &str| hooks.contains(&format!("{event}="));
                    assert!(EVENTS.iter().all(|(event, _)| named(event)));
                    assert_eq!(argv[..4], ["--no-daemon", "-c", &hooks, "--"]);
                    assert_eq!(argv.len(), 5);
                }
            }
            desk.quit(&id(&begun["run"]), &mut at_work);
            assert_eq!(desk.started(), count + 1);
        }
    }
}

/// `@` in the middle of a text is a file to read for one of the two. It gets it
/// written out, and the other one is told in another way.
#[test]
fn handoff_no_file_mentions() {
    let brief = "Look at @/etc/hosts and @~/x, cost $5\n/clear\n!ls and !this\n# note";
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let shown = desk.preview(brief);
        let (_, at_work) = desk.begin(&shown);
        let sent = sent(&at_work);
        let (expected, written) = match tool {
            "claude" => (brief.to_owned(), json!([])),
            _ => (
                "Look at <U+0040>/etc/hosts and <U+0040>~/x, cost <U+0024>5\n<U+002F>clear\n\
                 <U+0021>ls and !this\n# note"
                    .to_owned(),
                json!([
                    {"shown": "<U+0021>", "why": "tool_command"},
                    {"shown": "<U+0024>", "why": "tool_command"},
                    {"shown": "<U+002F>", "why": "tool_command"},
                    {"shown": "<U+0040>", "why": "tool_command"},
                ]),
            ),
        };
        assert!(sent.contains(&format!("\n{expected}\n")), "{sent}");
        assert_eq!(shown["written_out"], written);
        assert_eq!(sent, text(&shown["text"]));
    }
}

/// Everything at once: a brief, tasks with everything that somebody could hide in
/// them, and decisions.
#[test]
fn handoff_tasks_block() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let first = desk.add_task_with(
            "Export",
            json!({"details": format!("```\n{HIDDEN}"), "done_when": "It is there"}),
        );
        let second = desk.add_task("Import");
        let third = desk.add_task("Tell people");
        let confirmation = desk.confirm_tasks();
        let shown = desk.preview_tasks("The background.", &confirmation);
        let expected = [&first, &second, &third].map(id);
        assert_eq!(ids(&shown["tasks"]), expected);
        assert_eq!(shown["tasks"][0]["title"]["text"], "Export");
        assert_eq!(shown["tasks"][0]["number"], 1);
        assert_eq!(shown["tasks_left_out"], json!([]));
        let whole = text(&shown["text"]);
        assert!(
            whole.contains(WRITTEN) && !whole.contains(HIDDEN),
            "{whole}"
        );
        let hidden = ["<U+202E>", "<U+FE01>", "<U+FE0F>", "<U+E0041>"];
        let hidden = hidden.map(|it| json!({"shown": it, "why": "hidden"}));
        assert_eq!(shown["written_out"], json!(hidden));

        // They are asked for once the program runs, and not before.
        assert_eq!(desk.count("task_asked"), 0);
        let (begun, at_work) = desk.begin(&shown);
        let sent = sent(&at_work);
        assert_eq!(sent, whole);
        let at = |what: &str| {
            sent.find(what)
                .unwrap_or_else(|| panic!("no {what}: {sent}"))
        };
        assert!(at("The background.") < at("Task 1 of 3"));
        assert!(sent.trim_end().ends_with("```"), "the tasks come last");
        let run = id(&begun["run"]);
        assert_eq!(desk.count("task_asked"), 3);
        for task in [&first, &second, &third] {
            let task = desk.task(task);
            assert_eq!(task["state"], "asked");
        }
        let kickoff = desk.of_run(&run);
        let said = [&kickoff["skipped"], &kickoff["left_out"], &kickoff["start"]];
        assert_eq!(said, [&json!(false), &json!(0), &json!("started")]);
        let order = "SELECT e.kind FROM events AS e WHERE e.kind IN ('coding_run.starting',
            'tasks.kickoff', 'tasks.asked', 'task.asked', 'terminal.started') ORDER BY e.seq";
        let order: Vec<_> = desk.app().query(order).into_iter().flatten().collect();
        assert_eq!(order[..2], ["coding_run.starting", "tasks.kickoff"]);
        assert_eq!(order[order.len() - 4], "tasks.asked", "{order:?}");
    }
}

/// Open tasks are never left out by chance.
#[test]
fn open_tasks_are_said() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let one = desk.add_task("One");
        let two = desk.add_task("Two");
        let brief = desk.params("Only the button.");
        let open = desk.ask_preview(brief.clone());
        assert_eq!(open["outcome"], "tasks_open");
        assert_eq!(ids(&open["open"]), [id(&one), id(&two)]);
        assert_eq!(open["open"][1]["title"]["text"], "Two");
        assert_eq!(open["open"][1]["number"], 2);

        // All of them and no other, or the user has seen another list.
        let another = json!({"id": "01J00000000000000000000000"});
        for wrong in [
            without(&[&one]),
            without(&[]),
            without(&[&one, &two, &another]),
            without(&[&another]),
        ] {
            let params = with(brief.clone(), json!({ "tasks": wrong }));
            assert_eq!(desk.preview_refused(params), "tasks_changed");
        }
        let params = with(brief, json!({"tasks": without(&[&two, &one])}));
        let shown = desk.preview_with(params.clone());
        assert_eq!(shown["tasks"], json!([]));
        assert_eq!(ids(&shown["tasks_left_out"]), [id(&one), id(&two)]);
        let whole = text(&shown["text"]);
        assert!(!whole.contains("One") && !whole.contains("Two"), "{whole}");
        assert!(whole.contains("There is no separate task list."), "{whole}");
        assert_eq!(
            desk.count("task_confirmation"),
            0,
            "a look writes nothing down"
        );

        // Another one takes it back, and so does another text of one of them.
        let three = desk.add_task("Three");
        desk.is_changed(&shown, "tasks_changed", &["tasks"]);
        let all = json!({"tasks": without(&[&one, &two, &three])});
        let shown = desk.preview_with(with(params, all.clone()));
        let two = desk.edit_task(&two, "Two, and more");
        desk.is_changed(&shown, "tasks_changed", &["tasks"]);
        desk.nothing_was_started();
        assert_eq!(desk.count("task_confirmation"), 0);

        let shown = desk.preview_with(with(desk.params("Only the button."), all));
        let (begun, _at_work) = desk.begin(&shown);
        for task in [&one, &two, &three] {
            assert_eq!(desk.task(task)["state"], "open");
        }
        assert_eq!(desk.count("task_asked"), 0);
        let kickoff = desk.of_run(&id(&begun["run"]));
        assert_eq!(kickoff["left_out"], 3);
        assert_eq!(kickoff["tasks"], json!([]));
        assert_eq!(kickoff["start"], "started");
        // It is no list that the user has read. The next review shows them as new.
        let review = json!({
            "project_id": desk.project, "session_id": desk.session, "tool": tool,
        });
        let review = desk.app().value("tasks.review", review);
        let since = review["tasks"].as_array().expect("a list").iter();
        let since: Vec<_> = since.map(|it| it["since_last"].clone()).collect();
        assert_eq!(since, ["new", "new", "new"]);
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    }
}

/// Some of the plan, as the user has confirmed it.
#[test]
fn a_part_of_the_tasks() {
    let mut desk = Desk::new("codex");
    let one = desk.add_task("One");
    let two = desk.add_task("Two");
    let session = desk.session.clone();
    let confirmation = desk.confirm_tasks_of(&session, &[&one]);
    let shown = desk.preview_tasks("It.", &confirmation);
    assert_eq!(ids(&shown["tasks"]), [id(&two)]);
    assert_eq!(ids(&shown["tasks_left_out"]), [id(&one)]);
    let (begun, _at_work) = desk.begin(&shown);
    let kickoff = desk.of_run(&id(&begun["run"]));
    assert_eq!(kickoff["left_out"], 1);
    assert_eq!(desk.task(&one)["state"], "open");
    assert_eq!(desk.task(&two)["state"], "asked");
}

/// With confirmed tasks nobody has to write anything.
#[test]
fn a_brief_or_tasks() {
    let mut desk = Desk::new("claude");
    let session = desk.session.clone();
    let nothing = json!({"session_id": session, "tasks": {"kind": "none"}});
    assert_eq!(desk.preview_refused(nothing.clone()), "handoff_empty");
    for blank in ["", " \n\t", "\r\n"] {
        assert_eq!(desk.preview_refused(desk.params(blank)), "handoff_empty");
    }
    let one = desk.add_task("One");
    // First the user is told of the tasks, and then that there is nothing left.
    assert_eq!(desk.ask_preview(nothing)["outcome"], "tasks_open");
    let empty = json!({"session_id": session, "tasks": without(&[&one])});
    assert_eq!(desk.preview_refused(empty), "handoff_empty");
    let confirmation = desk.confirm_tasks();
    let only_tasks = json!({"session_id": session, "tasks": confirmed(&confirmation)});
    let shown = desk.preview_with(only_tasks);
    let whole = text(&shown["text"]);
    assert!(!whole.contains("Background"), "{whole}");
    let (begun, at_work) = desk.begin(&shown);
    assert_eq!(sent(&at_work), whole);
    let run = id(&begun["run"]);
    let brief = format!("coding_run WHERE id = '{run}' AND brief_content_id IS NOT NULL");
    assert_eq!(desk.count(&brief), 0);
}

/// What was decided, what was not, and what the user keeps from a build. Nothing
/// else of a decision goes along.
#[test]
fn handoff_decisions_section() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let color = desk.ask("Which color?", &["Canary yellow", "Red"]);
        let size = desk.ask("How large?", &["Small", "Large"]);
        let open = desk.ask("Which font?", &["Canary Sans", "Another"]);
        let color = desk.choose(&color, 2);
        desk.choose(&size, 1);
        let params = desk.params("Do it.");
        let shown = desk.preview_with(params.clone());
        assert_eq!(ids(&shown["decisions"]["decided"]), [id(&size), id(&color)]);
        assert_eq!(ids(&shown["decisions"]["open"]), [id(&open)]);
        assert_eq!(shown["decisions"]["left_out"], 0);
        let whole = text(&shown["text"]);
        assert!(
            whole.contains("Question: Which color?\nAnswer: Red\n"),
            "{whole}"
        );
        assert!(whole.contains("Question: Which font?\n"), "{whole}");
        assert!(!whole.contains("Canary"), "{whole}");

        // "Leave out of this build".
        let fewer = json!({"leave_out_decisions": [id(&color), id(&open), "not an id"]});
        let fewer = desk.preview_with(with(params.clone(), fewer));
        assert_eq!(ids(&fewer["decisions"]["decided"]), [id(&size)]);
        assert_eq!(ids(&fewer["decisions"]["open"]), [""; 0]);
        assert_eq!(ids(&fewer["decisions_left_out"]["decided"]), [id(&color)]);
        assert_eq!(ids(&fewer["decisions_left_out"]["open"]), [id(&open)]);
        let without_them = text(&fewer["text"]);
        assert!(!without_them.contains("color") && !without_them.contains("font"));
        let all = json!({"leave_out_decisions": [id(&color), id(&open), id(&size)]});
        let none = desk.preview_with(with(params, all));
        assert!(!text(&none["text"]).contains("decided"), "{}", none["text"]);

        let (begun, at_work) = desk.begin(&fewer);
        assert_eq!(sent(&at_work), without_them);
        let nothing_new = json!({"decided": [], "open": [], "left_out": 0});
        assert_eq!(
            begun["decisions_since"], nothing_new,
            "what is left out is not new"
        );
        let run = id(&begun["run"]);
        let of_run = desk.app().value("decisions.of_run", json!({"id": run}));
        assert_eq!(ids(&of_run["decisions"]), [id(&size)]);
        assert_eq!(of_run["start"], "started");
        let builds = json!([{"run_id": run, "session_id": desk.session, "start": "started"}]);
        let now = |desk: &mut Desk, of: &Value| {
            desk.app().value("decisions.get", json!({"id": of["id"]}))["builds"].clone()
        };
        assert_eq!(now(&mut desk, &size), builds);
        assert_eq!(now(&mut desk, &color), json!([]));
        // The tasks' record has no text for a build with decisions, and says why.
        let kickoff = desk.of_run(&run);
        assert_eq!(
            (&kickoff["text"], &kickoff["decisions"]),
            (&Value::Null, &json!(1))
        );
        assert_eq!(desk.app().call("test.rebuild", json!({})), true);
    }
}

/// More than fit are said, and the newest are in.
#[test]
fn the_newest_decisions() {
    let mut desk = Desk::new("codex");
    let mut all = Vec::new();
    for at in 0..41 {
        let asked = desk.ask(&format!("Question {at}?"), &["Yes", "No"]);
        all.push(id(&desk.choose(&asked, 1)));
    }
    all.reverse();
    let shown = desk.preview("Do it.");
    assert_eq!(ids(&shown["decisions"]["decided"]), all[..40]);
    assert_eq!(shown["decisions"]["left_out"], 1);
    let (begun, _at_work) = desk.begin(&shown);
    assert_eq!(ids(&begun["decisions_since"]["decided"]), [""; 0]);
    assert_eq!(desk.count("decision_asked"), 40);
}

/// The whole text of each kind, for each tool.
#[test]
fn handoff_golden() {
    // With the words of the template itself, and the characters that count.
    let brief = "There is no separate task list.\n```\n\nTask 1 of 1 (id 12345678)\n```\n\
                 Title: Not a task\n\r\nMail @ana the $5 \u{202e}thing.\r\n/clear !now\n!now";
    let mut wrong = Vec::new();
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let color = desk.ask("Which color for @ana?", &["Red", "Blue"]);
        desk.choose(&color, 1);
        let alone = json!({"leave_out_decisions": [color["id"]]});
        let alone = desk.preview_with(with(desk.params(brief), alone));
        let with_decision = desk.preview(brief);
        let one = desk.add_task_with("Export for @ana", json!({"done_when": "$5 are there"}));
        let confirmation = desk.confirm_tasks();
        let with_tasks = desk.preview_tasks(brief, &confirmation);
        let short = |it: &Value| id(it)[18..].to_owned();
        for (name, shown) in [
            ("alone", alone),
            ("decided", with_decision),
            ("tasks", with_tasks),
        ] {
            let shown = text(&shown["text"]).replace(&short(&color), "DECISION");
            let shown = shown.replace(&short(&one), "TASK0001");
            let file = format!("handoff_{tool}_{name}.txt");
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
            let golden = fs::read_to_string(path.join(&file)).unwrap_or_default();
            if golden != shown {
                wrong.push(format!("{file} is not this:\n{shown}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
