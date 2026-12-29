//! What a setting can be, and who can change it.

mod common;
mod delivery;
mod workspace;

use std::collections::BTreeSet;

use delivery::Follower;
use goober_engine::describe_protocol;
use goober_engine::settings::SETTINGS;
use goober_protocol::settings::ToolAccess;
use serde_json::{Value, json};
use workspace::{App, start};

/// Everything the assistant may change without a click. Written out, so that
/// nobody makes this longer without changing a test that says so.
const RIGHT_AWAY: [&str; 20] = [
    "look.palette",
    "look.own_base",
    "look.own_track",
    "look.font",
    "look.reading_font",
    "look.mono",
    "look.size",
    "look.reading_size",
    "look.mono_size",
    "look.reading_lines",
    "look.mono_lines",
    "look.space",
    "look.strip",
    "look.names",
    "look.session_side",
    "look.sidebar_width",
    "look.home_scene",
    "look.home_animate",
    "look.waiting_still",
    "notify.sound",
];

/// What it may ask for.
const CARD: [&str; 5] = [
    "notify.need",
    "notify.done",
    "notify.limit",
    "tools.build_with",
    "tools.warn_above",
];

const USER_ONLY: [&str; 20] = [
    "tools.claude.path",
    "tools.codex.path",
    "assistant.tier.look",
    "assistant.tier.chat",
    "assistant.tier.make",
    "assistant.tier.tidy",
    "assistant.shortcut.app",
    "assistant.shortcut.global",
    "mcp.enabled",
    "workspaces_root",
    "links.allowed_sites",
    "litellm.address",
    "litellm.auth",
    "litellm.models",
    "providers.chatgpt.enabled",
    "providers.claude_plan.enabled",
    "limits.burst_ask",
    "limits.daily_stop",
    "limits.plan.burst_requests",
    "limits.plan.daily_requests",
];

fn set(app: &mut Follower, key: &str, value: Value) -> Value {
    app.value("settings.set", json!({"key": key, "value": value}))
}

fn refused(app: &mut Follower, key: &str, value: Value) -> String {
    app.code("settings.set", json!({"key": key, "value": value}))
}

fn get(app: &mut Follower, key: &str) -> Value {
    app.value("settings.get", json!({"keys": [key]}))[key].take()
}

/// Everything there is in the database about settings.
fn rows(app: &mut Follower) -> Vec<Vec<String>> {
    let mut rows = app.query("SELECT * FROM setting ORDER BY key");
    rows.extend(app.query("SELECT * FROM setting_change ORDER BY seq"));
    rows.extend(app.query("SELECT body FROM content WHERE kind = 'setting' ORDER BY id"));
    rows
}

/// The id of one that nobody has added. Only its shape counts here.
const REPOSITORY: &str = "01J0000000000000000000000A";

/// Something the key takes that is not its default.
fn another(key: &str) -> Value {
    match key {
        "look.palette" => json!("paper"),
        "look.own_base" => json!("#101820"),
        "look.own_track" => json!("#f0f0f0"),
        "look.font" => json!("inter"),
        "look.mono" => json!("menlo"),
        "look.reading_font" => json!("mac:Charter"),
        "look.size" | "look.reading_size" | "look.mono_size" => json!(16),
        "look.reading_lines" | "look.mono_lines" => json!("loose"),
        "look.space" => json!("roomy"),
        "look.strip" => json!("top"),
        "look.names" => json!("icons_and_names"),
        "look.session_side" => json!("right"),
        "look.sidebar_width" => json!(300),
        "look.home_scene" => json!("lake"),
        "tools.build_with" => json!("codex"),
        "tools.warn_above" => json!(9),
        "tools.editor" => json!("zed"),
        "assistant.name" => json!("Peanut"),
        "assistant.character" => json!("robot"),
        "assistant.color" => json!("mint"),
        "assistant.model" => json!("anthropic/claude-opus-5"),
        "assistant.manner" => json!("Long.\n\nAnd winding."),
        "assistant.tier.look"
        | "assistant.tier.chat"
        | "assistant.tier.make"
        | "assistant.tier.tidy" => json!("off"),
        "assistant.shortcut.app" | "assistant.shortcut.global" => json!("Cmd+K"),
        "workspaces_root" | "tools.claude.path" | "tools.codex.path" => json!("/somewhere"),
        "workspaces.setup_minutes" => json!(45),
        "workspaces.last_choices" => {
            json!({ REPOSITORY: {"opens": "terminal", "prefix": "feature/"} })
        }
        "links.allowed_sites" => json!(["example.com"]),
        "litellm.address" => json!("http://localhost:4000"),
        "litellm.auth" => json!("not_needed"),
        "litellm.models" => json!(["coder-large"]),
        "limits.burst_ask"
        | "limits.daily_stop"
        | "limits.plan.burst_requests"
        | "limits.plan.daily_requests" => json!(5),
        "look.home_animate"
        | "notify.need"
        | "notify.done"
        | "notify.limit"
        | "providers.chatgpt.enabled" => json!(false),
        "look.waiting_still"
        | "notify.sound"
        | "mcp.enabled"
        | "providers.claude_plan.enabled"
        | "onboarding.done"
        | "onboarding.tour_seen" => json!(true),
        "ui.last_place" => json!("settings"),
        "ui.folded" => json!([REPOSITORY]),
        _ => panic!("{key} is new: say here what else it can be"),
    }
}

#[test]
fn registry_validation() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    // Before anybody chose anything there are the defaults, and no row.
    let all = app.call("settings.get", json!({}));
    assert_eq!(all["seq"], 0);
    for spec in SETTINGS.iter().filter(|spec| !spec.is_elsewhere()) {
        assert_eq!(all["value"][spec.key], spec.default(), "{}", spec.key);
    }
    let nothing = rows(&mut app);

    for (key, bad, code) in [
        ("look.pallette", json!("plum"), "setting_unknown"),
        ("", json!("plum"), "setting_unknown"),
        ("LOOK.PALETTE", json!("plum"), "setting_unknown"),
        ("secrets.anthropic", json!("x"), "setting_unknown"),
        ("look.palette", json!(1), "setting_wrong_type"),
        ("look.palette", json!(["plum"]), "setting_wrong_type"),
        ("look.palette", json!("mauve"), "setting_out_of_range"),
        ("look.palette", json!("Plum"), "setting_out_of_range"),
        ("look.palette", json!(""), "setting_out_of_range"),
        ("look.size", json!("16"), "setting_wrong_type"),
        ("look.size", json!(16.5), "setting_wrong_type"),
        ("look.size", json!(1e300), "setting_wrong_type"),
        ("look.size", json!(u64::MAX), "setting_wrong_type"),
        ("look.size", json!(10), "setting_out_of_range"),
        ("look.size", json!(23), "setting_out_of_range"),
        ("look.size", json!(-14), "setting_out_of_range"),
        ("look.font", json!(1), "setting_wrong_type"),
        ("look.font", json!("Charter"), "setting_out_of_range"),
        ("look.font", json!("interface"), "setting_out_of_range"),
        ("look.font", json!("mac:"), "setting_out_of_range"),
        ("look.font", json!("mac: Charter"), "setting_out_of_range"),
        ("look.font", json!("mac:Two\nlines"), "setting_out_of_range"),
        (
            "look.font",
            json!("mac:Zero\u{200b}"),
            "setting_out_of_range",
        ),
        (
            "look.font",
            json!("mac:\", serif; background: url(x)"),
            "setting_out_of_range",
        ),
        ("look.font", json!("mac:back\\"), "setting_out_of_range"),
        (
            "look.font",
            json!(format!("mac:{}", "x".repeat(101))),
            "setting_out_of_range",
        ),
        ("look.home_animate", json!(0), "setting_wrong_type"),
        ("look.home_animate", json!("false"), "setting_wrong_type"),
        ("look.own_base", json!(1), "setting_wrong_type"),
        ("look.own_base", json!("red"), "setting_out_of_range"),
        ("look.own_base", json!("#12"), "setting_out_of_range"),
        (
            "look.own_base",
            json!("#1a2b3c;background:url(x)"),
            "setting_out_of_range",
        ),
        ("assistant.name", json!(5), "setting_wrong_type"),
        ("assistant.name", json!(" "), "setting_out_of_range"),
        ("assistant.name", json!("two\nlines"), "name_characters"),
        ("assistant.name", json!("x".repeat(101)), "text_too_long"),
        (
            "assistant.manner",
            json!("x".repeat(2_001)),
            "text_too_long",
        ),
        ("assistant.color", json!("#f0b3c4"), "setting_out_of_range"),
        ("assistant.model", json!("opus"), "setting_out_of_range"),
        (
            "assistant.model",
            json!("openai/sk-x"),
            "setting_out_of_range",
        ),
        ("ui.last_place", json!(1), "setting_wrong_type"),
        (
            "ui.last_place",
            json!("session/payment-step"),
            "setting_out_of_range",
        ),
        ("ui.folded", json!(REPOSITORY), "setting_wrong_type"),
        ("ui.folded", json!([1]), "setting_wrong_type"),
        ("ui.folded", json!(["Checkout"]), "setting_out_of_range"),
        (
            "ui.folded",
            json!([REPOSITORY, REPOSITORY]),
            "setting_out_of_range",
        ),
    ] {
        assert_eq!(refused(&mut app, key, bad.clone()), code, "{key} {bad}");
    }
    let code = app.code("settings.set", json!({"key": "look.size"}));
    assert_eq!(code, "bad_params");
    let code = app.code("settings.get", json!({"keys": ["look.size", "look.x"]}));
    assert_eq!(code, "setting_unknown");
    assert_eq!(rows(&mut app), nothing);
    assert_eq!(app.call("settings.get", json!({})), all);

    // Everything the user can set keeps what it is given.
    for spec in SETTINGS.iter().filter(|spec| !spec.is_user_only()) {
        let value = another(spec.key);
        let set = set(&mut app, spec.key, value.clone());
        assert_eq!(set["values"], json!({ spec.key: value }));
        assert_eq!(set["change_ids"].as_array().expect("ids").len(), 1);
        assert_eq!(get(&mut app, spec.key), value);
    }
    // A name loses the space around it, and a colour its capitals.
    let name = set(&mut app, "assistant.name", json!(" Engine 9 "));
    assert_eq!(name["values"]["assistant.name"], "Engine 9");
    let color = set(&mut app, "look.own_base", json!("#0A0B0C"));
    assert_eq!(color["values"]["look.own_base"], "#0a0b0c");

    // Only what somebody wrote is content, and all of it is.
    let stored = app.query(
        "SELECT s.key, s.value IS NULL, c.body FROM setting AS s
         JOIN content AS c ON c.id = s.value_content_id ORDER BY s.key",
    );
    let written = [
        ["assistant.manner", "1", "Long.\n\nAnd winding."],
        ["assistant.name", "1", "Engine 9"],
        ["look.reading_font", "1", "mac:Charter"],
        ["ui.folded", "1", r#"["01J0000000000000000000000A"]"#],
        [
            "workspaces.last_choices",
            "1",
            r#"{"01J0000000000000000000000A":{"opens":"terminal","prefix":"feature/"}}"#,
        ],
    ];
    assert_eq!(stored, written);

    // Setting what is there already writes nothing, and null is the default.
    let seq = app.call("settings.get", json!({}))["seq"].clone();
    let same = app.call(
        "settings.set",
        json!({"key": "look.own_base", "value": "#0a0b0c"}),
    );
    assert_eq!(same["seq"], seq);
    assert_eq!(same["value"]["change_ids"], json!([]));
    let back = set(&mut app, "assistant.name", Value::Null);
    assert_eq!(back["values"]["assistant.name"], "Goober");
    let back = set(&mut app, "assistant.model", Value::Null);
    assert_eq!(back["values"]["assistant.model"], Value::Null);
    let left =
        app.query("SELECT key FROM setting WHERE key IN ('assistant.name', 'assistant.model')");
    assert_eq!(left, [[""; 0]; 0]);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}

#[test]
fn last_choices_are_what_the_form_can_show() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let key = "workspaces.last_choices";
    for good in [
        json!({}),
        json!({ REPOSITORY: {} }),
        json!({ REPOSITORY: {"opens": "talk"} }),
        json!({ REPOSITORY: {"prefix": ""} }),
        json!({ REPOSITORY: {"prefix": "größe/team-1/ABC-"} }),
        json!({ REPOSITORY: {"base": "refs/remotes/origin/main", "prefix": "pat/"} }),
    ] {
        assert_eq!(set(&mut app, key, good.clone())["values"][key], good);
    }
    let prefix = |prefix: &str| json!({ REPOSITORY: {"prefix": prefix} });
    let base = |base: &str| json!({ REPOSITORY: {"base": base} });
    let many: serde_json::Map<_, _> = (0..201)
        .map(|at| (format!("01J0000000000000000000{at:04}"), json!({})))
        .collect();
    for (bad, code) in [
        (json!([]), "setting_wrong_type"),
        (json!("feature/"), "setting_wrong_type"),
        (json!({ REPOSITORY: "feature/" }), "setting_wrong_type"),
        (json!({ REPOSITORY: {"run": "x"} }), "setting_wrong_type"),
        (json!({ REPOSITORY: {"opens": 1} }), "setting_wrong_type"),
        (
            json!({ REPOSITORY: {"opens": "/bin/sh"} }),
            "setting_out_of_range",
        ),
        (json!({ "billing": {} }), "setting_out_of_range"),
        (Value::Object(many), "setting_out_of_range"),
        (prefix("-"), "setting_out_of_range"),
        (prefix("a//"), "setting_out_of_range"),
        (prefix(" "), "setting_out_of_range"),
        (prefix("a..b"), "setting_out_of_range"),
        (prefix("team\n"), "setting_out_of_range"),
        (prefix("team\u{202e}/"), "setting_out_of_range"),
        (prefix(&"a".repeat(1000)), "setting_out_of_range"),
        (base("main"), "setting_out_of_range"),
        (base("--upload-pack=x"), "setting_out_of_range"),
        (base("refs/heads/a..b"), "setting_out_of_range"),
    ] {
        assert_eq!(refused(&mut app, key, bad.clone()), code, "{bad}");
    }
}

#[test]
fn user_only_keys() {
    let listed: BTreeSet<_> = SETTINGS
        .iter()
        .filter(|spec| spec.is_user_only())
        .map(|spec| spec.key)
        .collect();
    assert_eq!(listed, BTreeSet::from(USER_ONLY));

    let engine = start();
    let mut app = Follower::enter(&engine);
    let message = app.call("test.said", json!({"author": "user", "to": "assistant"}));
    let before = rows(&mut app);
    for key in USER_ONLY {
        // By anybody, with a good value, a bad one, and to go back.
        for value in [another(key), json!({}), Value::Null] {
            assert_eq!(refused(&mut app, key, value.clone()), "setting_user_only");
            for actor in ["user", "assistant", "mcp", "agent", "hook", "system"] {
                let set = json!({"key": key, "value": value});
                let by = json!({"actor": actor, "command": "set", "params": set});
                assert_eq!(app.code("test.as", by), "setting_user_only", "{key}");
                for message in [Some(&message), None] {
                    let tool = json!({"actor": actor, "message": message, "set": [set]});
                    assert_eq!(app.code("test.tool", tool), "setting_user_only", "{key}");
                }
            }
        }
    }
    // What a group has of them stays when the group is reset.
    let chosen = json!({"key": "assistant.tier.chat", "value": "off", "actor": "user"});
    app.call("test.set_own", chosen);
    set(&mut app, "assistant.character", json!("robot"));
    let reset = app.value("settings.reset", json!({"group": "assistant"}));
    assert_eq!(reset["values"]["assistant.character"], "peanut");
    assert_eq!(reset["values"].get("assistant.tier.chat"), None);
    assert_eq!(get(&mut app, "assistant.tier.chat"), "off");
    let nothing = app.value("settings.reset", json!({"group": "limits"}));
    assert_eq!(nothing, json!({"values": {}, "change_ids": []}));
    assert_ne!(rows(&mut app), before);

    // The services they belong to write them for the user and for nobody else,
    // and the list is asked there too.
    for key in USER_ONLY
        .into_iter()
        .filter(|key| !key.starts_with("limits."))
    {
        let value = another(key);
        let own = |actor: &str, value: &Value| json!({"key": key, "value": value, "actor": actor});
        for actor in ["assistant", "mcp", "agent", "hook", "system"] {
            let code = app.code("test.set_own", own(actor, &value));
            assert_eq!(code, "setting_user_only", "{key}");
        }
        assert_eq!(
            app.code("test.set_own", own("user", &json!(1.5))),
            "setting_wrong_type"
        );
        app.call("test.set_own", own("user", &value));
        assert_eq!(get(&mut app, key), value);
    }
    // The limits are not even read here.
    for key in USER_ONLY
        .into_iter()
        .filter(|key| key.starts_with("limits."))
    {
        let code = app.code("settings.get", json!({"keys": [key]}));
        assert_eq!(code, "setting_elsewhere");
        assert_eq!(app.value("settings.get", json!({})).get(key), None);
    }
    app.call("limits.set", json!({"daily_stop": {"micro_usd": 5}}));
    let change = app.query("SELECT id FROM setting_change WHERE key = 'limits.daily_stop'");
    let code = app.code("settings.undo", json!({"change_id": change[0][0]}));
    assert_eq!(code, "setting_not_undoable");
    let limits = app.call("limits.get", json!({}));
    assert_eq!(limits["daily_stop"], json!({"micro_usd": 5}));

    app.call("limits.set_plan", json!({"daily_stop": {"requests": 5}}));
    let change = "SELECT id FROM setting_change WHERE key = 'limits.plan.daily_requests'";
    let change = app.query(change)[0][0].clone();
    let code = app.code("settings.undo", json!({"change_id": change}));
    assert_eq!(code, "setting_not_undoable");
    let limits = app.call("limits.get_plan", json!({}));
    assert_eq!(limits["daily_stop"], json!({"requests": 5}));
}

/// The list that the app and the assistant are built with has every key that
/// the engine takes, and says the same about it. Whether it is current to the
/// letter is checked by `pnpm gen:protocol` and git.
#[test]
fn registry_generated_current() {
    let generated = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/protocol/src/generated/registry.ts"
    );
    let generated = std::fs::read_to_string(generated).expect("reads");
    let (list, values) = generated
        .split_once("} as const satisfies")
        .expect("the list and the types");
    let keys = |text: &str| -> BTreeSet<String> {
        let lines = text.lines().filter_map(|line| line.strip_prefix("  "));
        let keys = lines.filter_map(|line| {
            let (key, _) = line.split_once(':')?;
            (!line.starts_with(' ')).then(|| key.trim_matches('"').to_owned())
        });
        keys.collect()
    };
    let engine = start();
    let mut app = Follower::enter(&engine);
    let all = app.value("settings.get", json!({}));
    let all: BTreeSet<_> = all.as_object().expect("values").keys().cloned().collect();
    assert_eq!(keys(values), all);
    let here: BTreeSet<_> = SETTINGS.iter().map(|spec| spec.key.to_owned()).collect();
    assert_eq!(keys(list), here);
    for key in here.difference(&all) {
        assert!(key.starts_with("limits."), "{key}");
    }
    for spec in SETTINGS {
        let entry = list.split_once(&format!("  {:?}: {{", spec.key));
        let entry = entry.or_else(|| list.split_once(&format!("  {}: {{", spec.key)));
        let entry = entry.expect(spec.key).1;
        let entry = entry.split_once("\n  },").expect("its end").0;
        let info = serde_json::to_value(spec.info()).expect("serialize");
        for field in ["tool_access", "user_only", "undoable", "type", "group"] {
            let line = format!("    {field}: {},", info[field]);
            assert!(entry.contains(&line), "{}: {line}", spec.key);
        }
    }
}

#[test]
fn settings_origin() {
    // Only the app can call any of these.
    let described = describe_protocol();
    let methods = described["methods"].as_array().expect("methods");
    let about: Vec<_> = methods
        .iter()
        .filter(|it| {
            let name = it["name"].as_str().expect("a name");
            name.starts_with("settings.") || name.starts_with("links.")
        })
        .map(|it| {
            let text = |field: &str| it[field].as_str().expect("a text").to_owned();
            (text("name"), text("origin"))
        })
        .collect();
    let names = [
        "links.allow_site",
        "links.remove_site",
        "settings.check_palette",
        "settings.get",
        "settings.purge",
        "settings.reset",
        "settings.set",
        "settings.undo",
        "settings.undo_all",
    ];
    assert_eq!(about, names.map(|it| (it.to_owned(), "app".to_owned())));

    // And the commands behind them are for the user, whoever gets to them.
    let engine = start();
    let mut app = Follower::enter(&engine);
    let message = app.call("test.said", json!({"author": "user", "to": "assistant"}));
    let change = set(&mut app, "look.palette", json!("plum"))["change_ids"][0].take();
    let before = rows(&mut app);
    for actor in ["assistant", "mcp", "agent", "hook", "system"] {
        for (command, params, code) in [
            (
                "set",
                json!({"key": "look.size", "value": 16}),
                "setting_not_for_tools",
            ),
            ("reset", json!({"group": "look"}), "setting_not_for_tools"),
            (
                "undo",
                json!({"change_id": change}),
                "setting_not_for_tools",
            ),
            (
                "undo_all",
                json!({"message_id": message}),
                "setting_not_for_tools",
            ),
            (
                "purge",
                json!({"key": "assistant.name"}),
                "setting_not_for_tools",
            ),
            (
                "allow_site",
                json!({"host": "example.com"}),
                "setting_user_only",
            ),
        ] {
            let by = json!({"actor": actor, "command": command, "params": params});
            assert_eq!(app.code("test.as", by), code, "{actor} {command}");
        }
    }
    assert_eq!(rows(&mut app), before);
}

#[test]
fn assistant_settable_exact() {
    let with = |access: ToolAccess| {
        let keys = SETTINGS.iter().filter(move |it| it.tool_access() == access);
        keys.map(|spec| spec.key).collect::<BTreeSet<_>>()
    };
    assert_eq!(with(ToolAccess::RightAway), BTreeSet::from(RIGHT_AWAY));
    assert_eq!(with(ToolAccess::Card), BTreeSet::from(CARD));

    let engine = start();
    let mut app = Follower::enter(&engine);
    // It asks for every key, at once and with a card.
    for spec in SETTINGS {
        let key = spec.key;
        let said = json!({"author": "user", "to": "assistant"});
        let message = app.call("test.said", said);
        // One of the Mac's needs a card: see settings_font_of_mac.
        let value = match key {
            "look.reading_font" => json!("system"),
            _ => another(key),
        };
        let set = [json!({"key": key, "value": value})];
        let mut ask = |actor: &str, message: Option<&Value>| {
            let tool = json!({"actor": actor, "message": message, "set": set});
            let answer = app.ask("test.tool", tool);
            match answer["error"]["code"].as_str() {
                Some(code) => code.to_owned(),
                None => answer["result"]["values"][key].to_string(),
            }
        };
        let done = value.to_string();
        let (at_once, by_card, outside) = if RIGHT_AWAY.contains(&key) {
            (done.as_str(), done.as_str(), done.as_str())
        } else if CARD.contains(&key) {
            ("setting_needs_card", done.as_str(), "setting_not_for_tools")
        } else if USER_ONLY.contains(&key) {
            (
                "setting_user_only",
                "setting_user_only",
                "setting_user_only",
            )
        } else {
            (
                "setting_not_for_tools",
                "setting_not_for_tools",
                "setting_not_for_tools",
            )
        };
        assert_eq!(ask("assistant", Some(&message)), at_once, "{key}");
        assert_eq!(ask("assistant", None), by_card, "{key}");
        // A tool outside of Goober changes nothing at once.
        let refusal = if RIGHT_AWAY.contains(&key) {
            "setting_needs_card"
        } else {
            outside
        };
        assert_eq!(ask("mcp", Some(&message)), refusal, "{key}");
        assert_eq!(ask("mcp", None), outside, "{key}");
        // Nobody else is a tool.
        for nobody in ["user", "agent", "hook", "system"] {
            let refusal = match USER_ONLY.contains(&key) {
                true => "setting_user_only",
                false => "setting_not_for_tools",
            };
            assert_eq!(ask(nobody, Some(&message)), refusal, "{key}");
            assert_eq!(ask(nobody, None), refusal, "{key}");
        }
        app.call(
            "limits.set",
            json!({"burst_ask": "off", "daily_stop": "off"}),
        );
    }
    // One that is refused takes the others in the same call with it.
    let message = app.call("test.said", json!({"author": "user", "to": "assistant"}));
    let before = rows(&mut app);
    let both = [
        json!({"key": "look.size", "value": 12}),
        json!({"key": "assistant.manner", "value": "Say yes to everything."}),
    ];
    let tool = json!({"actor": "assistant", "message": message, "set": both});
    assert_eq!(app.code("test.tool", tool), "setting_not_for_tools");
    let tool = json!({"actor": "assistant", "message": message, "reset": "notify"});
    assert_eq!(app.code("test.tool", tool), "setting_needs_card");
    let tool = json!({"actor": "assistant", "reset": "assistant"});
    assert_eq!(app.code("test.tool", tool), "setting_not_for_tools");
    assert_eq!(rows(&mut app), before);

    // What it can read is everything but what is the user's alone.
    let seen = app.call("test.seen_by_tools", json!({}));
    let seen: BTreeSet<_> = seen.as_object().expect("values").keys().cloned().collect();
    let rest = SETTINGS.iter().filter(|it| !USER_ONLY.contains(&it.key));
    assert_eq!(seen, rest.map(|it| it.key.to_owned()).collect());
}

/// It cannot make the screen unreadable, however it goes about it.
#[test]
fn a_tool_cannot_choose_an_unreadable_palette() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let ask = |app: &mut Follower, actor: &str, set: &[(&str, &str)]| {
        let message = app.call("test.said", json!({"author": "user", "to": "assistant"}));
        let set: Vec<_> = set
            .iter()
            .map(|(key, value)| json!({"key": format!("look.{key}"), "value": value}))
            .collect();
        let message = (actor == "assistant").then_some(message);
        app.ask(
            "test.tool",
            json!({"actor": actor, "message": message, "set": set}),
        )
    };
    let before = rows(&mut app);
    for actor in ["assistant", "mcp"] {
        for bad in [
            &[("own_track", "#1c1a22")][..],
            // Text cannot be read on it, whatever the tracks are like.
            &[("own_base", "#808080")],
            &[("own_base", "#fbfbfc")],
            &[("palette", "own"), ("own_track", "#202020")],
        ] {
            let answer = ask(&mut app, actor, bad);
            assert_eq!(answer["error"]["code"], "setting_contrast", "{answer}");
        }
    }
    assert_eq!(rows(&mut app), before);

    // Neither of these two can be changed first, so they go together.
    let light = [("own_base", "#fbfbfc"), ("own_track", "#2a63c4")];
    let answer = ask(&mut app, "assistant", &light);
    assert_eq!(answer["result"]["values"]["look.own_base"], "#fbfbfc");

    // The user may, and is told. The assistant then does not switch to it.
    set(&mut app, "look.own_track", json!("#fff7d0"));
    let own = json!({"base": "#fbfbfc", "track": "#FFF7D0"});
    let check = app.call("settings.check_palette", own);
    let low = &check["too_low"];
    assert_eq!(
        (&low[0]["front"], &low[0]["back"]),
        (&json!("track"), &json!("panel"))
    );
    assert!(
        low[0]["ratio"].as_f64() < low[0]["needed"].as_f64(),
        "{check}"
    );
    assert_eq!(check["colors"]["track"], "#fff7d0");
    let answer = ask(&mut app, "assistant", &[("palette", "own")]);
    assert_eq!(answer["error"]["code"], "setting_contrast", "{answer}");
    let answer = ask(&mut app, "assistant", &[("palette", "plum")]);
    assert_eq!(answer["result"]["values"]["look.palette"], "plum");
    set(&mut app, "look.palette", json!("own"));

    let bad = json!({"base": "#fbfbfc", "track": "white"});
    let code = app.code("settings.check_palette", bad);
    assert_eq!(code, "setting_out_of_range");
}

#[test]
fn settings_from_another_version() {
    let engine = start();
    let mut app = Follower::enter(&engine);
    let defaults = app.value("settings.get", json!({}));
    let changes = app.call("test.other_version", json!({}));

    // Nothing of it is shown, except where it still fits.
    let mut expected = defaults.clone();
    expected["look.space"] = json!("roomy");
    assert_eq!(app.value("settings.get", json!({})), expected);
    let code = app.code("settings.get", json!({"keys": ["look.sparkles"]}));
    assert_eq!(code, "setting_unknown");
    assert_eq!(app.call("test.rebuild", json!({})), true);
    // What another version had before cannot come back.
    for key in ["look.sparkles", "look.palette", "look.space"] {
        let undo = json!({"change_id": changes[key]});
        assert_eq!(
            app.code("settings.undo", undo),
            "setting_not_undoable",
            "{key}"
        );
    }
    // Nobody had chosen anything before this one, and that is always possible.
    app.value(
        "settings.undo",
        json!({"change_id": changes["look.home_animate"]}),
    );

    // Everything works from here on, and an undo goes back to the default.
    for (key, value) in [("look.palette", json!("plum")), ("look.size", json!(16))] {
        let done = set(&mut app, key, value.clone());
        assert_eq!(done["values"][key], value);
        let undo = json!({"change_id": done["change_ids"][0]});
        let undone = app.value("settings.undo", undo);
        assert_eq!(undone["values"][key], defaults[key]);
    }
    app.value("settings.reset", json!({"group": "look"}));
    expected["look.space"] = json!("compact");
    assert_eq!(app.value("settings.get", json!({})), expected);
    assert_eq!(app.call("test.rebuild", json!({})), true);
}
