//! Claude, through a program on this computer that the user has signed in to with
//! a plan of theirs.
//!
//! This crate can start nothing, so somebody else does: see [`Launcher`]. Here is
//! what the program is given to read, in `writing`, what its messages mean, in
//! `reading`, and how it gets to use a tool, in `channel`.
//!
//! One process answers one reply. It has no tools of its own. An agent that has some
//! of Goober's makes a request for each round, as with every other provider. Here the
//! program keeps the conversation, so it waits in between for the next one, which has
//! only what is new. So nothing goes on before whoever counts the requests has let the
//! next one through.
//!
//! What it says is as little believed as what comes from a stranger. Only pieces of
//! an answer of the model's are text, and only what the model asks for in one is a
//! call. Everything else becomes one of the values here, and no word of the program's
//! gets any further.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use goober_secrets::Secret;

use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, PlanFault, ProviderError, ProviderId,
    ProviderRequest, Source, StopReason, Strayed,
};
use crate::tools::ROUNDS_PER_REPLY;
use reading::Reading;

mod channel;
mod reading;
mod writing;

pub use channel::Offered;

/// What to start the program with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// One word that is no option.
    pub model: String,
    /// The conversation is not in it. Whoever starts the program keeps this where
    /// nobody else can read it, and no longer than the program needs it.
    pub system: String,
    /// How many answers the program may ask its model for.
    pub turns: u32,
    /// Goober's tools. None when the agent has none.
    pub tools: Option<Offered>,
}

/// One, because nothing is there that could follow the first. With tools there is one
/// after the last round. Goober counts the rounds itself, so this is only for a program
/// that would go on without asking it.
fn turns(request: &ProviderRequest) -> u32 {
    match request.has_tools() {
        true => u32::try_from(ROUNDS_PER_REPLY).map_or(1, |rounds| rounds + 1),
        false => 1,
    }
}

/// Starts the program for one reply.
pub trait Launcher: Send + Sync {
    fn start(&self, order: Order) -> BoxFuture<'_, Result<Box<dyn Talk>, ProviderError>>;
}

/// The program while it answers: one line after the other, in both directions.
/// Dropping it ends the program.
pub trait Talk: Send {
    /// The next thing it says before it was told anything. None once that is not
    /// worth waiting for any more.
    fn first(&mut self) -> BoxFuture<'_, Option<Heard>>;

    /// The next thing it says, or that it has ended. Nothing is lost when the future
    /// is dropped before it is ready.
    fn next(&mut self) -> BoxFuture<'_, Heard>;

    /// What it has said and nobody has taken yet. None when that is all by now.
    fn left(&mut self) -> Option<Heard>;

    /// Give it this line.
    fn say(&mut self, line: String);

    /// It waits for Goober from now on, and not Goober for it.
    fn waits(&mut self);

    /// It gets what it has waited for, and with that it makes another request. An
    /// error when the user has to be asked before that.
    fn goes_on(&mut self) -> Result<(), ProviderError>;

    /// It gets no more, so it can end.
    fn close(&mut self);

    /// It has said something about the plan.
    fn learned(&mut self, news: News);

    /// Whether nothing is known of the user paying beside the plan, from when this
    /// one began until now. Any reply can have shown it, this one included.
    fn no_credits(&self) -> bool;
}

/// What comes from the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// Without its end.
    Line(Vec<u8>),
    Ended(Ending),
    /// It was silent for too long, or took too long in all. It is ended.
    TooSlow,
    /// A line or all of it was longer than any reply. It is ended.
    TooMuch,
}

/// How the program ended by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Good,
    Bad,
    /// It has not read anything of what it was given, or was given nothing yet.
    /// `organization`: this Mac has settings of an organization that do not go
    /// together with how it was started.
    Unread {
        organization: bool,
    },
}

/// What a reply has shown about the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum News {
    /// The plan pays: it was said that the user does not pay beside it.
    Fine,
    /// All of an answer is there, and nothing was said about who has paid for it.
    Answered,
    /// There is nothing left until then.
    UsedUp { resets_at: Option<SystemTime> },
    /// There is nothing left, and the user pays for this beside the plan.
    Credits { resets_at: Option<SystemTime> },
}

/// The program as a provider, for one reply: a request, and one more after each round.
/// Dropping this ends a program that waits.
///
/// A request that no program waits for starts one, for as often as `launcher` allows.
/// If there were rounds before, it reads about them in the conversation.
pub struct ClaudePlan<L> {
    launcher: L,
    waiting: Waiting,
}

/// The program between two requests of a reply. None before the first one, while it
/// answers and when it is gone.
type Waiting = Arc<Mutex<Option<Program>>>;

fn put(waiting: &Waiting, program: Option<Program>) -> Option<Program> {
    let mut place = waiting.lock().unwrap_or_else(PoisonError::into_inner);
    std::mem::replace(&mut place, program)
}

impl<L: Launcher> ClaudePlan<L> {
    pub fn new(launcher: L) -> Self {
        Self {
            launcher,
            waiting: Waiting::default(),
        }
    }

    fn stream_of(&self, program: Program) -> ChatStream {
        ChatStream(Source::Program(Box::new(PlanStream {
            program: Some(program),
            waiting: Arc::clone(&self.waiting),
            on_plan: false,
        })))
    }

    async fn begin(
        &self,
        order: Order,
        conversation: String,
        reading: Reading,
    ) -> Result<ChatStream, ProviderError> {
        let has_tools = order.tools.is_some();
        let talk = self.launcher.start(order).await?;
        let mut program = Program {
            talk,
            reading,
            is_over: false,
            broken: None,
        };
        if has_tools {
            program.talk.say(channel::opening());
            // It asks what there is before anybody has told it something. One that
            // doesn't is not told anything.
            while !program.reading.knows_tools() {
                let heard = program.talk.next().await;
                program.take(heard).map_err(|error| match error {
                    ProviderError::TimedOut => ProviderError::Plan(PlanFault::NotStarted),
                    other => other,
                })?;
            }
        }
        // It may say how it is set up before it knows anything. Then it gets
        // the conversation only if that is as it should be. One that has asked for the
        // tools by now has had the time for it.
        while !program.reading.is_checked() {
            let heard = match has_tools {
                true => program.talk.left(),
                false => program.talk.first().await,
            };
            let Some(heard) = heard else {
                break;
            };
            program.take(heard)?;
        }
        program.reading.told();
        program.talk.say(conversation);
        Ok(self.stream_of(program))
    }
}

impl<L: Launcher> ChatProvider for ClaudePlan<L> {
    fn id(&self) -> ProviderId {
        ProviderId::ClaudePlan
    }

    /// There is no key, and nothing is tried again. How long a reply can be is up to
    /// the program.
    ///
    /// An error from here says that this request was not sent.
    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        _key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        // One that nobody goes on with ends here.
        if let Some(mut program) = put(&self.waiting, None)
            && program.waits_for(request)
        {
            let goes_on = program.goes_on(request);
            let goes_on = goes_on.map(|()| self.stream_of(program));
            return Box::pin(async { goes_on });
        }
        let order = is_model(&request.model).then(|| Order {
            model: request.model.clone(),
            system: writing::instructions(request),
            turns: turns(request),
            tools: request
                .tools
                .filter(|_| request.has_tools())
                .map(|offer| Offered::of(offer.set)),
        });
        let conversation = writing::conversation(request);
        let reading = Reading::new(request);
        Box::pin(async move {
            let order = order.ok_or(ProviderError::ModelNotFound)?;
            self.begin(order, conversation, reading).await
        })
    }

    fn waits_for(&self, request: &ProviderRequest) -> bool {
        let mut place = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        place.as_mut().is_some_and(|it| it.waits_for(request))
    }

    fn strays(&self) -> BoxFuture<'_, Strayed> {
        Box::pin(async {
            if let Some(program) = put(&self.waiting, None) {
                let mut watched = Watched {
                    program: Some(program),
                    waiting: &self.waiting,
                };
                if let Some(strayed) = watched.strays().await {
                    return strayed;
                }
            }
            // Nobody is there who could.
            std::future::pending().await
        })
    }
}

/// A program that waits, while somebody listens to it. It goes on waiting when nobody
/// does any more.
struct Watched<'a> {
    program: Option<Program>,
    waiting: &'a Waiting,
}

impl Watched<'_> {
    /// Returns when it does not wait any more, and has ended it by then. None when it
    /// had to wait for too long.
    async fn strays(&mut self) -> Option<Strayed> {
        let program = self.program.as_mut()?;
        let error = loop {
            if let Some(error) = program.broken {
                break error;
            }
            let heard = program.talk.next().await;
            program.broken = program.take(heard).err();
        };
        let mut program = self.program.take()?;
        if program.has_waited_too_long() {
            return None;
        }
        program.catch_up();
        Some(Strayed {
            error,
            further: program.further(),
            on_plan: program.is_on_plan(),
        })
    }
}

impl Drop for Watched<'_> {
    fn drop(&mut self) {
        if let Some(program) = self.program.take() {
            put(self.waiting, Some(program));
        }
    }
}

/// Whether this can be the name of a model. It becomes an argument of a program.
fn is_model(name: &str) -> bool {
    let is_fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '[' | ']');
    (1..=100).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(is_fine)
}

/// The program of one reply. Dropping it ends it.
struct Program {
    talk: Box<dyn Talk>,
    reading: Reading,
    /// It says nothing more, or nothing more that counts.
    is_over: bool,
    /// What was wrong with something that it has said while nobody listened.
    broken: Option<ProviderError>,
}

impl Program {
    fn take(&mut self, heard: Heard) -> Result<(), ProviderError> {
        let is_line = matches!(heard, Heard::Line(_));
        let has_spoken = is_line || heard == Heard::TooMuch;
        let taken = match heard {
            Heard::Line(line) => self.reading.line(&line),
            Heard::Ended(ending) => self.reading.ended(ending),
            Heard::TooSlow => Err(ProviderError::TimedOut),
            Heard::TooMuch => Err(ProviderError::BadResponse),
        };
        if has_spoken && taken.is_err() {
            self.reading.is_wrong();
        }
        // After an answer that was cut nobody waits for more, so the program is ended.
        self.is_over = !is_line || taken.is_err() || self.reading.is_cut();
        self.pass_on_news();
        if !self.is_over {
            self.pass_on_lines();
            if self.reading.has_result() {
                self.talk.close();
            }
        }
        taken
    }

    /// How many requests the program can have made beyond the one that it was given
    /// something for. Nobody can tell whether it was ended in time, so it counts.
    fn further(&self) -> u64 {
        u64::from(self.reading.is_beyond())
    }

    fn pass_on_news(&mut self) {
        for news in self.reading.news() {
            self.talk.learned(news);
        }
    }

    fn pass_on_lines(&mut self) {
        for line in self.reading.lines() {
            self.talk.say(line);
        }
    }

    /// Take what it has said by now. After its end, which can be a line that is wrong,
    /// only what is about the plan counts.
    fn catch_up(&mut self) {
        while let Some(heard) = self.talk.left() {
            if !self.is_over {
                self.broken = self.take(heard).err();
            } else if let Heard::Line(line) = heard {
                self.reading.line_after_the_end(&line);
                self.pass_on_news();
            }
        }
    }

    /// It was only made to wait for too long. That is no fault of its own, and another
    /// one can take its place.
    fn has_waited_too_long(&self) -> bool {
        self.broken == Some(ProviderError::TimedOut)
    }

    /// Whether it has all of this but the answers of the last round. One that has done
    /// something wrong meanwhile still counts, because that is how the reply ends.
    fn waits_for(&mut self, request: &ProviderRequest) -> bool {
        self.catch_up();
        !self.has_waited_too_long() && self.reading.waits_for(request)
    }

    /// Give it what the last round has brought, after [`Self::waits_for`]. When it has
    /// done something wrong by then it gets nothing, and that is how this request ends.
    fn goes_on(&mut self, request: &ProviderRequest) -> Result<(), ProviderError> {
        if self.broken.is_some() {
            // The request that is counted now stands for the one that it can have made
            // by itself. This one never goes.
            self.reading.counts_as_asked();
            return Ok(());
        }
        self.reading.goes_on(request)?;
        self.talk.goes_on()?;
        self.pass_on_lines();
        Ok(())
    }

    /// Whether the plan has paid for the last answer. It has to be known: the program
    /// has said how it is set up, the plan has not refused this, and nobody has seen
    /// that the user pays beside it.
    fn is_on_plan(&self) -> bool {
        self.reading.is_paid_by_plan() && self.talk.no_credits()
    }
}

/// The answer to one request on its way in.
pub(super) struct PlanStream {
    /// None once it waits for the next request.
    program: Option<Program>,
    /// Where it does that.
    waiting: Waiting,
    /// Whether the plan has paid for this, for when it does.
    on_plan: bool,
}

impl PlanStream {
    pub(super) async fn next(&mut self) -> Option<Chunk> {
        loop {
            let program = self.program.as_mut()?;
            if let Some(chunk) = program.reading.chunk() {
                match chunk {
                    Chunk::Done(StopReason::ToolUse) => self.wait(),
                    // Also when the program would say more.
                    Chunk::Done(_) => program.is_over = true,
                    _ => {}
                }
                return Some(chunk);
            }
            if let Some(error) = program.broken.take() {
                return Some(Chunk::Error(error));
            }
            if program.is_over {
                return None;
            }
            let heard = program.talk.next().await;
            program.broken = program.take(heard).err();
        }
    }

    /// The program waits for the next request from now on.
    fn wait(&mut self) {
        let Some(mut program) = self.program.take() else {
            return;
        };
        program.talk.waits();
        program.catch_up();
        self.on_plan = program.is_on_plan();
        put(&self.waiting, Some(program));
    }

    /// See [`ChatStream::further`]. A program that waits has made none.
    pub(super) fn further(&self) -> u64 {
        self.program.as_ref().map_or(0, Program::further)
    }

    /// See [`ChatStream::may_have_begun`]. One that waits has ended with an answer.
    pub(super) fn may_have_begun(&self) -> bool {
        let program = self.program.as_ref();
        program.is_none_or(|it| it.reading.has_worked())
    }

    /// Whether the plan has paid for this, now that nobody wants more of it.
    pub(super) fn on_plan(&mut self) -> bool {
        let Some(program) = &mut self.program else {
            return self.on_plan;
        };
        // Stopped by the user, for example. What it had said by then counts.
        program.catch_up();
        program.is_on_plan()
    }
}

#[cfg(test)]
mod tests;
