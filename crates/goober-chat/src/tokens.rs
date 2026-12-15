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
//! The first number can still be too low in theory: a tokenizer that rewrites
//! text before it splits it can turn a rare character into several. Then the
//! reply costs more than was reserved, and the spending limits treat that as a
//! reason to ask before the next request.

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::provider::ProviderRequest;

/// For what surrounds the whole conversation.
const PER_REQUEST: u64 = 512;
/// For what surrounds a block: its role, and where it starts and ends.
const PER_BLOCK: u64 = 16;
/// English and code have three to four bytes per token, Chinese three or less.
const LIKELY_BYTES_PER_TOKEN: u64 = 3;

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
/// Keep the one of the agent's last reply and pass it with the next request. It
/// is only used if that request begins with the very same blocks, so an outdated
/// one does no harm. After a restart there is none, and the first request of
/// each agent is estimated without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPrefix {
    blocks: usize,
    fingerprint: u64,
    tokens: u64,
}

impl KnownPrefix {
    pub(crate) fn new(request: &ProviderRequest, tokens: u64) -> Self {
        let blocks = request.blocks.len();
        Self {
            blocks,
            fingerprint: fingerprint(request, blocks),
            tokens,
        }
    }

    fn begins(&self, request: &ProviderRequest) -> bool {
        self.blocks <= request.blocks.len() && fingerprint(request, self.blocks) == self.fingerprint
    }
}

/// Not secure, and only compared within this process.
fn fingerprint(request: &ProviderRequest, blocks: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    request.model.hash(&mut hasher);
    request.system.hash(&mut hasher);
    for block in &request.blocks[..blocks] {
        (block.role, &block.text).hash(&mut hasher);
    }
    hasher.finish()
}

pub(crate) fn estimate(request: &ProviderRequest, known: Option<&KnownPrefix>) -> Estimate {
    let length = |text: &String| u64::try_from(text.len()).unwrap_or(u64::MAX);
    let (tokens, new, bytes) = match known.filter(|known| known.begins(request)) {
        Some(known) => (known.tokens, &request.blocks[known.blocks..], 0),
        None => (
            0,
            &request.blocks[..],
            request.system.iter().map(length).sum(),
        ),
    };
    let bytes = new
        .iter()
        .map(|block| length(&block.text))
        .fold(bytes, u64::saturating_add);
    let around = u64::try_from(new.len())
        .unwrap_or(u64::MAX)
        .saturating_mul(PER_BLOCK);
    Estimate {
        at_most: tokens
            .saturating_add(bytes)
            .saturating_add(around)
            .saturating_add(PER_REQUEST),
        likely: tokens.saturating_add(bytes.div_ceil(LIKELY_BYTES_PER_TOKEN)),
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
}
