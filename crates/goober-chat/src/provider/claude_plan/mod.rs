//! Claude, through a program on this computer that the user has signed in to with
//! a plan of theirs.
//!
//! This crate can start nothing, so somebody else does: see [`Launcher`]. Here is
//! what the program is given to read, in `writing`, and what its messages mean, in
//! `reading`. One process answers one request. It has no tools, and nothing that it
//! says is ever done.
//!
//! What it says is as little believed as what comes from a stranger. Only pieces of
//! an answer of the model's are text. Everything else becomes one of the values
//! here, and no word of the program's gets any further.

use std::time::SystemTime;

use goober_secrets::Secret;

use super::{
    BoxFuture, ChatProvider, ChatStream, Chunk, ProviderError, ProviderId, ProviderRequest, Source,
};
use reading::Reading;

mod reading;
mod writing;

/// How many answers the program may ask its model for. One, because nothing is
/// there that could follow the first.
const TURNS: u32 = 1;
/// The tools that it may have.
const TOOLS: &[&str] = &[];

/// What to start the program with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// One word that is no option.
    pub model: String,
    /// The conversation is not in it. Whoever starts the program keeps this where
    /// nobody else can read it, and no longer than the program needs it.
    pub system: String,
    pub turns: u32,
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

/// The program as a provider, for as many requests as `launcher` allows.
pub struct ClaudePlan<L>(L);

impl<L: Launcher> ClaudePlan<L> {
    pub fn new(launcher: L) -> Self {
        Self(launcher)
    }
}

impl<L: Launcher> ChatProvider for ClaudePlan<L> {
    fn id(&self) -> ProviderId {
        ProviderId::ClaudePlan
    }

    /// There is no key, and nothing is tried again. How long a reply can be is up to
    /// the program.
    ///
    /// An error from here says that the conversation was not sent.
    fn stream<'a>(
        &'a self,
        request: &ProviderRequest,
        _key: &'a Secret,
    ) -> BoxFuture<'a, Result<ChatStream, ProviderError>> {
        let order = is_model(&request.model).then(|| Order {
            model: request.model.clone(),
            system: writing::instructions(request),
            turns: TURNS,
        });
        let conversation = writing::conversation(request);
        let reading = Reading::new(request, TOOLS);
        Box::pin(async move {
            let order = order.ok_or(ProviderError::ModelNotFound)?;
            let talk = self.0.start(order).await?;
            let mut stream = PlanStream {
                talk,
                reading,
                is_over: false,
            };
            // It may say how it is set up before it knows anything. Then it gets
            // the conversation only if that is as it should be.
            while !stream.reading.is_checked() {
                let Some(heard) = stream.talk.first().await else {
                    break;
                };
                stream.take(heard)?;
            }
            stream.reading.told();
            stream.talk.say(conversation);
            Ok(ChatStream(Source::Program(Box::new(stream))))
        })
    }
}

/// Whether this can be the name of a model. It becomes an argument of a program.
fn is_model(name: &str) -> bool {
    let is_fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '[' | ']');
    (1..=100).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(is_fine)
}

/// A reply of the program on its way in.
pub(super) struct PlanStream {
    talk: Box<dyn Talk>,
    reading: Reading,
    is_over: bool,
}

impl PlanStream {
    pub(super) async fn next(&mut self) -> Option<Chunk> {
        loop {
            if let Some(chunk) = self.reading.chunk() {
                return Some(chunk);
            }
            if self.is_over {
                return None;
            }
            let heard = self.talk.next().await;
            match self.take(heard) {
                Ok(is_over) => self.is_over = is_over,
                Err(error) => {
                    self.is_over = true;
                    return Some(Chunk::Error(error));
                }
            }
        }
    }

    /// Whether that was the end.
    fn take(&mut self, heard: Heard) -> Result<bool, ProviderError> {
        let taken = match heard {
            Heard::Line(line) => self.reading.line(&line).map(|()| false),
            Heard::Ended(ending) => self.reading.ended(ending).map(|()| true),
            Heard::TooSlow => Err(ProviderError::TimedOut),
            Heard::TooMuch => Err(ProviderError::BadResponse),
        };
        self.pass_on_news();
        if taken? {
            return Ok(true);
        }
        if self.reading.has_result() {
            self.talk.close();
        }
        // Then the program is ended, because nobody waits for more of it.
        Ok(self.reading.is_cut())
    }

    /// How many requests the program can have made beyond the one that it was started
    /// for. After an answer that was cut it makes the next one within milliseconds, so
    /// it is not always ended in time. Nobody can tell, so it counts.
    pub(super) fn further(&self) -> u64 {
        u64::from(self.reading.is_cut())
    }

    fn pass_on_news(&mut self) {
        for news in self.reading.news() {
            self.talk.learned(news);
        }
    }

    /// Whether the plan has paid for this, now that nobody wants more of it. It has
    /// to be known: the program has said how it is set up, the plan has not refused
    /// this, and nobody has seen that the user pays beside it.
    pub(super) fn on_plan(&mut self) -> bool {
        // Stopped by the user, for example. What it had said by then counts. After its
        // end, which can be a line that is wrong, only what is about the plan does.
        while let Some(heard) = self.talk.left() {
            if !self.is_over {
                self.is_over = self.take(heard).unwrap_or(true);
            } else if let Heard::Line(line) = heard {
                self.reading.line_after_the_end(&line);
                self.pass_on_news();
            }
        }
        self.reading.is_paid_by_plan() && self.talk.no_credits()
    }
}

#[cfg(test)]
mod tests;
