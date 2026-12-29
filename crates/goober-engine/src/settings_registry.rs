//! Every setting there is.
//!
//! [`SETTINGS`] is the only place that knows a key, what its value may be, its
//! default and who may change it. The service checks every change against it,
//! `pnpm gen:protocol` writes it out for the app, and a test compares it with
//! the table in `docs/PROTOCOL.md`. So a new setting is one entry here.
//!
//! **Nobody who acts for the user gets at a new setting by accident.**
//! [`Spec::new`] gives no access. [`Spec::card`] and [`Spec::right_away`] give
//! it, and the test `assistant_settable_exact` has the list of keys that may
//! have them. Combinations that make no sense, such as a text that a tool can
//! write, do not compile.
//!
//! **Older and newer databases.** The log has settings that other versions
//! knew. Replaying it stores them as they are and asks nothing of this list.
//! Reading does: what is stored under a key that is not here is ignored, and a
//! value that its type does not allow counts as if nobody had chosen one. So a
//! key can go, and names and ranges can change. Only one thing cannot be
//! noticed, a value that means something else now. A setting that changes its
//! meaning or its type therefore needs a new key, and the old one is not used
//! again.

use std::collections::{BTreeMap, HashSet};

use goober_chat::provider::{Address, ProviderId};
use goober_protocol::settings::{FONT_OF_MAC, SettingGroup, SettingInfo, SettingType, ToolAccess};
use goober_protocol::workspace::{CodingTool, Color, Limits};
use goober_store::{Id, Value};
use goober_worktree::{BRANCH_BYTES, check_branch_name, check_ref_name};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::services::workspace::{WorkspaceError, words};
use crate::services::{chat, editors};

/// A setting.
#[derive(Debug)]
pub struct Spec {
    pub key: &'static str,
    group: SettingGroup,
    kind: SettingType,
    tool_access: ToolAccess,
    user_only: bool,
    undoable: bool,
}

impl Spec {
    /// One that only the user can change, with `settings.set`, and take back.
    const fn new(key: &'static str, group: SettingGroup, kind: SettingType) -> Self {
        Self {
            key,
            group,
            kind,
            tool_access: ToolAccess::None,
            user_only: false,
            undoable: true,
        }
    }

    /// The assistant may change it at once. Everything it does with it has to
    /// be harmless, whatever the text said that it has just read.
    const fn right_away(self) -> Self {
        assert!(self.undoable, "what happens at once has to have a way back");
        self.for_tools(ToolAccess::RightAway)
    }

    /// The assistant may ask for a change, and the user clicks.
    const fn card(self) -> Self {
        self.for_tools(ToolAccess::Card)
    }

    const fn for_tools(mut self, access: ToolAccess) -> Self {
        assert!(!self.user_only, "this one is for the user only");
        assert!(
            matches!(
                self.kind,
                SettingType::Switch { .. }
                    | SettingType::Name { .. }
                    | SettingType::Font { .. }
                    | SettingType::Number { .. }
                    | SettingType::Color { .. }
            ),
            "a tool does not write texts or say where they go"
        );
        self.tool_access = access;
        self
    }

    /// `settings.set` refuses it, whoever asks. The service it belongs to has a
    /// method of its own for it, which can do more than store a value. So an
    /// undo, which can only store one, is refused as well.
    const fn user_only(mut self) -> Self {
        assert!(matches!(self.tool_access, ToolAccess::None));
        self.user_only = true;
        self.undoable = false;
        self
    }

    /// Nothing that anybody would want to take back.
    const fn for_good(mut self) -> Self {
        assert!(!matches!(self.tool_access, ToolAccess::RightAway));
        self.undoable = false;
        self
    }
}

const fn switch(default: bool) -> SettingType {
    SettingType::Switch { default }
}

const fn name(names: &'static [&'static str], default: &'static str) -> SettingType {
    SettingType::Name { names, default }
}

const fn font(names: &'static [&'static str], default: &'static str) -> SettingType {
    SettingType::Font { names, default }
}

const fn number(min: i64, max: i64, default: i64) -> SettingType {
    assert!(min <= default && default <= max);
    SettingType::Number { min, max, default }
}

const fn color(default: &'static str) -> SettingType {
    SettingType::Color { default }
}

/// One line with something on it.
const fn line(most: usize, default: Option<&'static str>) -> SettingType {
    SettingType::Text {
        most,
        lines: false,
        empty: false,
        default,
    }
}

/// Keys to press, as Electron writes them. Empty for none.
const fn shortcut(default: &'static str) -> SettingType {
    SettingType::Text {
        most: 64,
        lines: false,
        empty: true,
        default: Some(default),
    }
}

const SIDES: &[&str] = &["left", "right"];
const LINES: &[&str] = &["tight", "normal", "loose"];
/// The most characters in the name of a font.
const FONT_NAME: usize = 100;
/// A card, or not at all. Only what is [`Spec::right_away`] can have more.
const ASK: &[&str] = &["ask", "off"];

/// What can be open in a new project: one of the coding tools that Goober starts,
/// a terminal, or the conversation with the user's agents.
const OPENS: &[&str] = &["claude", "codex", "terminal", "talk"];

/// How the last project from a repository was begun. What the user has not chosen
/// is left out.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LastChoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opens: Option<String>,
    /// What the name of its branch began with, such as `feature/`. Can be empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prefix: Option<String>,
    /// What the branch was made from, by its full name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<String>,
}

/// The name of the palette that the user makes.
pub const OWN_PALETTE: &str = "own";

pub(crate) const ALLOWED_SITES: &str = "links.allowed_sites";

/// Where the user's LiteLLM proxy is.
pub(crate) const LITELLM_ADDRESS: &str = "litellm.address";
/// What the user has said about a key for that address.
pub(crate) const LITELLM_AUTH: &str = "litellm.auth";
pub(crate) const LITELLM_MODELS: &str = "litellm.models";
/// There is a key, and it is kept under a name that comes from the address.
pub(crate) const AUTH_KEPT: &str = "kept";
pub(crate) const AUTH_NOT_NEEDED: &str = "not_needed";

/// Whether agents may use the user's ChatGPT plan.
pub(crate) const CHATGPT_ENABLED: &str = "providers.chatgpt.enabled";
/// Whether agents may use the user's Claude plan.
pub(crate) const CLAUDE_PLAN_ENABLED: &str = "providers.claude_plan.enabled";

/// Where the app opens. An id and no name, because a name would stay in the log
/// when what it belongs to is deleted.
const PLACE: SettingType = SettingType::Place {
    screens: &["home", "projects", "agents", "settings"],
    things: &["channel", "project", "session", "agent"],
};

use SettingGroup::{
    Assistant, Limits as Spending, Links, Look, Mcp, Models, Notify, Onboarding, Tools, Window,
    Workspaces,
};

#[rustfmt::skip]
pub const SETTINGS: &[Spec] = &[
    Spec::new("look.palette", Look, name(&["charcoal", "midnight", "spruce", "plum", "paper", "high_contrast", OWN_PALETTE], "charcoal")).right_away(),
    // The background of panels and the tracks of the palette "own". The rest of
    // it is worked out from these two.
    Spec::new("look.own_base", Look, color("#1c1a22")).right_away(),
    Spec::new("look.own_track", Look, color("#9ad0c2")).right_away(),
    Spec::new("look.font", Look, font(&["figtree", "inter", "ibm_plex_sans", "atkinson_hyperlegible", "system"], "figtree")).right_away(),
    // For what is read at length: conversations and plans.
    Spec::new("look.reading_font", Look, font(&["interface", "figtree", "inter", "ibm_plex_sans", "atkinson_hyperlegible", "system"], "interface")).right_away(),
    Spec::new("look.mono", Look, font(&["jetbrains_mono", "fira_code", "ibm_plex_mono", "menlo"], "jetbrains_mono")).right_away(),
    // In pixels.
    Spec::new("look.size", Look, number(11, 22, 14)).right_away(),
    Spec::new("look.reading_size", Look, number(12, 28, 15)).right_away(),
    Spec::new("look.mono_size", Look, number(10, 28, 13)).right_away(),
    // How far apart the lines are.
    Spec::new("look.reading_lines", Look, name(LINES, "normal")).right_away(),
    Spec::new("look.mono_lines", Look, name(LINES, "normal")).right_away(),
    Spec::new("look.space", Look, name(&["compact", "roomy"], "compact")).right_away(),
    Spec::new("look.strip", Look, name(&["left", "right", "top", "bottom"], "left")).right_away(),
    // What the icon strip shows.
    Spec::new("look.names", Look, name(&["icons", "icons_and_names"], "icons")).right_away(),
    Spec::new("look.session_side", Look, name(SIDES, "left")).right_away(),
    // In pixels. In a small window it takes less than this.
    Spec::new("look.sidebar_width", Look, number(200, 480, 264)).right_away(),
    // The picture on the home screen. "rotate" is another one each day, and
    // "none" is no picture.
    Spec::new("look.home_scene", Look, name(&["rotate", "valley", "coast", "lake", "none"], "rotate")).right_away(),
    Spec::new("look.home_animate", Look, switch(true)).right_away(),
    // The mark on a tab that waits for the user does not move.
    Spec::new("look.waiting_still", Look, switch(false)).right_away(),

    Spec::new("notify.need", Notify, switch(true)).card(),
    Spec::new("notify.done", Notify, switch(true)).card(),
    Spec::new("notify.limit", Notify, switch(true)).card(),
    Spec::new("notify.sound", Notify, switch(false)).right_away(),

    // What new coding sessions run, unless their project says otherwise.
    Spec::new("tools.build_with", Tools, name(CodingTool::NAMES, "claude")).card(),
    // Goober warns above this many running coding sessions.
    Spec::new("tools.warn_above", Tools, number(1, 99, 6)).card(),
    // A program that Goober runs when the user's shell does not find the tool.
    Spec::new("tools.claude.path", Tools, line(Limits::PATH_BYTES, None)).user_only(),
    Spec::new("tools.codex.path", Tools, line(Limits::PATH_BYTES, None)).user_only(),
    // What the user opens a file or a folder with. One that isn't on this Mac
    // counts as "first", the first one that is.
    Spec::new("tools.editor", Tools, name(editors::CHOICES, "first")),

    Spec::new("assistant.name", Assistant, line(Limits::NAME, Some("Goober"))),
    Spec::new("assistant.character", Assistant, name(&["peanut", "station_cat", "night_owl", "engine", "robot"], "peanut")),
    Spec::new("assistant.color", Assistant, name(Color::NAMES, "sand")),
    Spec::new("assistant.model", Assistant, SettingType::Model),
    // How it talks to the user. Part of what its model is told.
    Spec::new("assistant.manner", Assistant, SettingType::Text { most: 2_000, lines: true, empty: true, default: Some("Short and friendly. Tell me what you did, not how.") }),
    // What it may do, by group of tools.
    Spec::new("assistant.tier.look", Assistant, name(&["right_away", "ask", "off"], "right_away")).user_only(),
    Spec::new("assistant.tier.chat", Assistant, name(ASK, "ask")).user_only(),
    Spec::new("assistant.tier.make", Assistant, name(ASK, "ask")).user_only(),
    Spec::new("assistant.tier.tidy", Assistant, name(ASK, "ask")).user_only(),
    // Inside Goober, and from any other app.
    Spec::new("assistant.shortcut.app", Assistant, shortcut("Cmd+J")).user_only(),
    Spec::new("assistant.shortcut.global", Assistant, shortcut("")).user_only(),

    Spec::new("mcp.enabled", Mcp, switch(false)).user_only(),

    // A path. Null for the usual place, which depends on the build.
    Spec::new("workspaces_root", Workspaces, line(Limits::PATH_BYTES, None)).user_only(),
    // How long the setup command of a new worktree may run.
    Spec::new("workspaces.setup_minutes", Workspaces, number(1, 1440, 30)),
    // The form for a new project begins with these. Nothing starts by them.
    Spec::new("workspaces.last_choices", Workspaces, SettingType::LastChoices { opens: OPENS, most: 200 }).for_good(),

    // Where a link in an agent's message leads without a question. Whoever could
    // write this could send what an agent knows to a site of their own.
    Spec::new(ALLOWED_SITES, Links, SettingType::Hosts { most: 200 }).user_only(),

    // Whoever could write the first one could send every conversation to a place
    // of their own, and with the last one to a dearer model. The first two change
    // together, so that nothing is sent to an address that the user has said
    // nothing about: see services/providers_litellm.rs.
    Spec::new(LITELLM_ADDRESS, Models, line(Address::LONGEST, None)).user_only(),
    Spec::new(LITELLM_AUTH, Models, name(&["undecided", AUTH_KEPT, AUTH_NOT_NEEDED], "undecided")).user_only(),
    Spec::new(LITELLM_MODELS, Models, SettingType::Models { most: 200 }).user_only(),
    // Off: no request is sent with the sign-in with ChatGPT, and none to renew
    // it. The user stays signed in.
    Spec::new(CHATGPT_ENABLED, Models, switch(true)).user_only(),
    // Off until the user says so. The sign-in is in a program of theirs, and
    // Goober starts that for no reply before.
    Spec::new(CLAUDE_PLAN_ENABLED, Models, switch(false)).user_only(),

    // Only so that they are in the list. The chat keeps these, and nobody but
    // the chat reads or writes them.
    Spec::new(chat::BURST_ASK, Spending, SettingType::Limit).user_only(),
    Spec::new(chat::DAILY_STOP, Spending, SettingType::Limit).user_only(),
    // In requests: what a monthly plan of the user's pays for has no amount.
    Spec::new(chat::PLAN_BURST, Spending, SettingType::Limit).user_only(),
    Spec::new(chat::PLAN_DAILY, Spending, SettingType::Limit).user_only(),

    Spec::new("onboarding.done", Onboarding, switch(false)).for_good(),
    Spec::new("onboarding.tour_seen", Onboarding, switch(false)).for_good(),

    // The app writes it by itself when the user goes somewhere.
    Spec::new("ui.last_place", Window, PLACE).for_good(),
    // Channels and projects. The app takes out what is no longer there.
    Spec::new("ui.folded", Window, SettingType::Ids { most: 2_000 }).for_good(),
];

/// The setting with this key.
pub fn find(key: &str) -> Option<&'static Spec> {
    SETTINGS.iter().find(|spec| spec.key == key)
}

/// A value that its setting allows.
#[derive(Debug, Clone)]
pub(crate) enum Checked {
    /// As it is sent, and as it is stored. Both are a switch, a number, a name
    /// from a list of ours, a colour, the id of a model or a place: nothing
    /// that somebody wrote.
    Plain(Json, Value),
    /// As it is sent, and the text that goes into the content table.
    Written(Json, String),
}

impl Checked {
    pub(crate) fn json(&self) -> &Json {
        match self {
            Self::Plain(json, _) | Self::Written(json, _) => json,
        }
    }
}

impl Spec {
    pub fn group(&self) -> SettingGroup {
        self.group
    }

    pub fn tool_access(&self) -> ToolAccess {
        self.tool_access
    }

    pub fn is_user_only(&self) -> bool {
        self.user_only
    }

    pub fn is_undoable(&self) -> bool {
        self.undoable
    }

    /// Whether its value is always something that somebody wrote, and is content.
    /// Of a font only one is that Goober does not bring along.
    pub fn is_written(&self) -> bool {
        matches!(
            self.kind,
            SettingType::Text { .. }
                | SettingType::Hosts { .. }
                | SettingType::Models { .. }
                | SettingType::Ids { .. }
                | SettingType::LastChoices { .. }
        )
    }

    /// What a row of the database means, before [`Self::check`]. `text` is for
    /// what is written, and `value` for the rest.
    pub(crate) fn read(&self, value: Json, text: String) -> Json {
        match self.kind {
            SettingType::Text { .. } => Json::String(text),
            SettingType::Hosts { .. }
            | SettingType::Models { .. }
            | SettingType::Ids { .. }
            | SettingType::LastChoices { .. } => serde_json::from_str(&text).unwrap_or_default(),
            // SQLite has no type for true and false.
            SettingType::Switch { .. } => match value.as_i64() {
                Some(0) => json!(false),
                Some(1) => json!(true),
                _ => Json::Null,
            },
            SettingType::Font { .. } if value.is_null() => Json::String(text),
            _ => value,
        }
    }

    pub fn is_font(&self) -> bool {
        matches!(self.kind, SettingType::Font { .. })
    }

    /// Whether another service has its value.
    pub fn is_elsewhere(&self) -> bool {
        matches!(self.kind, SettingType::Limit)
    }

    /// What the app and the assistant get to know about it.
    pub fn info(&self) -> SettingInfo {
        SettingInfo {
            group: self.group,
            kind: self.kind.clone(),
            tool_access: self.tool_access,
            user_only: self.user_only,
            undoable: self.undoable,
        }
    }

    /// Null when there is none.
    pub fn default(&self) -> Json {
        match self.kind {
            SettingType::Switch { default } => json!(default),
            SettingType::Number { default, .. } => json!(default),
            SettingType::Name { default, .. }
            | SettingType::Font { default, .. }
            | SettingType::Color { default } => json!(default),
            SettingType::Text { default, .. } => json!(default),
            SettingType::Hosts { .. } | SettingType::Models { .. } | SettingType::Ids { .. } => {
                json!([])
            }
            SettingType::LastChoices { .. } => json!({}),
            SettingType::Model | SettingType::Place { .. } | SettingType::Limit => Json::Null,
        }
    }

    /// Whether this is a value for it. What is wrong is said without repeating
    /// the value, which can be anything.
    pub(crate) fn check(&self, value: &Json) -> Result<Checked, WorkspaceError> {
        let text = || value.as_str().ok_or_else(|| wrong_type("a text"));
        match self.kind {
            SettingType::Switch { .. } => {
                let on = value.as_bool().ok_or_else(|| wrong_type("true or false"))?;
                Ok(Checked::Plain(json!(on), on.into()))
            }
            SettingType::Number { min, max, .. } => {
                let number = value.as_i64();
                let number = number.ok_or_else(|| wrong_type("a whole number"))?;
                if !(min..=max).contains(&number) {
                    return Err(out_of_range(format!("from {min} to {max}")));
                }
                Ok(Checked::Plain(json!(number), number.into()))
            }
            SettingType::Name { names, .. } => {
                let text = text()?;
                let name = names.iter().find(|name| **name == text);
                let name =
                    name.ok_or_else(|| out_of_range(format!("one of {}", names.join(", "))))?;
                Ok(Checked::Plain(json!(name), (*name).into()))
            }
            SettingType::Font { names, .. } => {
                let text = text()?;
                if let Some(name) = names.iter().find(|name| **name == text) {
                    return Ok(Checked::Plain(json!(name), (*name).into()));
                }
                if !is_font_of_mac(text) {
                    return Err(out_of_range(format!(
                        "one of {}, or {FONT_OF_MAC} and the name of a font",
                        names.join(", ")
                    )));
                }
                // Whoever made the font has chosen its name.
                Ok(Checked::Written(json!(text), text.to_owned()))
            }
            SettingType::Color { .. } => {
                let color = Rgb::parse(text()?)?.to_string();
                let stored = Value::token(&color)?;
                Ok(Checked::Plain(json!(color), stored))
            }
            SettingType::Model => {
                let text = text()?;
                let (provider, model) = text.split_once('/').unwrap_or_default();
                let stored = ProviderId::from_name(provider)
                    .and_then(|_| words::model(model).ok())
                    .and_then(|_| Value::token(text).ok())
                    .ok_or_else(|| {
                        let known = ProviderId::ALL.map(ProviderId::as_str).join(", ");
                        out_of_range(format!(
                            "a provider ({known}), a slash and its id of a model"
                        ))
                    })?;
                Ok(Checked::Plain(json!(text), stored))
            }
            SettingType::Text {
                most, lines, empty, ..
            } => {
                let text = text()?;
                let text = if lines {
                    words::long("value", text.to_owned(), most)?
                } else {
                    words::short("value", text, most)?
                };
                if text.is_none() && !empty {
                    return Err(out_of_range("more than nothing".to_owned()));
                }
                let text = text.unwrap_or_default();
                Ok(Checked::Written(json!(text), text))
            }
            SettingType::Models { most } => {
                let models = texts(value)?;
                let good = |(at, model): (usize, &&str)| {
                    words::model(model).is_ok() && !models[..at].contains(model)
                };
                if models.len() > most || !models.iter().enumerate().all(good) {
                    return Err(out_of_range(format!("at most {most} models, each once")));
                }
                let json = json!(models);
                let text = json.to_string();
                Ok(Checked::Written(json, text))
            }
            SettingType::Ids { most } => {
                let ids = texts(value)?;
                let each: HashSet<_> = ids.iter().collect();
                let good = ids.iter().all(|id| Id::parse(id).is_ok());
                if ids.len() > most || each.len() < ids.len() || !good {
                    return Err(out_of_range(format!("at most {most} ids, each once")));
                }
                let json = json!(ids);
                let text = json.to_string();
                Ok(Checked::Written(json, text))
            }
            SettingType::Hosts { most } => {
                let hosts = texts(value)?;
                if hosts.len() > most
                    || !hosts.iter().all(|host| is_host(host) && !is_this_mac(host))
                {
                    return Err(out_of_range(format!("at most {most} host names")));
                }
                let json = json!(hosts);
                let text = json.to_string();
                Ok(Checked::Written(json, text))
            }
            SettingType::LastChoices { opens, most } => {
                let choices: BTreeMap<String, LastChoice> =
                    serde_json::from_value(value.clone())
                        .map_err(|_| wrong_type("what was chosen, by the ids of repositories"))?;
                let good = |(id, choice): (&String, &LastChoice)| {
                    let known = |it: &String| opens.contains(&it.as_str());
                    Id::parse(id).is_ok()
                        && choice.opens.as_ref().is_none_or(known)
                        && choice.prefix.as_deref().is_none_or(is_prefix)
                        && choice.base.as_deref().is_none_or(is_full_ref)
                };
                if choices.len() > most || !choices.iter().all(good) {
                    return Err(out_of_range(format!(
                        "for at most {most} repositories: one of {}, what a branch can begin \
                         with, and the full name of a branch or tag",
                        opens.join(", ")
                    )));
                }
                let json = json!(choices);
                let text = json.to_string();
                Ok(Checked::Written(json, text))
            }
            SettingType::Place { screens, things } => {
                let text = text()?;
                let place = match text.split_once('/') {
                    None => screens.contains(&text),
                    Some((thing, id)) => things.contains(&thing) && Id::parse(id).is_ok(),
                };
                let stored = Value::token(text).ok().filter(|_| place);
                let stored = stored.ok_or_else(|| {
                    let (screens, things) = (screens.join(", "), things.join(", "));
                    out_of_range(format!("{screens}, or with a slash and an id {things}"))
                })?;
                Ok(Checked::Plain(json!(text), stored))
            }
            SettingType::Limit => Err(wrong_type("set with limits.set or limits.set_plan")),
        }
    }
}

/// It ends up between quotes in a style sheet, so there is no way out of them.
fn is_font_of_mac(text: &str) -> bool {
    let Some(family) = text.strip_prefix(FONT_OF_MAC) else {
        return false;
    };
    let shown = words::short("value", family, FONT_NAME);
    shown.is_ok_and(|it| it.as_deref() == Some(family)) && !family.contains(['"', '\\'])
}

/// Whether the name of a branch can begin with this. It is shown, so no character
/// may hide in it.
fn is_prefix(text: &str) -> bool {
    let name = format!("{text}x");
    let shown = words::short("value", &name, BRANCH_BYTES);
    shown.is_ok_and(|it| it.as_ref() == Some(&name)) && check_branch_name(&name).is_ok()
}

/// Somebody else can have chosen such a name. Whoever shows it marks what hides in
/// it, as in the list of a repository.
fn is_full_ref(text: &str) -> bool {
    text.starts_with("refs/") && check_ref_name(text).is_ok()
}

fn texts(value: &Json) -> Result<Vec<&str>, WorkspaceError> {
    let list = value.as_array().ok_or_else(|| wrong_type("a list"))?;
    let texts: Option<Vec<&str>> = list.iter().map(Json::as_str).collect();
    texts.ok_or_else(|| wrong_type("a list of texts"))
}

fn wrong_type(what: &str) -> WorkspaceError {
    WorkspaceError::refused("setting_wrong_type", format!("value: has to be {what}"))
}

fn out_of_range(what: String) -> WorkspaceError {
    WorkspaceError::refused("setting_out_of_range", format!("value: has to be {what}"))
}

/// One host and nothing more: no port, path, wildcard or user name fits in, and
/// no capitals. Names in other scripts have to come in the form that starts with
/// `xn--`, in which one letter cannot pass for another.
pub(crate) fn is_host(text: &str) -> bool {
    let allowed = |it: u8| it.is_ascii_lowercase() || it.is_ascii_digit() || it == b'-';
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && label.bytes().all(allowed)
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    text.len() <= 253 && text.split('.').all(label)
}

/// Whether a host is this Mac. Names and numbers are compared with those that a
/// browser makes out of an address, which have one spelling, so others need no
/// attention here: they stand for no site.
pub(crate) fn is_this_mac(host: &str) -> bool {
    let number = || {
        host.parse::<std::net::Ipv4Addr>()
            .is_ok_and(|it| it.is_loopback())
    };
    host == "localhost" || host.ends_with(".localhost") || number()
}

/// A colour. There is no other way to one than three numbers, so whatever comes
/// out of the database or a request can be put into a style sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rgb(pub(crate) [u8; 3]);

impl Rgb {
    /// `#rrggbb`, with small or capital letters.
    pub(crate) fn parse(text: &str) -> Result<Self, WorkspaceError> {
        let digits = text.strip_prefix('#').map(str::as_bytes);
        let digits = digits.filter(|it| it.len() == 6 && it.iter().all(u8::is_ascii_hexdigit));
        let digits = digits.ok_or_else(|| out_of_range("a colour like #1a2b3c".to_owned()))?;
        let digit = |at: usize| match digits[at] {
            it @ b'0'..=b'9' => it - b'0',
            it => it.to_ascii_lowercase() - b'a' + 10,
        };
        Ok(Self([0, 2, 4].map(|at| digit(at) * 16 + digit(at + 1))))
    }
}

impl std::fmt::Display for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [r, g, b] = self.0;
        write!(f, "#{r:02x}{g:02x}{b:02x}")
    }
}

#[cfg(test)]
#[path = "settings_registry_tests.rs"]
mod tests;
