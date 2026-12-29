use std::sync::LazyLock;

use super::*;
use crate::context::{Body, Entry, Render, Speaker, Viewer, render};
use crate::decision::{Decision, Said, Writer};
use crate::rounds::{Answer, Asked};
use crate::skills::Skill;
use crate::testing::{AGENTS, Numbers, agent, conversation, handle, says, user, viewer};
use crate::thread_merge::{Content, Line, Merge};
use crate::tokens::KnownPrefixes;
use crate::tools::{self, Support, ToolSet};

const ALL: [Part; 6] = Part::ALL;
const ANTHROPIC: ProviderId = ProviderId::Anthropic;
const MODEL: &str = "claude-opus-5-5";

fn came_back(content: Content) -> Entry {
    Entry::Merge(Merge {
        version: 1,
        from: Line::Main,
        at: Some((5, agent("ana"))),
        landed: None,
        title: Some(Body::Text("Which beans".to_owned())),
        content,
    })
}

fn ana() -> Viewer {
    Viewer {
        suggest_tasks: true,
        raise_decisions: true,
        ..viewer("ana")
    }
}

/// One of everything that a prompt can have.
fn everything() -> Vec<Entry> {
    let text = |text: &str| Body::Text(text.to_owned());
    vec![
        says(user(), "What should I plant?"),
        says(agent("ana"), "Beans."),
        came_back(Content::Recap(text("Runner beans, because of the wall."))),
        Entry::ProfileEdit {
            user: handle("pat"),
            about: text("I have a balcony."),
        },
        says(Speaker::App, "ben did not reply again."),
        came_back(Content::Note(text("Start with the soil."))),
        Entry::Decision(Decision {
            version: 1,
            number: 4,
            question: (Writer::Assistant, text("Which wall?")),
            said: Said::Decided(Writer::User, text("The one in the south.")),
        }),
        says(agent("ben"), "The wall faces north."),
        Entry::WithSkill {
            user: handle("pat"),
            body: text("/water the beans"),
            skill: Skill {
                name: "water".to_owned(),
                text: "Look at the soil first.".to_owned(),
            },
        },
    ]
}

/// Taken apart once, because that takes longer than most tests here.
fn prices() -> &'static Prices {
    static PRICES: LazyLock<Prices> = LazyLock::new(Prices::built_in);
    &PRICES
}

fn reading(view: &Render, known: Option<&KnownPrefix>) -> Reading {
    let request = view.clone().request(MODEL);
    read(ANTHROPIC, &request, &view.parts(), prices(), known)
}

fn sum(reading: &Reading) -> u64 {
    ALL.iter().map(|part| reading.shares.of(*part)).sum()
}

fn size(view: &Render) -> u64 {
    let blocks = view.blocks.iter().map(|block| length(&block.text));
    let system = view.system.iter().map(|text| length(text));
    system.chain(blocks).sum()
}

/// What a part takes up is what goes away when it is left out. So nothing in
/// here knows how a prompt is put together.
#[test]
fn each_part_is_what_the_render_writes_for_it() {
    let all = render(&ana(), &everything());
    let without = |part: Part| {
        let (mut viewer, mut entries) = (ana(), everything());
        match part {
            Part::Instructions => viewer.persona = String::new(),
            Part::Profile => viewer.about_user = String::new(),
            Part::Plan => {
                viewer.suggest_tasks = false;
                viewer.raise_decisions = false;
            }
            Part::Conversation | Part::Threads | Part::Files => {}
        }
        entries.retain(|entry| {
            part != match entry {
                Entry::Message { .. } | Entry::WithSkill { .. } => Part::Conversation,
                Entry::ProfileEdit { .. } => Part::Profile,
                Entry::Merge(_) => Part::Threads,
                Entry::Decision(_) => Part::Plan,
            }
        });
        size(&render(&viewer, &entries))
    };
    // How to read the conversation is an instruction that is always there.
    let always = {
        let bare = Viewer {
            persona: String::new(),
            about_user: String::new(),
            suggest_tasks: false,
            raise_decisions: false,
            ..ana()
        };
        size(&render(&bare, &[]))
    };
    let reading = reading(&all, None);
    for part in ALL {
        let mut bytes = size(&all) - without(part);
        if part == Part::Instructions {
            bytes += always;
        }
        // Only while a reply is written, and not in what the render writes.
        assert_eq!(bytes == 0, part == Part::Files, "{part:?} is in it");
        let share = reading.shares.of(part);
        let estimated = [bytes / 3, bytes.div_ceil(3)];
        assert!(estimated.contains(&share), "{part:?}: {share} of {bytes}");
    }
    assert_eq!(reading.context.tokens, size(&all).div_ceil(3));
    assert_eq!(sum(&reading), reading.context.tokens);
    assert_eq!(reading.context.window, Some(1_000_000));
    assert!(!reading.counted);
}

#[test]
fn the_parts_are_always_the_total() {
    let mut counted = 0;
    for seed in 0..200 {
        let mut numbers = Numbers(seed);
        let mut entries = conversation(seed);
        for _ in 0..numbers.below(3) {
            let at = numbers.below(entries.len() + 1);
            let text = Body::Text("Beans. ".repeat(numbers.below(40)));
            entries.insert(at, came_back(Content::Recap(text)));
        }
        for name in AGENTS {
            let view = render(&viewer(name), &entries);
            let request = view.clone().request(MODEL);
            // What was counted some blocks ago, and at the very end.
            for blocks in [0, numbers.below(entries.len()), request.blocks.len()] {
                let mut earlier = view.clone();
                earlier.blocks.truncate(blocks);
                let tokens = 1 + numbers.next() % 300_000;
                let known = KnownPrefix::new(&earlier.request(MODEL), tokens);
                let books = KnownPrefix::recorded(&request, blocks, tokens, false);
                for known in [None, Some(&known), books.as_ref()] {
                    let reading = reading(&view, known);
                    assert_eq!(sum(&reading), reading.context.tokens, "seed {seed}");
                    let quoted = quote(ANTHROPIC, &request, prices(), known);
                    if reading.counted {
                        assert_eq!(reading.context.tokens, tokens);
                        counted += 1;
                    } else {
                        assert_eq!(reading.context, quoted.context);
                    }
                }
            }
        }
    }
    assert!(counted > 0);
    let huge = [u64::MAX, 1, 0, u64::MAX, 7, 3];
    let shares = Shares::split(u64::MAX, huge).0;
    assert_eq!(
        shares.iter().map(|it| u128::from(*it)).sum::<u128>(),
        u128::from(u64::MAX)
    );
    assert_eq!(Shares::split(5, [0; 6]).of(Part::Instructions), 5);
}

/// While a reply takes several requests, the tools count as instructions and
/// what they bring has a part of its own.
#[test]
fn meter_counts_tools_and_what_they_bring() {
    let view = render(&ana(), &everything());
    let read = |request: &ProviderRequest, known: Option<&KnownPrefix>| {
        let reading = read(ANTHROPIC, request, &view.parts(), prices(), known);
        assert_eq!(sum(&reading), reading.context.tokens);
        reading
    };
    let plain = view.clone().request(MODEL);
    let without = read(&plain, None);
    let offered = plain.offering(ToolSet::files(), Support::Yes);
    let with = read(&offered, None);
    let grew = |part| with.shares.of(part) - without.shares.of(part);
    let tools = bytes_of_tools(&offered) / 3;
    assert!(tools > 500, "with what the provider says about them");
    assert!(grew(Part::Instructions).abs_diff(tools) <= 1);
    assert_eq!(with.shares.of(Part::Files), 0);

    let asked = Asked::scripted("Let me look.", &[("read_file", r#"{"path":"beans.md"}"#)]);
    let file = "Beans need sun.\n".repeat(200);
    let round = asked.expect("a call").answered(vec![Answer::new(&file)]);
    let second = offered.clone().after(round);
    let reading = read(&second, None);
    let brought = file.len() as u64 / 3;
    assert!(reading.shares.of(Part::Files) >= brought);
    assert!(reading.shares.of(Part::Files) < brought + 100);
    // The rest is where it was, as far as rounding goes.
    for part in ALL.into_iter().filter(|it| *it != Part::Files) {
        let moved = reading.shares.of(part).abs_diff(with.shares.of(part));
        assert!(moved <= 1, "{part:?}");
    }

    // With the first one counted, only the round is guessed.
    let known = KnownPrefix::new(&offered, 9_000);
    assert_eq!(read(&offered, Some(&known)).context.tokens, 9_000);
    let after = read(&second, Some(&known));
    assert!(!after.counted);
    assert!((9_000 + brought..9_100 + brought).contains(&after.context.tokens));
    // Once the provider counted that one as well, it is no guess, and what it
    // said is of no use for the conversation without the round.
    let known = KnownPrefix::new(&second, 9_876);
    let counted = read(&second, Some(&known));
    assert_eq!((counted.counted, counted.context.tokens), (true, 9_876));
    assert!(!known.begins(&offered));

    // The last request has one sentence more, and that is an instruction.
    let last = read(&second.last(), Some(&known));
    assert!(!last.counted);
    let end = tools::last().len() as u64;
    assert_eq!(last.context.tokens, 9_876 + end.div_ceil(3));
}

/// Only what the provider counted is called that, and only until anything else
/// is said.
#[test]
fn counted_is_what_the_provider_said_and_nothing_else() {
    let asked = vec![says(user(), "What should I plant?")];
    let first = render(&ana(), &asked);
    let mut known = KnownPrefixes::default();
    known.add(KnownPrefix::new(&first.clone().request(MODEL), 1_234));

    let read = |viewer: &Viewer, entries: &[Entry], model: &str| {
        let view = render(viewer, entries);
        let request = view.clone().request(model);
        let known = known.longest(&request);
        super::read(ANTHROPIC, &request, &view.parts(), prices(), known)
    };
    let is = |reading: Reading| (reading.counted, reading.context.tokens);

    // At once, and with the reply that it was counted for. The reply is not in
    // the number, because it was not in what the provider counted.
    assert_eq!(is(read(&ana(), &asked, MODEL)), (true, 1_234));
    let mut said = asked.clone();
    said.push(says(agent("ana"), "Beans, and then some more beans."));
    assert_eq!(is(read(&ana(), &said, MODEL)), (true, 1_234));

    // Two of its own replies: one of them was in no prompt that was counted.
    let mut twice = said.clone();
    twice.push(says(agent("ana"), "And lettuce."));
    assert!(!read(&ana(), &twice, MODEL).counted);
    // Somebody else said something, or a thread came back.
    for more in [
        says(user(), "Good."),
        says(agent("ben"), "Not quite."),
        came_back(Content::Recap(Body::Text("Beans.".to_owned()))),
    ] {
        let mut entries = said.clone();
        entries.push(more);
        let (counted, tokens) = is(read(&ana(), &entries, MODEL));
        assert!(!counted && tokens > 1_234, "it goes on from the count");
    }

    // Another model, another persona, something deleted, somebody else.
    assert!(!read(&ana(), &said, "claude-other").counted);
    let edited = Viewer {
        persona: "You plan balconies.".to_owned(),
        ..ana()
    };
    assert!(!read(&edited, &said, MODEL).counted);
    let mut purged = said.clone();
    purged[0] = Entry::Message {
        speaker: user(),
        body: Body::Purged,
    };
    assert!(!read(&ana(), &purged, MODEL).counted);
    assert!(!read(&viewer("ben"), &said, MODEL).counted);
}

/// A count that is only in the books is a better guess, and never more than one.
#[test]
fn a_recorded_count_is_a_guess_and_no_money() {
    let long = "The beans need sun. ".repeat(400);
    let mut entries = vec![says(user(), &long)];
    entries.push(says(agent("ana"), "Beans."));
    let view = render(&ana(), &entries);
    let request = view.clone().request(MODEL);
    let cold = quote(ANTHROPIC, &request, prices(), None);

    let books = KnownPrefix::recorded(&request, 1, 1_600, false).expect("fits");
    let reading = reading(&view, Some(&books));
    assert!(!reading.counted, "the books do not prove what was counted");
    assert_eq!(reading.context.tokens, 1_600 + 7_u64.div_ceil(3));
    assert!(reading.context.tokens < cold.context.tokens);
    let quoted = quote(ANTHROPIC, &request, prices(), Some(&books));
    assert_eq!(
        quoted.context, reading.context,
        "a request is refused by this number"
    );
    assert_eq!(
        quoted.reserve, cold.reserve,
        "what is set aside stays the most it can cost"
    );

    // With another persona it is still about right for a long conversation, and
    // useless for one that is mostly persona.
    assert!(KnownPrefix::recorded(&request, 1, 1_600, true).is_none());
    let longer = render(&ana(), &[says(user(), &long.repeat(4))]).request(MODEL);
    assert!(KnownPrefix::recorded(&longer, 1, 6_400, true).is_some());
    assert!(KnownPrefix::recorded(&request, 3, 1_600, false).is_none());
}

#[test]
fn a_model_without_a_known_window_has_none_here() {
    let view = render(&ana(), &everything());
    let request = view.clone().request("somebody/their-model");
    let fireworks = ProviderId::Fireworks;
    let reading = read(fireworks, &request, &view.parts(), prices(), None);
    assert_eq!(reading.context.window, None);
    assert!(reading.context.tokens > 0 && !reading.context.nearly_full());
}
