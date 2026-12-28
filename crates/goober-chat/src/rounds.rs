//! A reply that takes several requests.
//!
//! A model that wants to use a tool ends its answer there. What it wrote is an
//! [`Asked`]. The caller does what it asks for and gives the answers, and both
//! together are a [`Round`]. The next request has all the rounds so far after the
//! conversation, and the model goes on from there.
//!
//! Rounds are in memory while the reply is written and nowhere else. Nothing
//! here can be printed: what a tool brought back is the user's, and what a model
//! thought is for its provider only. The conversation keeps the last answer.
//!
//! A call comes from the field that a provider has for it and never from the
//! text of a reply. Only what was read here goes back: the text, the tool, its
//! arguments written anew, and the id of the call. No JSON of a provider is
//! passed on.

use std::collections::HashSet;
use std::fmt;

use serde_json::{Value, json};

use crate::provider::{Chunk, ProviderError, ProviderRequest, StopReason};
use crate::tokens::length;
use crate::tools::{Arguments, CALLS_PER_ROUND, MOST_CALLS, Tool, ToolSet};

/// The longest id of a call. Most have some 30 characters, but some companies
/// put something of their own into it that they want back.
const LONGEST_ID: usize = 16 * 1024;
/// What is kept of one answer until the next request. Real ones have a few
/// thousand tokens.
const MOST_KEPT: usize = 1 << 20;

/// Stands for an answer without text.
const NOTHING: &str = "(This is empty.)";
/// For a call that nobody answered.
const NOT_DONE: &str = "This was not done.";
/// For arguments that the tool does not take.
const DOES_NOT_FIT: &str = "This was not done, because the arguments are not what the tool takes. Look at its \
     description and try again.";
/// Stands for something that was read and had to go.
const GONE: &str = "What this brought is not here any more.";
/// For one call too many.
const TOO_MANY: &str = "This was not done, because it was too much at once. Ask for it again if \
     you still need it.";

/// What a model wrote, and what it wants before it goes on.
#[derive(Clone, PartialEq, Eq)]
pub struct Asked {
    steps: Vec<Step>,
    /// How many tokens it wrote, thinking included, as far as that is known.
    pub(crate) wrote: Option<u64>,
}

/// One round of a reply: what the model wrote, and the answer to each call.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Round {
    steps: Vec<Step>,
    /// One for each call, in the same order.
    answers: Vec<Answer>,
    pub(crate) wrote: Option<u64>,
}

/// What a tool brought back.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Answer {
    pub(crate) text: String,
    pub(crate) failed: bool,
}

/// In the order in which the model wrote it. Some providers want that back as it
/// was.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Step {
    Thinking(Thinking),
    Text(String, Option<Phase>),
    Call(Call),
}

/// What some of OpenAI's models call a text of theirs. It goes back with the text,
/// or they take a word on the way for their answer.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Phase {
    Commentary,
    FinalAnswer,
}

impl Phase {
    /// None for a word that nobody here knows.
    pub(crate) fn of(name: &str) -> Option<Self> {
        let all = [Self::Commentary, Self::FinalAnswer];
        all.into_iter().find(|it| it.as_str() == name)
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Commentary => "commentary",
            Self::FinalAnswer => "final_answer",
        }
    }
}

/// What a model thought before it asked. Nobody reads it. It goes back because
/// some models can't go on without it, and some providers refuse a conversation
/// in which it is missing.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Thinking {
    /// The provider knows by the signature that it is unchanged. The text can be
    /// empty, and then the signature holds all of it.
    Signed { text: String, signature: String },
    /// Only the provider can read it.
    Hidden(String),
    /// The same, with the name that the provider has for it.
    Named { id: String, data: String },
    /// Without a signature.
    Plain(String),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Call {
    pub(crate) id: String,
    pub(crate) tool: Tool,
    /// None for a call that is not done, with the answer to it.
    asks: Result<Arguments, &'static str>,
}

impl Call {
    /// What it asks for. None for a call that is not done.
    pub(crate) fn asked(&self) -> Option<&Arguments> {
        self.asks.as_ref().ok()
    }

    /// The arguments, written anew. Nothing of what did not fit goes back.
    pub(crate) fn arguments(&self) -> Value {
        let known = self.asks.as_ref().ok();
        known
            .and_then(|it| serde_json::to_value(it).ok())
            .unwrap_or_else(|| json!({}))
    }
}

impl Answer {
    pub fn new(text: impl Into<String>) -> Self {
        Self::of(text.into(), false)
    }

    /// What went wrong. The model can try something else.
    pub fn failed(text: impl Into<String>) -> Self {
        Self::of(text.into(), true)
    }

    fn of(text: String, failed: bool) -> Self {
        // Not every provider takes one without text.
        let text = if text.trim().is_empty() {
            NOTHING.to_owned()
        } else {
            text
        };
        Self { text, failed }
    }
}

impl Asked {
    /// What to do, in this order. At most [`CALLS_PER_ROUND`], and there can be
    /// none: calls that make no sense are answered here.
    pub fn calls(&self) -> impl Iterator<Item = &Arguments> {
        calls(&self.steps).filter_map(|call| call.asks.as_ref().ok())
    }

    /// How many bytes of the next request are taken by what a provider wants
    /// back with each call. They count like text that a tool brought.
    pub fn overhead(&self) -> usize {
        ids(&self.steps)
    }

    /// `answers` has one for each of [`calls`](Self::calls), in the same order.
    #[must_use]
    pub fn answered(self, answers: Vec<Answer>) -> Round {
        let mut given = answers.into_iter();
        let answers = calls(&self.steps).map(|call| match call.asks {
            Ok(_) => given.next().unwrap_or_else(|| Answer::failed(NOT_DONE)),
            Err(why) => Answer::failed(why),
        });
        let answers = answers.collect();
        Round {
            steps: self.steps,
            answers,
            wrote: self.wrote,
        }
    }

    /// What a test wants a model to say and to ask for: calls by the name of the
    /// tool and its arguments as JSON. None if no model could ask for it.
    #[cfg(any(test, feature = "fake-provider"))]
    pub fn scripted(text: &str, calls: &[(&str, &str)]) -> Option<Self> {
        let mut gathering = Gathering::new(Some(ToolSet::files_and_plan()), false);
        gathering.text(text).ok()?;
        for (name, arguments) in calls {
            let at = gathering.call(name).ok()?;
            gathering.arguments(at, arguments).ok()?;
        }
        gathering.complete_all();
        match gathering.end(StopReason::ToolUse).swap_remove(0) {
            Chunk::Asks(asked) => Some(asked),
            _ => None,
        }
    }
}

impl Round {
    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// Each call with its answer.
    pub(crate) fn calls(&self) -> impl Iterator<Item = (&Call, &Answer)> {
        calls(&self.steps).zip(&self.answers)
    }

    /// Whether it answers this, whatever the answers are.
    pub(crate) fn is_of(&self, asked: &Asked) -> bool {
        self.steps == asked.steps
    }

    /// Whether the agent wanted to write something. Also when that was refused:
    /// it has to know that too.
    pub(crate) fn has_written(&self) -> bool {
        calls(&self.steps).any(|call| call.tool.writes_in_goober())
    }

    /// Whether there is something in it that was read and is still there.
    pub(crate) fn has_read(&self) -> bool {
        let gone = Answer::failed(GONE);
        self.calls()
            .any(|(call, answer)| !call.tool.writes_in_goober() && *answer != gone)
    }

    /// The same without what was read, for when there is no room for it or no
    /// time. None when nothing is left then.
    ///
    /// A round in which the agent wrote something stays, or it would not know
    /// that it did and would do it again. Its other calls stay as well, because
    /// a provider wants back what the agent said, and an answer to each.
    pub fn without_read(mut self) -> Option<Self> {
        if !self.has_written() {
            return None;
        }
        let all = calls(&self.steps).zip(&mut self.answers);
        for (_, answer) in all.filter(|(call, _)| !call.tool.writes_in_goober()) {
            *answer = Answer::failed(GONE);
        }
        Some(self)
    }

    /// How many bytes the tools brought into the conversation, with what goes
    /// back for each call. This is what [`Room`](crate::tools::Room) counts.
    pub fn text(&self) -> usize {
        let answers = self.calls().filter(|(call, _)| call.asks.is_ok());
        answers.map(|(_, it)| it.text.len()).sum::<usize>() + ids(&self.steps)
    }

    /// All of the answers in bytes, with those that were given here.
    pub(crate) fn answers(&self) -> u64 {
        let answers = self.answers.iter().map(|it| length(&it.text));
        answers.sum::<u64>() + u64::try_from(ids(&self.steps)).unwrap_or(u64::MAX)
    }

    /// What the model wrote, in bytes. What it thought is in it, also where
    /// only the provider can read it.
    pub(crate) fn written(&self) -> u64 {
        let bytes = |step: &Step| match step {
            Step::Text(text, _) => length(text),
            Step::Thinking(Thinking::Signed { text, signature }) => {
                length(text) + length(signature)
            }
            Step::Thinking(Thinking::Named { id, data }) => length(id) + length(data),
            Step::Thinking(Thinking::Hidden(text) | Thinking::Plain(text)) => length(text),
            Step::Call(call) => length(call.tool.name()) + length(&call.arguments().to_string()),
        };
        self.steps.iter().map(bytes).sum()
    }

    /// Into how many pieces it falls for a provider that has one for each call
    /// and one for each answer, beside the two messages.
    pub(crate) fn pieces(&self) -> u64 {
        2 * u64::try_from(self.answers.len()).unwrap_or(u64::MAX) + 2
    }

    /// The most that [`pieces`](Self::pieces) can be.
    pub(crate) const MOST_PIECES: u64 = 2 * MOST_CALLS as u64 + 2;
    /// The most that the answers given here can have together.
    pub(crate) const MOST_OF_OURS: u64 = MOST_CALLS as u64 * longest_of_ours();
}

const fn longest_of_ours() -> u64 {
    let all = [NOT_DONE, DOES_NOT_FIT, TOO_MANY, NOTHING, GONE];
    let (mut longest, mut at) = (0, 0);
    while at < all.len() {
        if all[at].len() > longest {
            longest = all[at].len();
        }
        at += 1;
    }
    longest as u64
}

fn calls(steps: &[Step]) -> impl Iterator<Item = &Call> {
    steps.iter().filter_map(|step| match step {
        Step::Call(call) => Some(call),
        Step::Thinking(_) | Step::Text(..) => None,
    })
}

/// Twice, because the answer has it as well.
fn ids(steps: &[Step]) -> usize {
    calls(steps).map(|call| 2 * call.id.len()).sum()
}

impl fmt::Debug for Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Asked({} calls)", calls(&self.steps).count())
    }
}

impl fmt::Debug for Round {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Round({} calls)", self.answers.len())
    }
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Answer({} bytes)", self.text.len())
    }
}

/// A stream that cannot be a call of a tool that was offered. All of the reply
/// is refused, and nothing of it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Refused;

impl From<Refused> for Chunk {
    fn from(Refused: Refused) -> Self {
        Self::Error(ProviderError::BadResponse)
    }
}

/// Puts an answer together while it arrives, for both formats. Nothing of a
/// call leaves this before the answer is complete.
pub(crate) struct Gathering {
    /// None when no call is allowed.
    set: Option<ToolSet>,
    /// A company keeps to its own rules, and is held to them. A proxy passes on
    /// what others made up.
    strict: bool,
    /// The ids of earlier rounds.
    taken: HashSet<String>,
    steps: Vec<Part>,
    /// The last step takes more of the same.
    open: bool,
    kept: usize,
    has_text: bool,
    /// It asked for something, although it must not.
    uninvited: bool,
}

enum Part {
    Thinking(Thinking),
    Text(String, Option<Phase>),
    Call(Partial),
}

struct Partial {
    id: String,
    tool: Tool,
    arguments: String,
    is_complete: bool,
}

impl Gathering {
    pub(crate) fn for_request(request: &ProviderRequest, strict: bool) -> Self {
        let offer = request.tools.filter(|offer| !offer.closed);
        let mut gathering = Self::new(offer.map(|offer| offer.set), strict);
        let calls = request.rounds.iter().flat_map(Round::calls);
        gathering.taken = calls.map(|(call, _)| call.id.clone()).collect();
        gathering
    }

    fn new(set: Option<ToolSet>, strict: bool) -> Self {
        Self {
            set,
            strict,
            taken: HashSet::new(),
            steps: Vec::new(),
            open: false,
            kept: 0,
            has_text: false,
            uninvited: false,
        }
    }

    /// What comes next is a step of its own.
    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    fn keep(&mut self, bytes: usize) -> Result<(), Refused> {
        self.kept = self.kept.saturating_add(bytes);
        (self.kept <= MOST_KEPT).then_some(()).ok_or(Refused)
    }

    pub(crate) fn text(&mut self, piece: &str) -> Result<(), Refused> {
        self.has_text |= !piece.trim().is_empty();
        if self.set.is_none() || piece.is_empty() {
            return Ok(());
        }
        self.keep(piece.len())?;
        match self.steps.last_mut() {
            Some(Part::Text(text, _)) if self.open => text.push_str(piece),
            _ => self.steps.push(Part::Text(piece.to_owned(), None)),
        }
        self.open = true;
        Ok(())
    }

    /// What the model calls the text that it has just written.
    pub(crate) fn phase(&mut self, phase: Option<Phase>) {
        if let Some(Part::Text(_, of)) = self.steps.last_mut() {
            *of = phase;
        }
        self.open = false;
    }

    /// Thinking that comes with a signature after it.
    pub(crate) fn signed(&mut self, piece: &str, signed: &str) -> Result<(), Refused> {
        if self.set.is_none() {
            return Ok(());
        }
        self.keep(piece.len() + signed.len())?;
        match self.steps.last_mut() {
            Some(Part::Thinking(Thinking::Signed { text, signature })) if self.open => {
                text.push_str(piece);
                signature.push_str(signed);
            }
            _ => self.steps.push(Part::Thinking(Thinking::Signed {
                text: piece.to_owned(),
                signature: signed.to_owned(),
            })),
        }
        self.open = true;
        Ok(())
    }

    pub(crate) fn hidden(&mut self, data: &str) -> Result<(), Refused> {
        if self.set.is_none() || data.is_empty() {
            return Ok(());
        }
        self.keep(data.len())?;
        let hidden = Thinking::Hidden(data.to_owned());
        self.steps.push(Part::Thinking(hidden));
        self.open = false;
        Ok(())
    }

    /// Without its data the provider has nothing to go by, and refuses the name.
    pub(crate) fn named(&mut self, id: &str, data: &str) -> Result<(), Refused> {
        if self.set.is_none() || id.is_empty() || data.is_empty() {
            return Ok(());
        }
        self.keep(id.len() + data.len())?;
        self.steps.push(Part::Thinking(Thinking::Named {
            id: id.to_owned(),
            data: data.to_owned(),
        }));
        self.open = false;
        Ok(())
    }

    pub(crate) fn plain(&mut self, piece: &str) -> Result<(), Refused> {
        if self.set.is_none() || piece.is_empty() {
            return Ok(());
        }
        self.keep(piece.len())?;
        // In one piece, whatever came in between: the format has one field.
        let plain = self.steps.iter_mut().find_map(|it| match it {
            Part::Thinking(Thinking::Plain(text)) => Some(text),
            _ => None,
        });
        match plain {
            Some(text) => text.push_str(piece),
            None => {
                let plain = Thinking::Plain(piece.to_owned());
                self.steps.push(Part::Thinking(plain));
                self.open = false;
            }
        }
        Ok(())
    }

    /// Begins a call. The result stands for it from here on.
    pub(crate) fn call(&mut self, name: &str) -> Result<usize, Refused> {
        self.open = false;
        let Some(set) = self.set else {
            self.uninvited = true;
            return Ok(usize::MAX);
        };
        let tool = set.find(name).ok_or(Refused)?;
        let so_far = |it: &&Part| matches!(it, Part::Call(_));
        if self.steps.iter().filter(so_far).count() == MOST_CALLS {
            return Err(Refused);
        }
        self.steps.push(Part::Call(Partial {
            id: String::new(),
            tool,
            arguments: String::new(),
            is_complete: false,
        }));
        Ok(self.steps.len() - 1)
    }

    fn at(&mut self, at: usize) -> Option<&mut Partial> {
        match self.steps.get_mut(at)? {
            Part::Call(partial) => Some(partial),
            Part::Thinking(_) | Part::Text(..) => None,
        }
    }

    pub(crate) fn id_of(&mut self, at: usize) -> Option<&str> {
        self.at(at).map(|it| it.id.as_str())
    }

    pub(crate) fn tool_of(&mut self, at: usize) -> Option<Tool> {
        self.at(at).map(|it| it.tool)
    }

    pub(crate) fn id(&mut self, at: usize, id: &str) -> Result<(), Refused> {
        self.keep(id.len())?;
        if let Some(partial) = self.at(at) {
            partial.id = id.to_owned();
        }
        Ok(())
    }

    pub(crate) fn arguments(&mut self, at: usize, piece: &str) -> Result<(), Refused> {
        self.keep(piece.len())?;
        let Some(partial) = self.at(at) else {
            return Ok(());
        };
        if partial.arguments.len() + piece.len() > partial.tool.argument_limit() {
            return Err(Refused);
        }
        partial.arguments.push_str(piece);
        Ok(())
    }

    pub(crate) fn complete(&mut self, at: usize) {
        if let Some(partial) = self.at(at) {
            partial.is_complete = true;
        }
    }

    /// For a format that does not say when a call is complete.
    pub(crate) fn complete_all(&mut self) {
        for at in 0..self.steps.len() {
            self.complete(at);
        }
    }

    /// The last chunks of a reply that ended for this reason. What is there goes
    /// before what the reason says about it: some proxies say that a reply is
    /// done when it asks for something.
    pub(crate) fn end(&mut self, reason: StopReason) -> Vec<Chunk> {
        let is_cut = match reason {
            StopReason::MaxTokens | StopReason::ContextWindow | StopReason::Refusal => true,
            StopReason::EndTurn | StopReason::ToolUse | StopReason::Other => false,
        };
        // The last call may be only the half of it.
        if is_cut {
            return vec![Chunk::Done(reason)];
        }
        let steps = std::mem::take(&mut self.steps);
        if steps.iter().any(|it| matches!(it, Part::Call(_))) {
            return match self.asked(steps) {
                Ok(asked) => vec![Chunk::Asks(asked), Chunk::Done(StopReason::ToolUse)],
                Err(refused) => vec![refused.into()],
            };
        }
        vec![match (self.uninvited, reason, self.has_text) {
            // It has answered as well, and that is what counts.
            (true, _, true) | (_, StopReason::ToolUse, true) => Chunk::Done(StopReason::EndTurn),
            (true, _, false) => Refused.into(),
            (false, StopReason::ToolUse, false) => Chunk::Done(StopReason::Other),
            (false, reason, _) => Chunk::Done(reason),
        }]
    }

    fn asked(&mut self, parts: Vec<Part>) -> Result<Asked, Refused> {
        let mut steps = Vec::with_capacity(parts.len());
        let mut here = HashSet::new();
        let mut left = CALLS_PER_ROUND;
        for part in parts {
            steps.push(match part {
                // A provider refuses it when it goes back, and nothing is lost.
                Part::Text(text, _) if text.trim().is_empty() => continue,
                Part::Text(text, phase) => Step::Text(text, phase),
                // The provider can't tell that it is unchanged.
                Part::Thinking(Thinking::Signed { signature, .. }) if signature.is_empty() => {
                    continue;
                }
                Part::Thinking(thinking) => Step::Thinking(thinking),
                Part::Call(call) => {
                    if !call.is_complete {
                        return Err(Refused);
                    }
                    let asks = match call.tool.arguments(&call.arguments) {
                        None => Err(DOES_NOT_FIT),
                        Some(_) if left == 0 => Err(TOO_MANY),
                        Some(arguments) => {
                            left -= 1;
                            Ok(arguments)
                        }
                    };
                    Step::Call(Call {
                        id: self.id_for(call.id, &mut here)?,
                        tool: call.tool,
                        asks,
                    })
                }
            });
        }
        Ok(Asked { steps, wrote: None })
    }

    /// The id that goes back with the answer. The one that came if it can be
    /// used, or one of Goober's own, which only has to be another one each time.
    fn id_for(&mut self, id: String, here: &mut HashSet<String>) -> Result<String, Refused> {
        let is_plain = id.bytes().all(|byte| byte.is_ascii_graphic());
        let fits = !id.is_empty() && id.len() <= LONGEST_ID && is_plain;
        if fits && !here.contains(&id) && !self.taken.contains(&id) {
            here.insert(id.clone());
            return Ok(id);
        }
        if self.strict && (!fits || here.contains(&id)) {
            return Err(Refused);
        }
        // Nine letters and digits, which every company takes.
        let mut own = (1_u32..).map(|number| format!("goober{number:03}"));
        let own = own
            .find(|own| !here.contains(own) && !self.taken.contains(own))
            .ok_or(Refused)?;
        here.insert(own.clone());
        Ok(own)
    }
}

#[cfg(test)]
#[path = "rounds_tests.rs"]
mod tests;
