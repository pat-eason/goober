//! Reading what a coding tool gives to a hook.
//!
//! It is one JSON object, with the fields that the tool's documentation names.
//! It can also be anything else: a page of somebody's file, gigabytes, or half
//! of an object. So it is read once from front to back, only the fields below
//! are ever copied, and each counts for itself: one of the wrong type is left
//! out and spoils no other. What was read before a mistake still counts.
//!
//! `prompt`, `last_assistant_message`, `tool_response` and the contents of files
//! are passed over without being kept.

use std::fmt;
use std::io::Read;

use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::report::{self, About, Question, Report};

/// More than any tool says about one event. The rest is not looked at.
const MOST: u64 = 64 * 1024 * 1024;

/// What is kept of a text, in bytes. Questions are cut further.
const TEXT: usize = 16 * 1024;

/// A folder is never longer.
const PATH: usize = 1024;

/// Which coding tool runs the hook. They name the same fields, and do not always
/// put the same thing in them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Claude,
    /// Its `tool_input.command` holds a patch, which is file content, for
    /// `apply_patch`, and typed keys for `write_stdin`. Only that of `Bash` is a
    /// command.
    Codex,
}

impl Tool {
    /// As it follows `--tool`. None for a name that is not known.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }
}

/// The fields that count, as far as they were there.
#[derive(Debug, Default)]
pub struct Input {
    session: Option<String>,
    folder: Option<String>,
    agent: Option<String>,
    tool: Option<String>,
    source: Option<String>,
    reason: Option<String>,
    error: Option<String>,
    notification: Option<String>,
    message: Option<String>,
    url: Option<String>,
    background: Option<Vec<String>>,
    wakeups: Option<u32>,
    asked: Asked,
    /// It was read to its end.
    whole: bool,
}

/// What a tool was asked to do, as far as it can be shown in a question.
#[derive(Debug, Default)]
struct Asked {
    command: Option<String>,
    file: Option<String>,
    url: Option<String>,
    question: Option<String>,
    in_background: bool,
}

impl Input {
    pub fn read(from: impl Read) -> Self {
        let mut input = Self::default();
        let mut json = serde_json::Deserializer::from_reader(from.take(MOST));
        input.whole = Object(&mut input).deserialize(&mut json).is_ok();
        input
    }

    /// What is reported of it, for Claude Code. `event` is from the settings of
    /// the run.
    pub fn report(self, event: &str, token: String, at: u64) -> Report {
        self.report_for(Tool::Claude, event, token, at)
    }

    /// What is reported of it, for the tool that ran the hook.
    pub fn report_for(mut self, tool: Tool, event: &str, token: String, at: u64) -> Report {
        if tool == Tool::Codex && self.tool.as_deref() != Some("Bash") {
            self.asked.command = None;
        }
        let is = |name: &str| event == name;
        let in_background = self.asked.in_background;
        let detail = if is("SessionStart") {
            self.source
        } else if is("Notification") {
            self.notification
        } else if is("StopFailure") {
            self.error
        } else if is("SessionEnd") || is("Interrupt") {
            self.reason
        } else {
            None
        };
        // Only these two ask the user for something. What the others are about
        // is nobody's business here.
        let question = if is("PermissionRequest") {
            let asked = self.asked;
            [
                (About::CommandLine, asked.command),
                (About::File, asked.file),
                (About::Url, asked.url),
                (About::Question, asked.question),
            ]
            .into_iter()
            .find_map(|(about, text)| Question::new(about, &text?))
        } else if is("Elicitation") {
            let url = self.url.and_then(|it| Question::new(About::Url, &it));
            let message = self.message;
            url.or_else(|| Question::new(About::Question, &message?))
        } else {
            None
        };
        let word = |it: Option<String>| it.and_then(|it| report::word(&it));
        let is_stop = is("Stop");
        Report {
            token,
            at,
            event: event.to_owned(),
            cut_off: !self.whole,
            session: word(self.session),
            folder: self.folder.filter(|_| is("SessionStart")),
            detail: word(detail),
            tool: word(self.tool),
            in_subagent: self.agent.is_some(),
            in_background,
            background: self.background.filter(|_| is_stop),
            wakeups: self.wakeups.filter(|_| is_stop),
            question,
        }
    }
}

/// Fills an [`Input`] while the object is read.
struct Object<'a>(&'a mut Input);

impl<'de> DeserializeSeed<'de> for Object<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Object<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let Self(it) = self;
        while let Some(Text(key)) = map.next_key_seed(Short(64))? {
            match key.as_deref().unwrap_or_default() {
                "session_id" => it.session = map.next_value_seed(Short(TEXT))?.0,
                "cwd" => it.folder = map.next_value_seed(Whole(PATH))?.0,
                "agent_id" => it.agent = map.next_value_seed(Short(TEXT))?.0,
                "tool_name" => it.tool = map.next_value_seed(Short(TEXT))?.0,
                "source" => it.source = map.next_value_seed(Short(TEXT))?.0,
                "reason" => it.reason = map.next_value_seed(Short(TEXT))?.0,
                "error" => it.error = map.next_value_seed(Short(TEXT))?.0,
                "notification_type" => {
                    it.notification = map.next_value_seed(Short(TEXT))?.0;
                }
                "message" => it.message = map.next_value_seed(Short(TEXT))?.0,
                "url" => it.url = map.next_value_seed(Short(TEXT))?.0,
                "background_tasks" => it.background = map.next_value_seed(Kinds)?,
                "session_crons" => {
                    let kinds = map.next_value_seed(Count)?;
                    it.wakeups = kinds;
                }
                "tool_input" => map.next_value_seed(ToolInput(&mut it.asked))?,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

/// Visitor methods that pass over whatever is not expected.
macro_rules! pass_over_others {
    ($value:expr; $($method:ident: $type:ty),*) => {
        $(fn $method<E: de::Error>(self, _: $type) -> Result<Self::Value, E> { Ok($value) })*
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> { Ok($value) }
    };
}

/// Reads over a list without keeping anything.
fn pass_list<'de, A: SeqAccess<'de>>(mut list: A) -> Result<(), A::Error> {
    while list.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}

fn pass_object<'de, A: MapAccess<'de>>(mut map: A) -> Result<(), A::Error> {
    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}

/// A text, or nothing when it was something else.
struct Text(Option<String>);

/// The beginning of a text, up to so many bytes.
struct Short(usize);

/// A text that is no longer than this.
struct Whole(usize);

impl<'de> DeserializeSeed<'de> for Short {
    type Value = Text;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Text, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Short {
    type Value = Text;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Text, E> {
        let mut end = text.len().min(self.0);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Ok(Text(Some(text[..end].to_owned())))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<Text, A::Error> {
        pass_list(list).map(|()| Text(None))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Text, A::Error> {
        pass_object(map).map(|()| Text(None))
    }

    pass_over_others!(Text(None); visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64);
}

impl<'de> DeserializeSeed<'de> for Whole {
    type Value = Text;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Text, D::Error> {
        let Text(text) = Short(self.0 + 1).deserialize(from)?;
        Ok(Text(text.filter(|it| it.len() <= self.0)))
    }
}

/// The kinds of the things in a list. None when it was no list.
struct Kinds;

impl<'de> DeserializeSeed<'de> for Kinds {
    type Value = Option<Vec<String>>;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Self::Value, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Kinds {
    type Value = Option<Vec<String>>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything")
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Self::Value, A::Error> {
        let mut kinds = Vec::new();
        while let Some(kind) = list.next_element_seed(Kind)? {
            if kinds.len() < report::BACKGROUND {
                // Something that runs and has no name runs all the same.
                let kind = kind.and_then(|it| report::word(&it));
                kinds.push(kind.unwrap_or_else(|| "unknown".to_owned()));
            }
        }
        Ok(Some(kinds))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        pass_object(map).map(|()| None)
    }

    pass_over_others!(None; visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64);
}

/// How many things are in a list.
struct Count;

impl<'de> DeserializeSeed<'de> for Count {
    type Value = Option<u32>;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Self::Value, D::Error> {
        let kinds = Kinds.deserialize(from)?;
        Ok(kinds.map(|it| u32::try_from(it.len()).unwrap_or(u32::MAX)))
    }
}

/// The `type` of one thing.
struct Kind;

impl<'de> DeserializeSeed<'de> for Kind {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<Self::Value, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Kind {
    type Value = Option<String>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything")
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<Self::Value, A::Error> {
        pass_list(list).map(|()| None)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut kind = None;
        while let Some(Text(key)) = map.next_key_seed(Short(64))? {
            if key.as_deref() == Some("type") {
                kind = map.next_value_seed(Short(TEXT))?.0;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(kind)
    }

    pass_over_others!(None; visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64);
}

/// Fills an [`Asked`] from the input of a tool.
struct ToolInput<'a>(&'a mut Asked);

impl<'de> DeserializeSeed<'de> for ToolInput<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ToolInput<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything")
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<(), A::Error> {
        pass_list(list)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let Self(it) = self;
        while let Some(Text(key)) = map.next_key_seed(Short(64))? {
            match key.as_deref().unwrap_or_default() {
                "command" => it.command = map.next_value_seed(Short(TEXT))?.0,
                "file_path" => it.file = map.next_value_seed(Short(TEXT))?.0,
                "url" => it.url = map.next_value_seed(Short(TEXT))?.0,
                "question" => it.question = map.next_value_seed(Short(TEXT))?.0,
                // A list of questions, each an object with a `question`.
                "questions" => map.next_value_seed(FirstQuestion(it))?,
                "run_in_background" => {
                    it.in_background = map.next_value_seed(Flag)?;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }

    pass_over_others!((); visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64);
}

/// The first of several questions.
struct FirstQuestion<'a>(&'a mut Asked);

impl<'de> DeserializeSeed<'de> for FirstQuestion<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<(), D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for FirstQuestion<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything")
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        let mut first = Asked::default();
        if list.next_element_seed(ToolInput(&mut first))?.is_some() {
            self.0.question = first.question;
        }
        pass_list(list)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<(), A::Error> {
        pass_object(map)
    }

    pass_over_others!((); visit_bool: bool, visit_i64: i64, visit_u64: u64, visit_f64: f64);
}

/// True only for `true`.
struct Flag;

impl<'de> DeserializeSeed<'de> for Flag {
    type Value = bool;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> Result<bool, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Flag {
    type Value = bool;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything")
    }

    fn visit_bool<E: de::Error>(self, it: bool) -> Result<bool, E> {
        Ok(it)
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<bool, E> {
        Ok(false)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<bool, A::Error> {
        pass_list(list).map(|()| false)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<bool, A::Error> {
        pass_object(map).map(|()| false)
    }

    pass_over_others!(false; visit_i64: i64, visit_u64: u64, visit_f64: f64);
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn report(event: &str, input: &str) -> Report {
        Input::read(input.as_bytes()).report(event, "t".to_owned(), 1)
    }

    fn of(event: &str, input: &Value) -> Report {
        let report = report(event, &input.to_string());
        assert!(!report.cut_off, "{input}");
        report
    }

    #[test]
    fn what_the_documentation_shows() {
        let common = |more: Value| {
            let mut input = json!({
                "session_id": "00893aaf-19fa-41d2-8238-13269b9b3ca0",
                "transcript_path": "/somewhere/else.jsonl",
                "cwd": "/work", "permission_mode": "default",
            });
            for (name, value) in more.as_object().expect("an object") {
                input[name] = value.clone();
            }
            input
        };
        let started = of(
            "SessionStart",
            &common(json!({"source": "resume", "model": "m"})),
        );
        assert_eq!(started.folder.as_deref(), Some("/work"));
        assert_eq!(started.detail.as_deref(), Some("resume"));
        assert_eq!(
            started.session.as_deref(),
            Some("00893aaf-19fa-41d2-8238-13269b9b3ca0")
        );

        let bash = json!({"tool_name": "Bash", "tool_input": {
            "command": "rm -rf node_modules", "description": "Remove it",
            "run_in_background": true,
        }});
        let asks = of("PermissionRequest", &common(bash.clone()));
        let question = asks.question.expect("a question");
        assert_eq!(
            (question.about, question.text.as_str()),
            (About::CommandLine, "rm -rf node_modules")
        );
        assert_eq!(asks.tool.as_deref(), Some("Bash"));
        assert_eq!(asks.folder, None);
        let after = of("PostToolUse", &common(bash));
        assert_eq!((after.question, after.in_background), (None, true));

        let asks = json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [
            {"question": "Which framework?", "options": [{"label": "React"}]},
            {"question": "Another one?"},
        ]}});
        let question = of("PermissionRequest", &common(asks)).question;
        assert_eq!(question.expect("a question").text, "Which framework?");

        let form = json!({"mcp_server_name": "s", "message": "Your name?", "mode": "form"});
        let question = of("Elicitation", &common(form))
            .question
            .expect("a question");
        assert_eq!(
            (question.about, question.text.as_str()),
            (About::Question, "Your name?")
        );
        let url = json!({"message": "Sign in", "mode": "url", "url": "https://a.example/b"});
        let question = of("Elicitation", &common(url))
            .question
            .expect("a question");
        assert_eq!(
            (question.about, question.text.as_str()),
            (About::Url, "https://a.example/b")
        );

        let stop = of(
            "Stop",
            &common(json!({
                "background_tasks": [{"id": "1", "type": "shell", "command": "x"}, {"type": "MCP task"}, 3],
                "session_crons": [{"id": "c", "prompt": "check"}],
            })),
        );
        let kinds = ["shell", "MCP task", "unknown"].map(str::to_owned);
        assert_eq!(stop.background, Some(kinds.to_vec()));
        assert_eq!(stop.wakeups, Some(1));
        let bare = of("Stop", &common(json!({})));
        assert_eq!((bare.background, bare.wakeups), (None, None));

        for (event, field, value) in [
            ("Notification", "notification_type", "permission_prompt"),
            ("StopFailure", "error", "rate_limit"),
            ("Interrupt", "reason", "permission_denied"),
            ("SessionEnd", "reason", "prompt_input_exit"),
        ] {
            let it = of(event, &common(json!({ field: value })));
            assert_eq!(it.detail.as_deref(), Some(value), "{event}");
        }
        assert!(of("PostToolUse", &common(json!({"agent_id": "a1"}))).in_subagent);
    }

    /// A word that must not get out, in every field that the documentation
    /// names and that is not allowed, and in every event.
    #[test]
    fn nothing_else_is_ever_taken() {
        let secret = "canary7f3a";
        let input = json!({
            "session_id": "s", "transcript_path": secret, "scratchpad_dir": secret,
            "prompt": secret, "prompt_id": secret, "last_assistant_message": secret,
            "session_title": secret, "error_details": secret, "title": secret,
            "tool_response": {"content": secret, "file_path": secret, "command": secret},
            "permission_suggestions": [{"rules": [{"ruleContent": secret}]}],
            "requested_schema": {"message": secret, "url": secret},
            "background_tasks": [{"type": "shell", "command": secret, "description": secret}],
            "session_crons": [{"prompt": secret}],
            "attachments": [{"file_path": secret}],
            "tool_input": {
                "content": secret, "old_string": secret, "new_string": secret, "plan": secret,
                "description": secret, "pattern": secret, "prompt": secret,
            },
            "cwd": "/w",
            secret: secret,
        });
        for event in [
            "SessionStart",
            "UserPromptSubmit",
            "Notification",
            "PermissionRequest",
            "Elicitation",
            "Stop",
            "StopFailure",
            "SessionEnd",
            "Interrupt",
            "PostToolUse",
            "PostToolUseFailure",
        ] {
            let out = serde_json::to_string(&of(event, &input)).expect("writes");
            assert!(!out.contains(secret), "{event}: {out}");
        }
        // What is asked is told only when it is asked.
        let asked = json!({
            "message": secret, "url": secret, "error": format!("{secret} failed"),
            "tool_input": {"command": secret, "file_path": secret, "url": secret},
        });
        for event in [
            "UserPromptSubmit",
            "PostToolUse",
            "PostToolUseFailure",
            "Stop",
            "Notification",
        ] {
            let out = serde_json::to_string(&of(event, &asked)).expect("writes");
            assert!(!out.contains(secret), "{event}: {out}");
        }
    }

    /// Payloads of Codex 0.179.0, written by hand from the fields of its hook
    /// schemas. Only a command of `Bash` is a command there: `apply_patch` puts
    /// the patch into the same field, and `write_stdin` the keys it types.
    #[test]
    fn codex_payloads() {
        let codex = |event: &str, input: Value| {
            Input::read(input.to_string().as_bytes()).report_for(
                Tool::Codex,
                event,
                "t".to_owned(),
                1,
            )
        };
        let common = |more: Value| {
            let mut input = json!({
                "session_id": "019b0c4e-7f2a-7c3d-9e10-2b3c4d5e6f70", "turn_id": "u1",
                "transcript_path": null, "cwd": "/w", "hook_event_name": "X",
                "model": "m", "permission_mode": "default",
            });
            input
                .as_object_mut()
                .expect("an object")
                .extend(more.as_object().expect("an object").clone());
            input
        };
        let started = codex("SessionStart", common(json!({"source": "startup"})));
        assert_eq!(started.detail.as_deref(), Some("startup"));
        assert_eq!(started.folder.as_deref(), Some("/w"));
        assert_eq!(
            started.session.as_deref(),
            Some("019b0c4e-7f2a-7c3d-9e10-2b3c4d5e6f70")
        );

        let bash = json!({"tool_name": "Bash", "tool_input": {"command": "cargo test", "description": "d"}});
        let question = codex("PermissionRequest", common(bash)).question;
        let question = question.expect("a question");
        assert_eq!(
            (question.about, question.text.as_str()),
            (About::CommandLine, "cargo test")
        );
        let secret = "canary4b1d";
        for tool in [
            "apply_patch",
            "write_stdin",
            "mcp__fs__write",
            "request_permissions",
        ] {
            let input = json!({
                "tool_name": tool,
                "tool_input": {"command": format!("*** Begin Patch\n+{secret}"), "chars": secret, "reason": secret},
            });
            let report = codex("PermissionRequest", common(input));
            assert_eq!(report.question, None, "{tool}");
            let out = serde_json::to_string(&report).expect("writes");
            assert!(!out.contains(secret), "{tool}: {out}");
        }
        // The same payload from Claude Code is a command.
        let patch = json!({"tool_name": "apply_patch", "tool_input": {"command": "x"}});
        assert!(of("PermissionRequest", &common(patch)).question.is_some());

        let used = codex(
            "PostToolUse",
            common(
                json!({"tool_name": "apply_patch", "agent_id": "a", "tool_input": {"command": secret}, "tool_response": secret}),
            ),
        );
        assert!(used.in_subagent && used.tool.as_deref() == Some("apply_patch"));
        let stop = codex(
            "Stop",
            common(json!({"stop_hook_active": false, "last_assistant_message": secret})),
        );
        assert_eq!((&stop.background, stop.wakeups), (&None, None));
        let out = serde_json::to_string(&stop).expect("writes");
        assert!(!out.contains(secret), "{out}");
        assert_eq!(Tool::named("codex"), Some(Tool::Codex));
        assert_eq!(Tool::named("claude"), Some(Tool::Claude));
        assert_eq!(Tool::named("Codex"), None);
    }

    #[test]
    fn anything_at_all_can_come() {
        for (input, session) in [
            ("", None),
            ("null", None),
            ("[1, 2]", None),
            ("\"text\"", None),
            (
                "{\"session_id\": 5, \"cwd\": [1, {\"a\": 2}], \"tool_input\": \"x\"}",
                None,
            ),
            (
                "{\"session_id\": \"one\", \"tool_input\": {\"command\": \"half",
                Some("one"),
            ),
            ("{\"session_id\": \"one\", nonsense", Some("one")),
            (
                "{\"session_id\": \"one\", \"session_id\": \"two\"}",
                Some("two"),
            ),
            ("{\"session_id\": \"a\\u001b[0m\"}", None),
        ] {
            let report = report("PermissionRequest", input);
            assert_eq!(report.session.as_deref(), session, "{input}");
            assert_eq!(report.event, "PermissionRequest");
        }
        let cut = report("Stop", "{\"background_tasks\": [{\"type\": \"shell\"}");
        assert!(
            cut.cut_off && cut.background.is_none(),
            "half a list is none"
        );
        // Deeper than anybody needs.
        let deep = format!("{{\"session_id\":\"s\",\"x\":{}", "[".repeat(100_000));
        assert_eq!(report("Stop", &deep).session.as_deref(), Some("s"));
        // Bytes that are no text.
        let bytes = b"{\"session_id\": \"s\", \"message\": \"\xff\xfe\"}";
        let input = Input::read(&bytes[..]).report("Elicitation", String::new(), 0);
        assert!(input.cut_off);
    }

    #[test]
    fn a_report_is_always_small() {
        let long = "\u{1F469}".repeat(100_000);
        let tasks: Vec<_> = (0..5000)
            .map(|_| json!({"type": "x".repeat(100)}))
            .collect();
        for event in ["PermissionRequest", "Elicitation", "Stop", "SessionStart"] {
            let report = of(
                event,
                &json!({
                    "session_id": long, "cwd": long, "tool_name": long, "message": long,
                    "source": long, "tool_input": {"command": long}, "background_tasks": tasks,
                    "session_crons": tasks,
                }),
            );
            let out = serde_json::to_string(&report).expect("writes");
            assert!(out.len() <= report::REPORT_BYTES, "{event}: {}", out.len());
        }
    }
}
