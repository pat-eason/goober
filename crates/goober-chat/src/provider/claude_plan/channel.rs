//! Goober's tools, for a program that asks for them in what it prints and is
//! answered in what it reads.
//!
//! The program takes them for the tools of a server, and speaks to that as to any
//! other: in JSON-RPC, inside of messages of its own. There is no server. Nothing
//! listens anywhere, no other program is started and there is no token, so nobody
//! but the program of this one reply can ask.
//!
//! **Nothing is done because of what comes in here.** What a tool does follows from
//! the answer of the model, which is read in `reading` as for every other provider.
//! The answers of the tools are there before the program gets the first one. What it
//! asks for only says which of them it wants now, and it has to be a call of the
//! last answer: the same id, the same tool, the same arguments, and not asked for
//! before.
//!
//! What it may say beside that is what every server is told: who asks, that it is
//! ready, and what tools there are. Anything else gets no answer and ends the reply.
//! The maker of the program has documented this for nobody but its own SDK, so a
//! later version can do it in another way. Then the same happens.

use serde_json::{Value, json};

use super::writing::{AT, line};
use crate::provider::{PlanFault, ProviderError, ProviderRequest};
use crate::rounds::{Answer, Round};
use crate::tools::{Arguments, MOST_CALLS, TEXT_PER_CALL, Tool, ToolSet, last};

/// Whose tools they are, for the program.
const SERVER: &str = "goober";
/// The program has this before the name of each.
const PREFIX: &str = "mcp__goober__";
/// The id of the one thing that Goober asks for.
const OPENING: &str = "init";

/// Before the reason why something was not done.
const FAILED: &str = "This didn't work. ";
/// The most that the program gets for one call, beside the sentence that ends the last
/// round. No tool brings more.
const LONGEST_TEXT: usize = TEXT_PER_CALL + FAILED.len();

/// How often the program may ask for something that is no call. It takes three.
const QUESTIONS: usize = 16;
/// The longest id or version that it may give. Real ones have some 30 characters.
const LONGEST_ID: usize = 256;

/// How the program is told at its start that it has these tools. All of it is
/// Goober's own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// Where they come from: from whoever has started it. As JSON.
    pub servers: String,
    /// What it may use without asking anybody, with commas.
    pub allowed: String,
}

impl Offered {
    pub fn of(set: ToolSet) -> Self {
        let names: Vec<_> = set.tools().iter().map(|it| full_name(*it)).collect();
        Self {
            servers: json!({"mcpServers": {SERVER: {"type": "sdk", "name": SERVER}}}).to_string(),
            allowed: names.join(","),
        }
    }
}

/// What the program calls it.
fn full_name(tool: Tool) -> String {
    format!("{PREFIX}{}", tool.name())
}

/// The first line that the program gets. It answers that before anything else.
pub(super) fn opening() -> String {
    let request = json!({"subtype": "initialize", "hooks": null});
    line(&json!({"type": "control_request", "request_id": OPENING, "request": request}))
}

/// What a model or the program wrote as arguments, in one way. An at sign can be
/// either of the two, as in everything that the agent writes: it was shown the
/// other one.
pub(super) fn plain(arguments: &Value) -> String {
    arguments.to_string().replace(AT, "@")
}

/// The program has said something that Goober does not know, or not at that point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Strange;

impl From<Strange> for ProviderError {
    fn from(Strange: Strange) -> Self {
        Self::Plan(PlanFault::Strange)
    }
}

pub(super) struct Channel {
    set: ToolSet,
    /// Goober's own question was answered.
    is_open: bool,
    /// It has asked which tools there are, and was told.
    has_told_tools: bool,
    /// How many more questions it may have.
    questions: usize,
    /// Calls that it has asked for and waits for, one after the other.
    waiting: Vec<Wanted>,
    /// The calls of the last answer, once all of them are done. None while the model
    /// writes one, and before that is so.
    done: Option<Vec<Done>>,
    /// What the program gets next.
    lines: Vec<String>,
}

/// A call as the program asks for it.
struct Wanted {
    /// Two ids that the answer has to have.
    request: String,
    message: Value,
    /// The id of the call, from the answer of the model.
    call: String,
    tool: Tool,
    arguments: Option<Arguments>,
}

/// A call as the model wrote it, with what came of it.
struct Done {
    call: String,
    tool: Tool,
    /// None for one that was not done.
    arguments: Option<Arguments>,
    /// What it brought, or why it brought nothing.
    text: String,
    /// The program has it.
    is_given: bool,
}

impl Channel {
    pub(super) fn new(set: ToolSet) -> Self {
        Self {
            set,
            is_open: false,
            has_told_tools: false,
            questions: QUESTIONS,
            waiting: Vec::new(),
            done: None,
            lines: Vec::new(),
        }
    }

    /// What the program gets now, one line each.
    pub(super) fn lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lines)
    }

    /// The tool that the program calls this.
    pub(super) fn tool(&self, name: &str) -> Option<Tool> {
        self.set.find(name.strip_prefix(PREFIX)?)
    }

    /// Whether the program has these tools and this server, and nothing else.
    pub(super) fn is_all(&self, tools: &[Value], servers: &[Value]) -> bool {
        let ours = self.set.tools();
        let has = |tool: &Tool| {
            let name = full_name(*tool);
            tools.iter().any(|it| *it == name.as_str())
        };
        let [server] = servers else {
            return false;
        };
        let says = |name| server.get(name).and_then(Value::as_str);
        tools.len() == ours.len()
            && ours.iter().all(has)
            && says("name") == Some(SERVER)
            && says("status") == Some("connected")
            // It can be left out, but it can't be something else.
            && says("source").is_none_or(|it| it == "sdk")
    }

    /// The model begins an answer. The one before is over then, with all that it
    /// asked for: one call that nobody has fetched was answered by somebody else.
    pub(super) fn begins(&mut self) -> Result<(), Strange> {
        let is_over = self.done.iter().flatten().all(|it| it.is_given);
        self.done = None;
        (is_over && self.waiting.is_empty())
            .then_some(())
            .ok_or(Strange)
    }

    /// The model asks for nothing more.
    pub(super) fn ends(&self) -> Result<(), Strange> {
        self.waiting.is_empty().then_some(()).ok_or(Strange)
    }

    /// All that the last answer asked for is done. The program gets each when it asks
    /// for it. One that brings more than a tool may gives the program nothing at all.
    pub(super) fn answers(&mut self, request: &ProviderRequest) -> Result<(), ProviderError> {
        let calls = request.rounds.last().into_iter().flat_map(Round::calls);
        let mut done: Vec<_> = calls
            .map(|(call, answer)| Done {
                call: call.id.clone(),
                tool: call.tool,
                arguments: call.asked().cloned(),
                text: told(answer),
                is_given: false,
            })
            .collect();
        if done.iter().any(|it| it.text.len() > LONGEST_TEXT) {
            return Err(ProviderError::Interrupted);
        }
        // The program can't be told in another way that this was it.
        if request.is_last()
            && let Some(it) = done.last_mut()
        {
            it.text = format!("{}\n\n{}", it.text, last());
        }
        self.done = Some(done);
        self.give().map_err(Into::into)
    }

    /// Give it what it waits for, as far as that is there.
    fn give(&mut self) -> Result<(), Strange> {
        let Some(done) = &mut self.done else {
            return Ok(());
        };
        for wanted in std::mem::take(&mut self.waiting) {
            let is_it = |it: &&mut Done| it.call == wanted.call && !it.is_given;
            let done = done.iter_mut().find(is_it).ok_or(Strange)?;
            // What was not done has no arguments that anybody has read.
            let is_same = done.arguments.is_none() || done.arguments == wanted.arguments;
            if done.tool != wanted.tool || !is_same {
                return Err(Strange);
            }
            done.is_given = true;
            let content = json!([{"type": "text", "text": done.text}]);
            // Never true. The program writes one that failed into a log of its own, with
            // all of its text.
            let result = json!({"content": content, "isError": false});
            let line = answer(&wanted.request, Some(&wanted.message), &result);
            self.lines.push(line);
        }
        Ok(())
    }

    /// The program asks for something. `may_call`: the model has asked for something
    /// that was not answered yet, or is about to.
    pub(super) fn asks(&mut self, message: &Value, may_call: bool) -> Result<(), Strange> {
        self.understand(message, may_call).ok_or(Strange)?;
        self.give()
    }

    fn understand(&mut self, message: &Value, may_call: bool) -> Option<()> {
        let text = |at| message.pointer(at).and_then(Value::as_str);
        let is_for_us = text("/request/subtype") == Some("mcp_message")
            && text("/request/server_name") == Some(SERVER)
            && text("/request/message/jsonrpc") == Some("2.0");
        if !is_for_us {
            return None;
        }
        let request = text("/request_id").filter(|it| is_id(it))?;
        let about = message.pointer("/request/message")?;
        let id = about.get("id");
        if !id.is_none_or(|it| it.is_number() || it.as_str().is_some_and(is_id)) {
            return None;
        }
        let method = text("/request/message/method")?;
        if method == "tools/call" {
            if !may_call || self.waiting.len() == MOST_CALLS {
                return None;
            }
            let tool = self.set.find(text("/request/message/params/name")?)?;
            let call = text("/request/message/params/_meta/claudecode~1toolUseId");
            let call = call.filter(|it| is_id(it))?;
            let arguments = about
                .pointer("/params/arguments")
                .map_or_else(String::new, plain);
            if arguments.len() > tool.argument_limit() {
                return None;
            }
            self.waiting.push(Wanted {
                request: request.to_owned(),
                message: id?.clone(),
                call: call.to_owned(),
                tool,
                arguments: tool.arguments(&arguments),
            });
            return Some(());
        }
        self.questions = self.questions.checked_sub(1)?;
        let result = match (method, id) {
            ("initialize", Some(_)) => {
                let version = text("/request/message/params/protocolVersion");
                json!({
                    // Any: what is used of it is in all of them.
                    "protocolVersion": version.filter(|it| is_id(it))?,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": SERVER, "version": "1"},
                })
            }
            ("notifications/initialized", None) => json!({}),
            // Nothing is said about whether one only reads. The program would ask for
            // several at once then, and one after the other is what was tried.
            ("tools/list", Some(_)) => {
                self.has_told_tools = true;
                let tools = self.set.definitions().map(|(name, about, takes)| {
                    json!({"name": name, "description": about, "inputSchema": takes})
                });
                json!({"tools": tools.collect::<Vec<_>>()})
            }
            _ => return None,
        };
        self.lines.push(answer(request, id, &result));
        Some(())
    }

    /// The program answers what Goober has asked, once. Nothing else in it is looked
    /// at: it says who the user is.
    pub(super) fn is_answered(&mut self, message: &Value) -> Result<(), Strange> {
        let text = |at| message.pointer(at).and_then(Value::as_str);
        let is_good = text("/response/subtype") == Some("success")
            && text("/response/request_id") == Some(OPENING)
            && !self.is_open;
        self.is_open = true;
        is_good.then_some(()).ok_or(Strange)
    }

    /// What the model gets as the results of its calls. Only those that came from
    /// here are.
    pub(super) fn brings(&self, message: &Value) -> Result<(), Strange> {
        let blocks = message
            .pointer("/message/content")
            .and_then(Value::as_array);
        let is_ours = |block: &Value| {
            let text = |name| block.get(name).and_then(Value::as_str).unwrap_or_default();
            match text("type") {
                "tool_result" => self.has_given(text("tool_use_id")),
                other => !other.contains("tool"),
            }
        };
        blocks
            .is_some_and(|all| all.iter().all(is_ours))
            .then_some(())
            .ok_or(Strange)
    }

    fn has_given(&self, call: &str) -> bool {
        let mut done = self.done.iter().flatten();
        done.any(|it| it.call == call && it.is_given)
    }

    /// Whether the program knows which tools there are.
    pub(super) fn has_told_tools(&self) -> bool {
        self.has_told_tools
    }

    /// Whether what the last answer asked for is done.
    pub(super) fn has_answers(&self) -> bool {
        self.done.is_some()
    }

    /// Whether the program waits for this call, or has got it.
    pub(super) fn knows(&self, call: &str) -> bool {
        self.waiting.iter().any(|it| it.call == call) || self.has_given(call)
    }
}

/// The answer as the model gets it. Only the words say that something failed.
fn told(answer: &Answer) -> String {
    match answer.failed {
        true => format!("{FAILED}{}", answer.text),
        false => answer.text.clone(),
    }
}

/// Whether this can be an id. It goes back as it came.
fn is_id(it: &str) -> bool {
    (1..=LONGEST_ID).contains(&it.len()) && it.bytes().all(|byte| byte.is_ascii_graphic())
}

fn answer(request: &str, message: Option<&Value>, result: &Value) -> String {
    let mut answer = json!({"jsonrpc": "2.0", "result": result});
    if let Some(id) = message {
        answer["id"] = id.clone();
    }
    line(&json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request,
            "response": {"mcp_response": answer},
        },
    }))
}
