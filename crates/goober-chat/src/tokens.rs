//! How many tokens a request has, before anybody has counted them.
//!
//! Two numbers are needed, and one cannot serve for both:
//!
//! - For money, one that is not too low. The tokenizers of these models work on
//!   the bytes of the text, and a token is at least one byte. So a text has at
//!   most as many tokens as bytes, whatever it is written in. English has about
//!   a quarter of that, Chinese a third or more, rare characters and emoji come
//!   close to it. Something is added for what a provider puts around each
//!   message.
//! - For the size of the conversation, one that is about right, because the
//!   other would call a conversation full at a fraction of its real limit.
//!
//! Both get better after the first reply. The provider says how long the prompt
//! was, and the next prompt starts with the same blocks, so only what is new has
//! to be estimated. See [`KnownPrefix`].
//!
//! For the size of the conversation, and for nothing else, a count that is only
//! in the books does as well: see [`KnownPrefix::recorded`]. Without it every
//! conversation would look up to a third longer after a restart.
//!
//! The first number can still be too low in theory: a tokenizer that rewrites
//! text before it splits it can turn a rare character into several. Then the
//! reply costs more than was reserved, and the spending limits treat that as a
//! reason to ask before the next request.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::provider::ProviderRequest;
use crate::rounds::Round;
use crate::tools;

/// For what surrounds the whole conversation.
const PER_REQUEST: u64 = 512;
/// For what surrounds a block: its role, and where it starts and ends.
const PER_BLOCK: u64 = 16;
/// English and code have three to four bytes per token, Chinese three or less.
const LIKELY_BYTES_PER_TOKEN: u64 = 3;
/// For what a provider tells its model about tools beside the tools themselves.
/// Anthropic publishes 285 to 675 tokens, the others nothing.
const FOR_TOOLS: u64 = 1_024;
const LIKELY_FOR_TOOLS: u64 = 500;

/// The number of tokens of a prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Estimate {
    /// Not fewer than there are. For money.
    pub at_most: u64,
    /// About as many as there are. For the size of the conversation.
    pub likely: u64,
}

/// What a provider said about the length of an earlier prompt of the same agent.
///
/// Keep them in [`KnownPrefixes`] and pass the one that fits with the next
/// request. It is only used if that request begins with the very same blocks, so
/// an outdated one does no harm. After a restart there is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPrefix {
    /// Of the conversation, and then the rounds after it, each for one.
    pub(crate) blocks: usize,
    /// None for one from the books, which nobody can compare with the request.
    fingerprint: Option<u64>,
    pub(crate) tokens: u64,
    /// The fingerprint of all blocks but the last one, when that was the list of
    /// plan documents. The next request has another list, and begins with these.
    before_list: Option<u64>,
    /// The provider also counted something that is not in these blocks.
    is_more: bool,
}

impl KnownPrefix {
    pub(crate) fn new(request: &ProviderRequest, tokens: u64) -> Self {
        let blocks = pieces(request);
        // With rounds after it the count is of much more than what is before the
        // list. The first request of the same reply had none, and is known too.
        let is_first = request.has_list && request.rounds.is_empty();
        Self {
            blocks,
            fingerprint: Some(fingerprint(request, blocks)),
            tokens,
            before_list: is_first.then(|| fingerprint(request, blocks - 1)),
            is_more: false,
        }
    }

    /// The same for a request that begins with these blocks and goes on without
    /// this list. It counts the list too, so it says a little more than there is,
    /// and never less.
    fn without_list(&self) -> Option<Self> {
        self.before_list.map(|fingerprint| Self {
            blocks: self.blocks - 1,
            fingerprint: Some(fingerprint),
            tokens: self.tokens,
            before_list: None,
            is_more: true,
        })
    }

    /// What the books say about the first `blocks` blocks of this request. Good
    /// enough for the size of the conversation. Money is reserved without it.
    ///
    /// The caller knows that it was the same model and that nothing was deleted
    /// since. `told_anew` says that what the agent is told before the
    /// conversation may have changed. That is a small part of a long prompt. Of
    /// a short one it can be most, and then the count is of no use.
    pub fn recorded(
        request: &ProviderRequest,
        blocks: usize,
        tokens: u64,
        told_anew: bool,
    ) -> Option<Self> {
        let system = bytes(&request.system).saturating_add(bytes_of_tools(request));
        let shown = request.blocks.get(..blocks)?;
        let shown = shown.iter().map(|block| length(&block.text)).sum::<u64>();
        (!told_anew || system.saturating_mul(10) <= shown).then_some(Self {
            blocks,
            fingerprint: None,
            tokens,
            before_list: None,
            is_more: false,
        })
    }

    /// How many blocks the prompt had, and how many tokens.
    pub fn count(&self) -> (usize, u64) {
        (self.blocks, self.tokens)
    }

    /// Whether the provider counted exactly this text, and not just one that was
    /// in its place.
    pub(crate) fn is_certain(&self) -> bool {
        self.fingerprint.is_some()
    }

    /// Whether it counted this text and nothing beside it.
    pub(crate) fn is_exact(&self) -> bool {
        self.is_certain() && !self.is_more
    }

    pub(crate) fn begins(&self, request: &ProviderRequest) -> bool {
        self.blocks <= pieces(request)
            && self
                .fingerprint
                .is_none_or(|it| it == fingerprint(request, self.blocks))
    }
}

/// What providers said about the prompts of one agent in one session.
///
/// Its threads share their beginning with the main line and with each other. How
/// long a prompt is depends on what is in it and not on where it was sent from,
/// so the number from one line is as good in another that begins with the same
/// blocks. That is why there is more than the last one here: the main line has
/// gone on since most threads branched from it.
#[derive(Debug, Clone, Default)]
pub struct KnownPrefixes(VecDeque<KnownPrefix>);

impl KnownPrefixes {
    /// The oldest go first. Without one that fits, a request is only estimated
    /// higher than need be.
    const MOST: usize = 1_000;

    pub fn add(&mut self, known: KnownPrefix) {
        for known in known.without_list().into_iter().chain([known]) {
            self.0.retain(|it| it != &known);
            if self.0.len() == Self::MOST {
                self.0.pop_front();
            }
            self.0.push_back(known);
        }
    }

    /// The longest one that the request begins with. Reads the request once,
    /// however many there are.
    pub fn longest(&self, request: &ProviderRequest) -> Option<&KnownPrefix> {
        let mut by_length: Vec<_> = self.0.iter().collect();
        by_length.sort_by_key(|known| known.blocks);
        let mut by_length = by_length.into_iter().peekable();
        let mut found = None;
        for (blocks, fingerprint) in fingerprints(request).enumerate() {
            while let Some(known) = by_length.next_if(|known| known.blocks == blocks) {
                if known.fingerprint == Some(fingerprint) {
                    found = Some(known);
                }
            }
        }
        found
    }
}

fn fingerprint(request: &ProviderRequest, blocks: usize) -> u64 {
    fingerprints(request).nth(blocks).unwrap_or_default()
}

/// How many blocks and rounds a request has.
fn pieces(request: &ProviderRequest) -> usize {
    request.blocks.len() + request.rounds.len()
}

/// One for each number of blocks at the start of the request, from 0 on, and
/// then for its rounds. Not secure, and only compared within this process.
fn fingerprints(request: &ProviderRequest) -> impl Iterator<Item = u64> {
    let mut hasher = DefaultHasher::new();
    request.model.hash(&mut hasher);
    request.system.hash(&mut hasher);
    request.tools.map(|offer| offer.set).hash(&mut hasher);
    let none = hasher.finish();
    let blocks = request.blocks.len();
    let all = (0..pieces(request)).map(move |at| {
        match request.blocks.get(at) {
            Some(block) => (block.role, &block.text).hash(&mut hasher),
            None => request.rounds[at - blocks].hash(&mut hasher),
        }
        hasher.finish()
    });
    std::iter::once(none).chain(all)
}

pub(crate) fn length(text: &str) -> u64 {
    u64::try_from(text.len()).unwrap_or(u64::MAX)
}

fn bytes(texts: &[String]) -> u64 {
    texts.iter().map(|text| length(text)).sum()
}

/// The tools of a request, as if they were text. So the meter can put them
/// beside the texts.
pub(crate) fn bytes_of_tools(request: &ProviderRequest) -> u64 {
    let around = LIKELY_FOR_TOOLS * LIKELY_BYTES_PER_TOKEN;
    request.tools.map_or(0, |offer| offer.set.size() + around)
}

/// The sentence that ends the last request of a reply.
pub(crate) fn bytes_of_the_end(request: &ProviderRequest) -> u64 {
    let last = request.is_last().then(tools::last);
    last.map_or(0, |last| length(&last))
}

/// A round, as if all of it were text. A model can have thought more than it
/// gave back, and that is read again as well.
pub(crate) fn bytes_of_a_round(request: &ProviderRequest, round: &Round) -> u64 {
    let wrote = round.wrote.unwrap_or(0).min(request.max_tokens.into());
    let written = round.written().max(wrote * LIKELY_BYTES_PER_TOKEN);
    written.saturating_add(round.answers())
}

/// The most tokens that a round can add. What the model wrote was at most as
/// long as it was allowed to be, also if nobody said how long it was.
fn most_of_a_round(request: &ProviderRequest, round: &Round) -> u64 {
    let longest = u64::from(request.max_tokens);
    let written = round.written().max(round.wrote.unwrap_or(longest));
    let around = round.pieces() * PER_BLOCK;
    written.min(longest) + around + round.answers()
}

/// The most that any one round can add beside what its tools bring. A request
/// that goes by what the provider counted before has a new allowance on top.
pub(crate) fn most_of_any_round(max_tokens: u32) -> u64 {
    let around = Round::MOST_PIECES * PER_BLOCK + Round::MOST_OF_OURS;
    u64::from(max_tokens) + around + PER_REQUEST
}

/// The most that allowing no more calls can add.
pub(crate) fn most_of_the_end() -> u64 {
    length(&tools::last()) + PER_BLOCK
}

pub(crate) fn estimate(request: &ProviderRequest, known: Option<&KnownPrefix>) -> Estimate {
    let known = known.filter(|known| known.begins(request));
    let tools = request.tools.map_or(0, |offer| offer.set.size());
    // What is known of the request, and what there is beside that.
    let new = |known: Option<&KnownPrefix>| {
        let from = known.map_or(0, |known| known.blocks);
        let (blocks, rounds) = (&request.blocks, &request.rounds);
        let blocks_at = from.min(blocks.len());
        (&blocks[blocks_at..], &rounds[from - blocks_at..])
    };

    let certain = known.filter(|known| known.is_certain());
    let (blocks, rounds) = new(certain);
    let mut at_most = match certain {
        Some(known) => known.tokens,
        None if request.tools.is_none() => bytes(&request.system),
        None => bytes(&request.system) + tools + FOR_TOOLS,
    };
    let blocks = blocks.iter().map(|it| length(&it.text) + PER_BLOCK);
    let rounds = rounds.iter().map(|it| most_of_a_round(request, it));
    let end = request.is_last().then(most_of_the_end);
    for more in blocks.chain(rounds).chain(end).chain([PER_REQUEST]) {
        at_most = at_most.saturating_add(more);
    }

    let (blocks, rounds) = new(known);
    let (tokens, mut size) = match known {
        Some(known) => (known.tokens, 0),
        None => (0, bytes(&request.system) + bytes_of_tools(request)),
    };
    let blocks = blocks.iter().map(|it| length(&it.text));
    let rounds = rounds.iter().map(|it| bytes_of_a_round(request, it));
    for more in blocks.chain(rounds).chain([bytes_of_the_end(request)]) {
        size += more;
    }
    Estimate {
        at_most,
        likely: tokens.saturating_add(size.div_ceil(LIKELY_BYTES_PER_TOKEN)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{Block, Role};

    fn request(texts: &[&str]) -> ProviderRequest {
        let blocks = texts
            .iter()
            .map(|text| Block {
                role: Role::User,
                text: (*text).to_owned(),
            })
            .collect();
        ProviderRequest::new(
            "model".to_owned(),
            vec!["system".to_owned()],
            blocks,
            vec![],
        )
    }

    #[test]
    fn at_most_one_token_per_byte() {
        // A tokenizer that knows none of these makes one token of each byte.
        for text in [
            "plain English text",
            "\u{4f60}\u{597d}\u{4e16}\u{754c}",
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{1f3fd}",
            "\u{e01}\u{e33}\u{e49}",
            "fn f<'a>(x: &'a [u8]) -> Option<&'a u8> { x.get(0x1F) }",
            "\u{0}\u{1}\u{fffd}",
        ] {
            let text = text.repeat(1_000);
            let bytes = u64::try_from(text.len()).expect("small");
            assert!(estimate(&request(&[&text]), None).at_most >= bytes);
        }
        // Many short messages: what surrounds them counts as well.
        let many = vec!["a"; 1_000];
        assert!(estimate(&request(&many), None).at_most >= 1_000 * (1 + 8));
    }

    #[test]
    fn a_known_prefix_is_not_estimated_again() {
        let long = "x".repeat(30_000);
        let first = request(&[&long, "b"]);
        let known = KnownPrefix::new(&first, 7_000);
        let cold = estimate(&first, None);
        assert!(cold.at_most > 30_000);
        let next = request(&[&long, "b", "1234"]);
        let warm = estimate(&next, Some(&known));
        assert_eq!(warm.at_most, 7_000 + 4 + PER_BLOCK + PER_REQUEST);
        assert_eq!(warm.likely, 7_002);
        assert_eq!(estimate(&first, Some(&known)).likely, 7_000);

        // Anything else before the end, and it says nothing.
        let shorter = request(&[&long]);
        let changed = request(&[&long, "c", "1234"]);
        let mut other_model = next.clone();
        other_model.model = "other".to_owned();
        let mut other_system = next.clone();
        other_system.system = vec!["else".to_owned()];
        let mut other_role = next;
        other_role.blocks[0].role = Role::Assistant;
        for other in [shorter, changed, other_model, other_system, other_role] {
            assert_eq!(estimate(&other, Some(&known)), estimate(&other, None));
        }
    }

    /// A thread that branched from the middle of a conversation is measured by
    /// the last reply before the branch, whatever was said there since.
    #[test]
    fn the_longest_known_prefix_is_used() {
        let mut known = KnownPrefixes::default();
        assert_eq!(known.longest(&request(&["a"])), None);
        let line = ["a", "b", "c", "d", "e"];
        for (blocks, tokens) in [(5, 50), (1, 10), (3, 30)] {
            known.add(KnownPrefix::new(&request(&line[..blocks]), tokens));
        }
        let tokens = |texts: &[&str]| known.longest(&request(texts)).map(|it| it.tokens);
        assert_eq!(tokens(&line), Some(50));
        assert_eq!(tokens(&["a", "b", "c", "d", "in a thread"]), Some(30));
        assert_eq!(tokens(&["a", "b", "in another"]), Some(10));
        assert_eq!(tokens(&["b", "c"]), None);
        assert_eq!(tokens(&[]), None);
        // Only what comes after it is guessed.
        let thread = request(&["a", "b", "c", "d", "in a thread"]);
        let estimated = estimate(&thread, known.longest(&thread)).at_most;
        assert_eq!(estimated, 30 + 12 + 2 * PER_BLOCK + PER_REQUEST);
    }

    #[test]
    fn known_prefixes_do_not_pile_up() {
        let mut known = KnownPrefixes::default();
        let text = |number: usize| number.to_string();
        for number in 0..KnownPrefixes::MOST + 5 {
            for _ in 0..2 {
                known.add(KnownPrefix::new(&request(&[&text(number)]), 1));
            }
        }
        assert_eq!(known.0.len(), KnownPrefixes::MOST);
        assert!(known.longest(&request(&[&text(4)])).is_none());
        assert!(known.longest(&request(&[&text(5)])).is_some());
    }
}
