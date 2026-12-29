//! What holds for the whole list, and what is made from it.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::PathBuf;

use super::*;

/// The type of a value for TypeScript.
fn typescript(kind: &SettingType) -> String {
    match kind {
        SettingType::Switch { .. } => "boolean".to_owned(),
        SettingType::Name { names, .. } => {
            let names: Vec<_> = names.iter().map(|name| format!("{name:?}")).collect();
            names.join(" | ")
        }
        // One of the names, or one that this version has never heard of.
        SettingType::Font { names, .. } => {
            let names: Vec<_> = names.iter().map(|name| format!("{name:?}")).collect();
            format!("{} | `{FONT_OF_MAC}${{string}}`", names.join(" | "))
        }
        SettingType::Number { .. } => "number".to_owned(),
        SettingType::Color { .. } => "string".to_owned(),
        SettingType::Text { default, .. } => match default {
            Some(_) => "string".to_owned(),
            None => "string | null".to_owned(),
        },
        SettingType::Model | SettingType::Place { .. } => "string | null".to_owned(),
        SettingType::Hosts { .. } | SettingType::Models { .. } | SettingType::Ids { .. } => {
            "string[]".to_owned()
        }
        SettingType::LastChoices { opens, .. } => {
            let opens: Vec<_> = opens.iter().map(|it| format!("{it:?}")).collect();
            let opens = opens.join(" | ");
            format!("Record<string, {{ opens?: {opens}; prefix?: string; base?: string }}>")
        }
        SettingType::Limit => unreachable!("not read here"),
    }
}

/// Named like the tests that `ts-rs` makes, so that one filter runs all.
#[test]
fn export_bindings_settings() {
    let mut out = String::from(
        "// This file was generated from the Rust crate goober-engine. Do not edit it.\n\
         import type { SettingInfo } from \"./settings.js\";\n\n\
         /** Every setting there is. */\n\
         export const SETTINGS = {\n",
    );
    for spec in SETTINGS {
        let info = serde_json::to_string(&spec.info()).expect("serialize");
        writeln!(out, "{:?}: {info},", spec.key).expect("writes");
    }
    out.push_str(
        "} as const satisfies Record<string, SettingInfo>;\n\n\
         export type SettingKey = keyof typeof SETTINGS;\n\n\
         /** What each of them can be, except the spending limits. Those have methods of their own. */\n\
         export interface SettingValues {\n",
    );
    for spec in SETTINGS.iter().filter(|spec| !spec.is_elsewhere()) {
        writeln!(out, "{:?}: {};", spec.key, typescript(&spec.kind)).expect("writes");
    }
    out.push_str("}\n");
    let dir = std::env::var_os("TS_RS_EXPORT_DIR").expect("set in .cargo/config.toml");
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("create the output directory");
    std::fs::write(dir.join("registry.ts"), out).expect("write registry.ts");
}

/// A row of the table in the documentation.
fn row(spec: &Spec) -> String {
    let value = match &spec.kind {
        SettingType::Switch { .. } => "on or off".to_owned(),
        SettingType::Name { names, .. } => names.join(", "),
        SettingType::Font { names, .. } => {
            format!(
                "{}, or `{FONT_OF_MAC}` and the name of a font",
                names.join(", ")
            )
        }
        SettingType::Number { min, max, .. } => format!("{min} to {max}"),
        SettingType::Color { .. } => "`#rrggbb`".to_owned(),
        SettingType::Text { most, lines, .. } => {
            let lines = if *lines { "text" } else { "one line" };
            format!("{lines}, up to {most} characters")
        }
        SettingType::Model => "`provider/model`".to_owned(),
        SettingType::Hosts { most } => format!("up to {most} host names"),
        SettingType::Models { most } => format!("up to {most} ids of models"),
        SettingType::Ids { most } => format!("up to {most} ids"),
        SettingType::LastChoices { opens, most } => format!(
            "for up to {most} repositories: `opens`, which is {}, `prefix` and `base`",
            opens.join(", ")
        ),
        SettingType::Place { screens, things } => {
            let things = things.join(", ");
            format!("{}, or with an id {things}", screens.join(", "))
        }
        SettingType::Limit if spec.key.starts_with("limits.plan.") => {
            "see `limits.get_plan`".to_owned()
        }
        SettingType::Limit => "see `limits.get`".to_owned(),
    };
    let default = match spec.default() {
        Json::Null => "none".to_owned(),
        default => format!("`{default}`"),
    };
    let tools = match spec.tool_access {
        ToolAccess::None => "no",
        ToolAccess::Card => "card",
        ToolAccess::RightAway => "at once",
    };
    let yes = |it: bool| if it { "yes" } else { "no" };
    let (own, undo) = (yes(spec.user_only), yes(spec.undoable));
    format!(
        "| `{}` | {value} | {default} | {tools} | {own} | {undo} |",
        spec.key
    )
}

#[test]
fn settings_in_the_documentation() {
    let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/PROTOCOL.md");
    let docs = std::fs::read_to_string(docs).expect("reads");
    let documented: Vec<_> = docs
        .lines()
        .skip_while(|line| *line != "### Every setting")
        .skip(1)
        .take_while(|line| !line.starts_with('#'))
        .filter(|line| line.starts_with("| `"))
        .collect();
    let rows: Vec<_> = SETTINGS.iter().map(row).collect();
    assert_eq!(
        documented,
        rows,
        "the table has to be:\n{}",
        rows.join("\n")
    );
}

#[test]
fn every_entry_makes_sense() {
    let keys: BTreeSet<_> = SETTINGS.iter().map(|spec| spec.key).collect();
    assert_eq!(keys.len(), SETTINGS.len(), "a key is there twice");
    for spec in SETTINGS {
        let key = spec.key;
        let shape = |it: u8| it.is_ascii_lowercase() || b"._".contains(&it);
        assert!(key.bytes().all(shape), "{key}");
        // Keys of providers are in the Keychain and prices with the chat.
        for word in ["key", "secret", "token", "password", "price"] {
            assert!(!key.contains(word), "{key}");
        }
        let default = spec.default();
        if !default.is_null() {
            let checked = spec.check(&default).expect(key);
            assert_eq!(checked.json(), &default, "{key}");
        }
        if spec.user_only {
            assert_eq!(spec.tool_access, ToolAccess::None, "{key}");
            assert!(!spec.undoable, "{key}");
        }
        if spec.tool_access == ToolAccess::RightAway {
            assert!(spec.undoable, "{key}");
        }
        if spec.tool_access != ToolAccess::None {
            assert!(!spec.is_written(), "{key}");
        }
    }
}

/// Nothing that is not in the list by name gets more than this.
#[test]
fn a_new_setting_is_for_the_user() {
    const NEW: Spec = Spec::new("some.thing", SettingGroup::Look, switch(true));
    assert_eq!(NEW.tool_access, ToolAccess::None);
}

#[test]
fn a_host_is_one_host() {
    let long = |length: usize| "a".repeat(length);
    for good in [
        "example.com",
        "docs.example.com",
        "localhost",
        "127.0.0.1",
        "xn--bcher-kva.example",
        "a-b.example",
        &format!("{}.com", long(63)),
    ] {
        assert!(is_host(good), "{good}");
    }
    for bad in [
        "",
        ".",
        "example.com.",
        ".example.com",
        "a..b",
        "*.example.com",
        "*",
        "Example.com",
        "example.com:443",
        "example.com/path",
        "https://example.com",
        "user@example.com",
        "example.com ",
        "ex ample.com",
        "b\u{fc}cher.example",
        "ex\u{430}mple.com",
        "-a.com",
        "a-.com",
        "a_b.com",
        "[::1]",
        "example.com\n",
        &format!("{}.com", long(64)),
        &[long(60), long(60), long(60), long(60), long(60)].join("."),
    ] {
        assert!(!is_host(bad), "{bad}");
    }
}

#[test]
fn a_colour_is_three_numbers() {
    for (text, read) in [("#1a2b3c", "#1a2b3c"), ("#FFa0B9", "#ffa0b9")] {
        assert_eq!(Rgb::parse(text).expect("a colour").to_string(), read);
    }
    for bad in [
        "",
        "#",
        "1a2b3c",
        "#1a2b3",
        "#1a2b3c4d",
        "#1a2b3g",
        "red",
        "#1a2b3c;",
        "#1a2b\u{e9}",
        "url(x)",
        " #1a2b3c",
    ] {
        assert!(Rgb::parse(bad).is_err(), "{bad}");
    }
}

/// It is written without a click, so no word can come in with it.
#[test]
fn a_place_is_a_screen_or_an_id() {
    let spec = find("ui.last_place").expect("a setting");
    assert_eq!(spec.tool_access, ToolAccess::None);
    assert!(!spec.is_written() && !spec.undoable);
    let id = Id::new();
    for good in ["home", "settings", &format!("session/{id}")] {
        let checked = spec.check(&json!(good)).expect(good);
        assert!(matches!(checked, Checked::Plain(..)), "{good}");
    }
    for bad in [
        "",
        "Home",
        "elsewhere",
        "session",
        "session/",
        "session/payment-step",
        &format!("home/{id}"),
        &format!("session/{id}/thread"),
        &format!("note/{id}"),
        &format!("session/{id} "),
    ] {
        let refused = spec.check(&json!(bad)).expect_err(bad);
        assert_eq!(refused.code(), "setting_out_of_range", "{bad}");
    }
}

#[test]
fn a_model_names_its_provider() {
    let spec = find("assistant.model").expect("a setting");
    for good in [
        "anthropic/claude-opus-5",
        "fireworks/accounts/fireworks/models/x",
    ] {
        assert!(spec.check(&json!(good)).is_ok(), "{good}");
    }
    for bad in [
        "claude-opus-5",
        "nobody/claude-opus-5",
        "anthropic/",
        "anthropic/sk-ant-not-a-real-key",
        "sk-ant-not/a-real-key",
        "anthropic/two words",
        "anthropic/",
        "",
    ] {
        let refused = spec.check(&json!(bad)).expect_err(bad);
        assert_eq!(refused.code(), "setting_out_of_range", "{bad}");
    }
}
