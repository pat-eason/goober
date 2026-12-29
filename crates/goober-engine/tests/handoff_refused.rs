//! What stops a build before anybody has clicked, each with a code of its own, and
//! texts that somebody wrote to be more than a text.

mod agents;
mod codex;
mod common;
mod delivery;
mod handoff;
mod projws;
mod workspace;

use std::fs;
use std::os::unix::fs::PermissionsExt;

use handoff::{Desk, FIRST_LINE, TOOLS, confirmed, ids, sent, start, text, with, without};
use serde_json::{Value, json};
use workspace::{App, id};

const KIB: usize = 1024;

/// A brief can come from two places today. A later one is another kind, and an
/// engine that does not know it starts nothing.
#[test]
fn a_brief_from_somewhere_else() {
    let mut desk = Desk::new("claude");
    for source in [
        json!({"kind": "ticket", "id": desk.project, "version": 3}),
        json!({"kind": "ticket", "text": "Do it."}),
        json!({"kind": ""}),
    ] {
        let params = with(desk.params("Do it."), json!({ "brief_source": source }));
        assert_eq!(desk.preview_refused(params), "brief_source_unknown");
    }
    for wrong in [
        json!({"brief_source": "Do it."}),
        json!({"brief_source": {"text": "Do it."}}),
        json!({"brief_source": {"kind": "document", "text": "Do it."}}),
        json!({"brief": "Do it."}),
        json!({"tasks": null}),
        json!({"tasks": {"kind": "all"}}),
    ] {
        let params = with(desk.params("Do it."), wrong);
        assert_eq!(desk.preview_refused(params), "bad_params");
    }
    // Nor does the click bring anything of its own.
    let shown = desk.preview("Do it.");
    let more = with(start(&shown), json!({"brief": "Do more."}));
    assert_eq!(desk.app().code("handoff.confirm", more), "bad_params");
    desk.nothing_was_started();
}

/// The project, the session and the folder.
#[test]
fn nowhere_to_build() {
    let mut desk = Desk::new("claude");
    let params = desk.params("Do it.");
    for nobody in ["", "nothing", &desk.project.clone()] {
        let params = with(params.clone(), json!({ "session_id": nobody }));
        assert_eq!(desk.preview_refused(params), "session_not_found");
    }
    let repository = with(params.clone(), json!({"repository_id": "nothing"}));
    assert_eq!(
        desk.preview_refused(repository),
        "repository_not_in_project"
    );
    for placement in ["separate", "project_confirmed"] {
        let params = with(params.clone(), json!({ "placement": placement }));
        assert_eq!(desk.preview_refused(params), "placement_not_available");
    }

    let workspace = desk.preview("Do it.")["folder"]["id"].clone();
    let workspace = move |desk: &mut Desk, state: &str| {
        let set = json!({"workspace": workspace, "state": state});
        desk.app().call("test.become", set);
    };
    for (state, code) in [
        ("creating", "workspace_not_ready"),
        ("setup_running", "workspace_not_ready"),
        ("setup_failed", "workspace_not_ready"),
        ("removing", "workspace_not_ready"),
        ("missing", "workspace_not_ready"),
        ("trashed", "workspace_not_ready"),
    ] {
        workspace(&mut desk, state);
        assert_eq!(desk.preview_refused(params.clone()), code, "{state}");
    }
    workspace(&mut desk, "ready");
    let away = desk.folder.with_file_name("away");
    fs::rename(&desk.folder, &away).expect("renames");
    assert_eq!(desk.preview_refused(params.clone()), "folder_not_found");
    fs::rename(&away, &desk.folder).expect("renames");

    let close = json!({"id": desk.project});
    desk.app().value("project.close", close);
    assert_eq!(desk.preview_refused(params), "project_closed");
    desk.nothing_was_started();
}

/// The user hears what is wrong with the tool while they look, and not after the
/// click.
#[test]
fn a_tool_that_cannot_build() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let params = desk.params("Do it.");
        let unknown = with(params.clone(), json!({"tool": "vim"}));
        assert_eq!(desk.preview_refused(unknown), "coding_tool_unknown");

        let bin = desk.yard.home().join("bin").join(tool);
        let version = desk.yard.home().join("version");
        let old = match tool {
            "claude" => "2.0.1 (Claude Code)\n",
            _ => "codex-cli 0.150.0\n",
        };
        fs::write(&version, old).expect("writes");
        assert_eq!(desk.preview_refused(params.clone()), "coding_tool_too_old");
        fs::write(&version, "what?\n").expect("writes");
        assert_eq!(desk.preview_refused(params.clone()), "coding_tool_silent");
        fs::remove_file(&version).expect("removes");
        if tool == "codex" {
            let help = desk.yard.home().join("help");
            fs::write(&help, "Usage: codex [PROMPT]\n").expect("writes");
            let code = desk.preview_refused(params.clone());
            assert_eq!(code, "codex_version_unsupported");
            fs::remove_file(&help).expect("removes");
        }

        // It goes away between the look and the click, or stops to answer.
        let away = bin.with_extension("away");
        let shown = desk.preview("Do it.");
        fs::rename(&bin, &away).expect("renames");
        assert_eq!(desk.confirm_refused(&shown), "coding_tool_not_found");
        assert_eq!(
            desk.preview_refused(params.clone()),
            "coding_tool_not_found"
        );
        fs::rename(&away, &bin).expect("renames");
        let shown = desk.preview("Do it.");
        fs::rename(&bin, &away).expect("renames");
        fs::write(&bin, "#!/bin/sh\nexit 1\n").expect("writes");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("may run");
        assert_eq!(desk.confirm_refused(&shown), "coding_tool_silent");
        fs::rename(&away, &bin).expect("renames");
        desk.nothing_was_started();
        assert_eq!(desk.preview("Do it.")["outcome"], "preview");
    }
}

/// The user can start one that says nothing to Goober yet, and hears of it before.
#[test]
fn a_tool_that_does_not_report() {
    let mut desk = Desk::new("claude");
    assert_eq!(desk.preview("Do it.")["notes"], json!([]));

    let mut desk = Desk::new("codex");
    let shown = desk.preview("Do it.");
    assert_eq!(shown["notes"][0]["code"], "hooks_not_trusted");
    let message = text(&shown["notes"][0]["message"]);
    assert!(
        message.contains("trust Goober's hooks in Codex"),
        "{message}"
    );
    codex::trust(&desk.yard);
    let (begun, mut at_work) = desk.begin(&shown);
    let run = id(&begun["run"]);
    codex::first_turn(&mut desk.yard, &run, &mut at_work);
    assert_eq!(desk.preview("Do it.")["notes"], json!([]), "it reports now");
}

/// The longest text that fits to the byte, and one byte more.
#[test]
fn handoff_too_large() {
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        let one = desk.preview("x");
        let limit = one["limit"].as_u64().expect("a size") as usize;
        let around = one["size"].as_u64().expect("a size") as usize - 1;
        assert_eq!(text(&one["text"]).len(), around + 1);
        assert!(limit > 63 * KIB && limit <= 64 * KIB, "{limit}");

        let shown = desk.preview(&"x".repeat(limit - around));
        assert_eq!(shown["size"], json!(limit));
        for more in [limit - around + 1, 64 * KIB, 64 * KIB + 1, 200 * KIB] {
            let params = desk.params(&"x".repeat(more));
            assert_eq!(desk.preview_refused(params), "handoff_too_large", "{more}");
        }
        // A character that is written out takes more room than it seems to.
        let hidden = "\u{202e}".repeat((limit - around) / 8 + 1);
        assert!(hidden.len() < limit / 2);
        let params = desk.params(&hidden);
        assert_eq!(desk.preview_refused(params), "handoff_too_large");
        let (_, at_work) = desk.begin(&shown);
        assert_eq!(sent(&at_work).len(), limit);
    }
}

/// With the tasks it is too long, and the user can leave them out.
#[test]
fn a_brief_that_leaves_no_room() {
    let mut desk = Desk::new("codex");
    let brief = "x".repeat(63 * KIB);
    let details = "y".repeat(2_000);
    let task = desk.add_task_with("One", json!({ "details": details }));
    let confirmation = desk.confirm_tasks();
    let tasks = json!({"tasks": confirmed(&confirmation)});
    let params = with(desk.params(&brief), tasks);
    assert_eq!(desk.preview_refused(params), "handoff_too_large");
    // The confirmation is as good as before.
    let shown = desk.preview_tasks("Do it.", &confirmation);
    assert_eq!(ids(&shown["tasks"]), [id(&task)]);
    let params = with(desk.params(&brief), json!({"tasks": without(&[&task])}));
    desk.preview_with(params);
}

/// Whatever comes first or is hidden in it, it is one argument and only text, and
/// the user is told of each character that they do not see as it was written.
#[test]
fn hostile_briefs() {
    let hostile = [
        "!rm -rf x",
        "/clear",
        "@/etc/hosts",
        "-p",
        "--resume",
        "\u{1b}[2J\u{1b}]52;c;aGk=\u{7}",
        "abc\u{202e}cba",
        "a\u{e0041}\u{e0042}b",
        "one\u{0}two",
        "a\rb",
        "$(touch x) `touch x` ; touch x",
        "\u{feff}/clear",
    ];
    for tool in TOOLS {
        let mut desk = Desk::new(tool);
        for brief in hostile {
            let shown = desk.preview(brief);
            let whole = text(&shown["text"]);
            assert!(whole.starts_with(FIRST_LINE), "{brief:?}");
            let odd = |it: char| (it.is_control() && it != '\n') || it as u32 > 0x7e;
            assert!(
                !whole.contains(odd),
                "{brief:?} is all to be seen: {whole:?}"
            );
            let list = shown["written_out"].as_array().expect("a list").clone();
            let named = |why: &str, of: &str| {
                let it = json!({"shown": of, "why": why});
                list.contains(&it)
            };
            let hidden: Vec<_> = brief.chars().filter(|it| odd(*it)).collect();
            for it in &hidden {
                let of = format!("<U+{:04X}>", u32::from(*it));
                assert!(named("hidden", &of), "{brief:?}: {of} in {list:?}");
                assert!(whole.contains(&of));
            }
            let commands: &[char] = match tool {
                "claude" => &[],
                _ => &['@', '$', '!', '/'],
            };
            for it in list.iter().filter(|it| it["why"] == "tool_command") {
                let of = |command: &&char| it["shown"] == format!("<U+{:04X}>", **command as u32);
                assert!(commands.iter().any(|command| of(&command)), "{it}");
            }
            if hidden.is_empty() && !brief.contains(commands) {
                assert_eq!(list, Vec::<Value>::new(), "{brief:?}");
            }

            let (begun, mut at_work) = desk.begin(&shown);
            assert_eq!(sent(&at_work), whole, "{brief:?}");
            assert_eq!(at_work.argv().len(), 5, "{brief:?}");
            assert_eq!(fs::read_dir(&desk.folder).expect("lists").count(), 0);
            // What is kept of it can be read, and is the same.
            let run = id(&begun["run"]);
            let kickoff = desk.of_run(&run);
            assert_eq!(whole, text(&kickoff["text"]));
            desk.quit(&run, &mut at_work);
        }
    }
}

/// What the user has typed in the form of a character that is written out is what
/// they have typed.
#[test]
fn what_looks_written_out_and_is_not() {
    let mut desk = Desk::new("codex");
    let shown = desk.preview("It says <U+202E> and <U+0040> here.");
    assert_eq!(shown["written_out"], json!([]));
    let shown = desk.preview("It says <U+202E> here,\u{202e} and a@b there.");
    let expected = json!([
        {"shown": "<U+202E>", "why": "hidden"},
        {"shown": "<U+0040>", "why": "tool_command"},
    ]);
    assert_eq!(shown["written_out"], expected);
}
