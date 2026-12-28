//! Agents that answer with the user's Claude plan: what the program is given, and
//! what becomes of what it prints.

mod chat;
mod claude_plan;
mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use chat::{MODEL, PLAN, REPLY_COST, Talk};
use claude_plan::says::{
    READ, begins, ends, good, good_with, init, init_with, piece, result, wants_a_tool,
};
use claude_plan::{Stand, lines, signed_in};
use serde_json::{Value, json};
use workspace::App;

const ARGUMENTS: &str = include_str!("golden/claude_plan_reply.txt");

/// What is in the books about each request.
const BOOKS: &str = "SELECT provider, cost_basis, cost_micro_usd, input_tokens, output_tokens
                     FROM usage_event ORDER BY seq";

/// The rows of the replies that this message list has, as `text (state: code)`.
fn last(stand: &mut Stand, session: &str) -> String {
    stand.app.lines(session).pop().expect("a message")
}

/// The one line that the program was given for each reply, as the text in it.
fn inputs(stand: &Stand) -> Vec<String> {
    let all = lines(&stand.says("inputs")).into_iter().map(|line| {
        let message: Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(message["type"], "user");
        let text = message["message"]["content"].as_str().expect("one text");
        text.to_owned()
    });
    all.collect()
}

#[test]
fn a_reply_from_the_start_to_the_end() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    // It waits twice: before it has said anything, and in the middle.
    let mut says = vec![json!("@wait begin")];
    says.extend(good_with(
        "Hello ",
        [json!("@wait more"), piece("to you.\u{1b}[31m")],
    ));
    stand.reply(says);
    stand.app.say(&room.session, "Hello.");

    // The system text is there for the user's own eyes alone, until it was read.
    let path = common::wait_for("the start", || {
        lines(&stand.says("system.path")).pop().map(fs::metadata)
    });
    assert_eq!(path.expect("is there").permissions().mode() & 0o777, 0o600);
    let [text] = &stand.own("texts")[..] else {
        panic!("one text")
    };
    let folder = text.parent().expect("a parent").metadata();
    let mode = folder.expect("is there").permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    // It has counted before the program has read a word.
    assert_eq!(stand.counted(), 1);
    assert_eq!(inputs(&stand), [""; 0]);

    stand.say("begin", "");
    stand.app.until_text("Hello ");
    assert_eq!(stand.own("texts").len(), 0);
    assert_eq!(stand.own("running").len(), 1);
    stand.say("more", "");
    stand.app.until("burst.finished");
    // The same as from any other provider.
    assert_eq!(
        stand.app.lines(&room.session),
        ["user: Hello.", "agent: Hello to you.\u{1b}[31m"]
    );
    stand.wait_for_the_end_of_all();
    assert_eq!(stand.starts().len(), 3);
    assert_eq!(stand.count("--version"), 1);
    assert_eq!(stand.count("auth status"), 1);
    assert_eq!(
        stand.app.query(BOOKS),
        [[PLAN, "plan", "null", "9", "4"].map(str::to_owned)]
    );
    let today = stand.app.call("usage.today", json!({}));
    assert_eq!(
        (&today["plan_requests"], &today["spent_micro_usd"]),
        (&json!(1), &json!(0))
    );

    // How it is signed in is asked again before the next one, and the agent knows
    // which messages are its own.
    stand.reply(good("Yes."));
    let all = stand.talk(&room.session, "Are you there?");
    assert_eq!(all.last().expect("one"), "agent: Yes.");
    assert_eq!(stand.count("auth status"), 2);
    let second = inputs(&stand).pop().expect("one");
    assert!(second.contains("[@ana]: Hello to you.") || second.contains("[\u{ff20}ana]: Hello"));
    assert!(second.trim_end().ends_with("Are you there?"), "{second}");
}

/// The one list of arguments. It has nothing of what anybody wrote.
#[test]
fn argv_is_the_pinned_list() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    let path = lines(&stand.says("system.path")).pop().expect("a path");
    let mut said = lines(&stand.says("args")).join("\n");
    said.push('\n');
    let said = said.replace(&path, "<file>");
    assert_eq!(said, ARGUMENTS);
    for never in [
        "--bare",
        "--settings",
        "--fallback-model",
        "--add-dir",
        "--continue",
        "--resume",
        "--mcp-config",
        "--append-system-prompt",
        "--allowedTools",
        "--plugin-dir",
        "--debug",
    ] {
        assert!(!said.contains(&format!("[{never}]")), "{never}");
    }
    // Two of them skip what it has to ask.
    assert!(!said.contains("dangerously"));

    // One that would be an option is no model.
    let model = |model: &str| json!({"id": room.agents[0], "model": model});
    assert_eq!(
        stand.app.code("agent.update", model("opus --bare")),
        "model_invalid"
    );
    for bad in ["--bare", "-p"] {
        stand.app.call("agent.update", model(bad));
        stand.talk(&room.session, "Go on.");
        let end = last(&mut stand, &room.session);
        assert_eq!(end, "agent: - (interrupted: model_not_found)");
    }
    assert_eq!((stand.answered(), stand.counted()), (1, 1));
}

/// It is asked how it is signed in with the very same environment, in the same
/// folder, so what it says then is true for the reply.
#[test]
fn clean_environment_and_folder() {
    let mut stand = Stand::with(|command| {
        for name in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CONFIG_DIR",
        ] {
            command.env(name, "canary");
        }
    });
    let room = stand.room(&["ana"]);
    let folder = |stand: &Stand| lines(&stand.says("folder"));
    stand.reply(good("Yes."));
    stand.state();
    let asked_in = folder(&stand);
    stand.talk(&room.session, "Hello.");
    assert_eq!(folder(&stand), asked_in);
    assert_eq!(stand.own("empty").len(), 0);
    // `claude_plan_state.rs` has the names one by one.
    let environment = |name: &str| {
        let all = lines(&stand.says(&format!("env.{name}")));
        all.into_iter()
            .filter(|it| !it.starts_with("_="))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(environment("reply"), environment("status"));
    let all = environment("reply");
    assert!(all.iter().all(|it| !it.contains("canary")), "{all:?}");
}

/// What the program could take for a file, a command or one for the shell.
#[test]
fn no_file_by_its_name() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let hostile = "@/path/canary and @\"/path with blanks\"\n/help\n!ls";
    let about = json!({"id": room.agents[0], "persona": hostile});
    stand.app.call("agent.update", about);
    stand.reply(good("Yes."));
    stand.talk(&room.session, hostile);
    let system = fs::read_to_string(stand.says("system")).expect("is there");
    let [input] = &inputs(&stand)[..] else {
        panic!("one message")
    };
    let written =
        "\u{ff20}/path/canary and \u{ff20}\"/path with blanks\"\n\\/help\n\\!ls".to_owned();
    for text in [&system, input] {
        assert!(text.contains(&written), "{text}");
        assert!(!text.contains('@'), "{text}");
        let starts = |line: &str| line.starts_with(['/', '!']);
        assert!(!text.lines().any(starts), "{text}");
        assert!(text.contains("Goober"), "begins with a line of Goober's");
    }
}

/// Whoever is asked gets their own request and key, and nobody stands in for
/// anybody else.
#[test]
fn plan_route_never_mixed() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana", "ben@openai", "cat@anthropic"]);
    stand.app.no_limits();
    for provider in ["openai", "anthropic"] {
        let key = format!("canary-key-of-{provider}");
        stand
            .app
            .call("secrets.set", json!({"provider": provider, "key": key}));
    }
    let asked = |stand: &mut Stand, provider: &str| stand.app.requests(provider).len();
    // Turned off, or not there: only those on the plan can't answer.
    stand.turn(false);
    assert_eq!(stand.held(&room.session, "@ana go"), "plan_off");
    assert_eq!(stand.starts(), [""; 0]);
    stand.stop(&room.session);
    stand.turn(true);
    stand.set_up(json!({"folders": []}));
    assert_eq!(stand.held(&room.session, "@ana go"), "plan_tool_missing");
    stand.stop(&room.session);
    assert_eq!(stand.starts(), [""; 0]);
    for provider in [PLAN, "openai", "anthropic"] {
        assert_eq!(asked(&mut stand, provider), 0, "{provider}");
    }
    stand.app.replies(&["I am here."]);
    stand.talk(&room.session, "@ben go");
    assert_eq!(last(&mut stand, &room.session), "agent: I am here.");

    // And with it each is asked by its own way.
    stand.set_up(json!({}));
    stand.reply(good("Me too."));
    stand.app.replies(&["Still here."]);
    stand
        .app
        .script("anthropic", json!([{"text": ["So am I."]}]));
    stand.talk(&room.session, "@ana @ben @cat go");
    assert_eq!(asked(&mut stand, PLAN), 0, "not by the fake");
    assert_eq!(
        (
            asked(&mut stand, "openai"),
            asked(&mut stand, "anthropic"),
            stand.answered()
        ),
        (2, 1, 1)
    );
    for name in ["args", "env.reply", "env.status", "inputs", "system"] {
        let text = fs::read_to_string(stand.says(name)).expect("is there");
        assert!(!text.contains("canary-key"), "{name}");
    }

    // Without the key of the company the plan does not answer in its place.
    stand
        .app
        .call("secrets.delete", json!({"provider": "anthropic"}));
    assert_eq!(stand.held(&room.session, "@cat go"), "no_key");
    stand.stop(&room.session);
    assert_eq!((stand.answered(), stand.count("auth status")), (1, 1));
    let costs = stand
        .app
        .query("SELECT provider, cost_micro_usd FROM usage_event ORDER BY provider, seq");
    let cost = REPLY_COST.to_string();
    assert_eq!(
        costs,
        [
            ["anthropic", &cost],
            [PLAN, "null"],
            ["openai", &cost],
            ["openai", &cost]
        ]
    );
}

/// Only a sign-in with a plan answers, and it is asked before each reply.
#[test]
fn another_sign_in_does_not_answer() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let with = |name: &str, value: Value| {
        let mut said = signed_in("max");
        said[name] = value;
        said.to_string()
    };
    for (said, code) in [
        (with("loggedIn", json!(false)), "plan_signed_out"),
        (with("authMethod", json!("api_key")), "plan_pays_by_key"),
        (
            with("authMethod", json!("api_key_helper")),
            "plan_pays_by_key",
        ),
        (
            with("authMethod", json!("oauth_token")),
            "plan_other_sign_in",
        ),
        (
            with("authMethod", json!("third_party")),
            "plan_other_sign_in",
        ),
        ("canary".to_owned(), "plan_other_sign_in"),
    ] {
        stand.say("status", &said);
        assert_eq!(stand.held(&room.session, "Hello."), code);
        stand.stop(&room.session);
    }
    stand.say("version", "1.0.0 (Name)");
    stand.install("second");
    assert_eq!(stand.held(&room.session, "Hello."), "plan_tool_too_old");
    assert_eq!((stand.answered(), stand.counted()), (0, 0));

    // A yes tries again, and that is all that it does.
    stand.say("version", "2.2.0 (Name)");
    stand.install("third");
    stand.go_on(&room.session);
    assert_eq!(stand.until_held(), "plan_other_sign_in");
    stand.say("status", &signed_in("pro").to_string());
    stand.reply(good("Yes."));
    stand.go_on(&room.session);
    stand.app.until("burst.finished");
    assert_eq!(last(&mut stand, &room.session), "agent: Yes.");
}

/// Who pays is in its first message as well. What it says there counts, whatever it
/// has said before.
#[test]
fn plan_is_checked_in_the_first_message() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let mut without = init();
    without.as_object_mut().expect("one").remove("apiKeySource");
    for first in [
        init_with("apiKeySource", json!("ANTHROPIC_API_KEY")),
        without,
    ] {
        // It says so before it has anything. So nothing was sent and nothing counts.
        stand.set_up(json!({"head_start_ms": 60_000}));
        let mut says = vec![first.clone(), json!(READ), begins(), piece("Canary")];
        says.extend(ends("Canary"));
        stand.reply(says);
        let counted = stand.counted();
        let asked = inputs(&stand).len();
        assert_eq!(stand.held(&room.session, "Hello."), "plan_pays_by_key");
        assert_eq!(
            last(&mut stand, &room.session),
            "agent: - (interrupted: plan_pays_by_key)"
        );
        assert_eq!((stand.counted(), inputs(&stand).len()), (counted, asked));
        stand.stop(&room.session);

        // It had the conversation by then. So a key may have paid, and the row does
        // not say that the plan did.
        stand.set_up(json!({}));
        let mut says = vec![json!(READ), first, begins(), piece("Canary")];
        says.extend(ends("Canary"));
        stand.reply(says);
        assert_eq!(stand.held(&room.session, "Hello."), "plan_paid_by_key");
        assert_eq!(
            last(&mut stand, &room.session),
            "agent: - (interrupted: plan_paid_by_key)"
        );
        let books = stand.app.query(BOOKS);
        assert_eq!(books.last().expect("one")[..3], [PLAN, "unknown", "null"]);
        let message = stand.app.page(&room.session)["messages"]
            .as_array()
            .expect("a list")
            .last()
            .expect("one")
            .clone();
        assert_eq!(
            message["cost"],
            json!({"micro_usd": null, "basis": "unknown"})
        );
        stand.stop(&room.session);
    }
}

/// It was told to have nothing. If it has something all the same, nobody knows what
/// else is different.
#[test]
fn what_the_program_says_it_has_is_nothing() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let server = json!([{"name": "canary", "status": "connected"}]);
    let hook = json!({"type": "system", "subtype": "hook_started", "hook_name": "canary"});
    for bad in [
        vec![init_with("tools", json!(["Read"]))],
        vec![init_with("mcp_servers", server)],
        vec![init_with("plugins", json!([{"name": "canary"}]))],
        vec![init_with("permissionMode", json!("bypassPermissions"))],
        vec![hook, init()],
    ] {
        let mut says = vec![json!(READ)];
        says.extend(bad);
        says.extend([begins(), piece("Canary")]);
        says.extend(ends("Canary"));
        stand.reply(says);
        assert_eq!(stand.held(&room.session, "Hello."), "plan_tool_not_clean");
        assert_eq!(
            last(&mut stand, &room.session),
            "agent: - (interrupted: plan_tool_not_clean)"
        );
        stand.stop(&room.session);
    }
}

/// No tool runs, and nothing but the conversation is ever sent to it.
#[test]
fn no_tools_and_no_input_back() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let asks = json!({"type": "control_request", "request_id": "r",
                      "request": {"subtype": "can_use_tool", "tool_name": "Read"}});
    for bad in [wants_a_tool(), asks] {
        // Whatever comes after the conversation would be written down as well.
        let mut says = good_with("Let me look.", [bad]);
        says.insert(5, json!("@sh /bin/cat >>\"$say/inputs\"; exit 0"));
        stand.reply(says);
        stand.talk(&room.session, "Hello.");
        assert_eq!(
            last(&mut stand, &room.session),
            "agent: Let me look. (interrupted: bad_response)"
        );
    }
    stand.wait_for_the_end_of_all();
    assert_eq!((inputs(&stand).len(), stand.answered()), (2, 2));
}

/// An option that it does not know ends it before it reads anything. Nobody tries
/// with one less, and the reply does not count.
#[test]
fn a_refused_flag_is_not_left_out() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let flags = ARGUMENTS.lines().map(|it| it.trim_matches(['[', ']']));
    let flags: Vec<_> = flags.filter(|it| it.starts_with('-')).collect();
    assert!(flags.len() > 15);
    for (at, flag) in flags.iter().enumerate() {
        stand.say("refuses", flag);
        let code = stand.held(&room.session, "Hello.");
        assert_eq!(code, "plan_tool_unfit", "{flag}");
        assert_eq!((stand.answered(), stand.counted()), (at + 1, 0), "{flag}");
        stand.stop(&room.session);
    }
    // The same end is another matter where an organization has its own servers.
    let servers = stand.path("managed-mcp.json");
    fs::write(&servers, "{}").expect("writes");
    stand.set_up(json!({ "organization": servers }));
    let code = stand.held(&room.session, "Hello.");
    assert_eq!(code, "plan_tool_not_allowed");
    assert_eq!((stand.answered(), stand.counted()), (flags.len() + 1, 0));
    stand.stop(&room.session);

    stand.forget("refuses");
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    assert_eq!(last(&mut stand, &room.session), "agent: Yes.");
}

/// Its own words are not the agent's, and only a good end is one.
#[test]
fn only_a_finished_answer_is_text() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let half = |more: Vec<Value>| {
        let mut all = vec![init(), json!(READ), begins(), piece("Half")];
        all.extend(more);
        all
    };
    let with_code = |code: &str| {
        let mut all = good("Half");
        all.push(json!(format!("@sh exit {code}")));
        all
    };
    let own = json!({
        "type": "assistant", "parent_tool_use_id": null, "error": "server_error",
        "message": {"model": "<synthetic>", "content": [{"type": "text", "text": "Canary"}]},
    });
    let mut failed = result();
    failed["is_error"] = json!(true);
    failed["result"] = json!("Canary");
    failed["api_error_status"] = json!(503);
    let mut subagent = piece("Canary");
    subagent["parent_tool_use_id"] = json!("t");
    for (says, end) in [
        (with_code("0"), ""),
        (with_code("1"), " (interrupted: interrupted)"),
        (
            half(vec![json!("@sh exit 0")]),
            " (interrupted: interrupted)",
        ),
        (half(vec![subagent]), " (interrupted: bad_response)"),
        (half(vec![begins()]), " (interrupted: bad_response)"),
        (half(vec![json!("canary")]), " (interrupted: bad_response)"),
        (half(vec![own, failed]), " (interrupted: provider_failed)"),
    ] {
        stand.reply(says);
        stand.talk(&room.session, "Hello.");
        assert_eq!(last(&mut stand, &room.session), format!("agent: Half{end}"));
    }
    // A result inside of what the agent says is a text.
    let forged = format!("\n{}\n", result());
    stand.reply(good(&forged));
    stand.talk(&room.session, "Hello.");
    let end = last(&mut stand, &room.session);
    assert!(end.contains("total_cost_usd") && !end.contains("interrupted"));
}

/// The folder of the project has settings, a server and a text for the program. It
/// works somewhere else, is told to load nothing of the kind, and hears nothing of
/// that folder.
#[test]
fn user_settings_do_not_load() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    let folder = room.dir.path().canonicalize().expect("exists");
    let own = folder.join(".claude");
    fs::create_dir(&own).expect("creates");
    let hook = json!({"hooks": {"SessionStart": [{"hooks": [
        {"type": "command", "command": "echo canary-of-the-project"},
    ]}]}});
    fs::write(own.join("settings.json"), hook.to_string()).expect("writes");
    let server = json!({"mcpServers": {"canary-of-the-project": {"command": "echo"}}});
    fs::write(folder.join(".mcp.json"), server.to_string()).expect("writes");
    fs::write(folder.join("CLAUDE.md"), "canary-of-the-project").expect("writes");
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    let path = folder.to_str().expect("UTF-8");
    for name in ["args", "env.reply", "folder", "inputs", "system"] {
        let text = fs::read_to_string(stand.says(name)).expect("is there");
        assert!(!text.contains("canary-of-the-project"), "{name}");
        assert!(!text.contains(path), "{name}");
    }
    let flags = lines(&stand.says("args"));
    for needed in [
        &["[--setting-sources]", "[]"][..],
        &["[--tools]", "[]"],
        &["[--strict-mcp-config]"],
        &["[--disable-slash-commands]"],
        &["[--safe-mode]"],
    ] {
        assert!(
            flags.windows(needed.len()).any(|it| it == needed),
            "{flags:?}"
        );
    }
}

/// A recap and the test of a provider are asked by the same program, and are held
/// by the same rules.
#[test]
fn a_draft_and_a_test_go_the_same_way() {
    let mut stand = Stand::new();
    let room = stand.room(&["ana"]);
    stand.reply(good("Yes."));
    stand.talk(&room.session, "Hello.");
    stand.reply(good("In short: yes."));
    let draft = json!({"session": room.session, "purpose": "recap", "on_plan": true});
    let done = stand.app.call("test.draft", draft.clone());
    assert_eq!(done["text"], "In short: yes.");
    stand.reply(good("Hello."));
    let test = json!({"provider": PLAN, "model": MODEL});
    let done = stand.app.call("provider.test", test.clone());
    assert_eq!(done["problem"], Value::Null);
    assert_eq!((stand.answered(), stand.counted()), (3, 3));
    // Nobody can ask the user something here, so the code is the answer.
    stand.turn(false);
    assert_eq!(stand.app.code("test.draft", draft), "plan_off");
    assert_eq!(stand.app.code("provider.test", test), "plan_off");
    assert_eq!(stand.answered(), 3);
}
