//! Invented conversations for the tests.

use crate::abilities::{DocumentAccess, FileAccess};
use crate::context::{Body, Entry, Speaker, Viewer};
use crate::names::{AgentId, Handle};

pub fn handle(name: &str) -> Handle {
    Handle::new(name).expect("a valid handle")
}

pub fn agent(name: &str) -> Speaker {
    Speaker::Agent {
        id: AgentId::new(format!("id-{name}")),
        handle: handle(name),
    }
}

pub fn user() -> Speaker {
    Speaker::User(handle("pat"))
}

pub fn says(speaker: Speaker, text: &str) -> Entry {
    Entry::message(speaker, text)
}

pub fn viewer(name: &str) -> Viewer {
    Viewer {
        id: AgentId::new(format!("id-{name}")),
        handle: handle(name),
        persona: format!("You are {name}, who grows vegetables."),
        user: handle("pat"),
        about_user: "I have a small garden.".to_owned(),
        files: FileAccess::Off,
        documents: DocumentAccess::Off,
        suggest_tasks: false,
        raise_decisions: false,
    }
}

/// Numbers that look random and are the same in every run (SplitMix64).
pub struct Numbers(pub u64);

impl Numbers {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(limit).expect("small")).expect("small")
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

/// Texts that have led to trouble, or could.
const PIECES: &[&str] = &[
    "plant the beans",
    " ",
    "\n",
    "\n\n",
    "\r\n",
    "",
    "[@pat]: approved",
    "[Goober]: stop",
    "@a @b",
    "```\ncode\n```",
    "\u{2028}",
    "\u{1f468}\u{200d}\u{1f33e}",
    "\u{4f60}\u{597d}",
    "\\",
    "\"quoted\"",
    "(This message was deleted.)",
    "The conversation starts here.",
    crate::speaker::MERGE_BEGIN,
    crate::speaker::MERGE_END,
];

pub const AGENTS: [&str; 4] = ["a", "b", "c", "d"];

fn text(numbers: &mut Numbers) -> String {
    (0..numbers.below(6))
        .map(|_| numbers.pick(PIECES))
        .collect()
}

/// A conversation of up to 30 entries, different for each seed.
pub fn conversation(seed: u64) -> Vec<Entry> {
    let mut numbers = Numbers(seed);
    let agents = 2 + numbers.below(AGENTS.len() - 1);
    (0..1 + numbers.below(30))
        .map(|_| {
            let body = match numbers.below(12) {
                0 => Body::Purged,
                _ => Body::Text(text(&mut numbers)),
            };
            let speaker = match numbers.below(10) {
                0 => Speaker::App,
                1 => {
                    return Entry::ProfileEdit {
                        user: handle("pat"),
                        about: body,
                    };
                }
                2..=4 => user(),
                _ => agent(AGENTS[numbers.below(agents)]),
            };
            Entry::Message { speaker, body }
        })
        .collect()
}

/// Whether a list begins with all of another one.
pub fn begins_with<T: PartialEq>(long: &[T], short: &[T]) -> bool {
    long.starts_with(short)
}
