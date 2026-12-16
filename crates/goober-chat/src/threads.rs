//! What an agent is shown of a thread.
//!
//! A thread is a side conversation that branched from a message. It begins with
//! everything up to that message, and goes on with what was said in it. What it
//! branched from can be a thread too, and then all of this holds once more. So
//! there is nothing to do for each level: the caller lists what the thread
//! inherited, however many lines that comes from, and what is its own.
//!
//! The inherited part gives the same blocks as it does in the conversation it
//! comes from, because both are made by the same function from the same entries.
//! The caller's side of that is to leave out what was said after the branch,
//! there as well as here.

use crate::context::{Entry, Render, Viewer, add, render as render_line};

/// The view of one agent. `inherited` is the conversation that the thread
/// branched from, up to and with the message it branched from.
pub fn render(viewer: &Viewer, inherited: &[Entry], own: &[Entry]) -> Render {
    let mut render = render_line(viewer, inherited);
    render.shared = render.blocks.len();
    add(&mut render.blocks, viewer, own);
    render
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Speaker;
    use crate::testing::{AGENTS, Numbers, agent, conversation, says, user, viewer};

    /// A line of a tree: what it inherited, and what is its own.
    struct Line {
        inherited: Vec<Entry>,
        own: Vec<Entry>,
    }

    impl Line {
        fn view(&self, viewer: &Viewer) -> Render {
            render(viewer, &self.inherited, &self.own)
        }

        fn all(&self) -> Vec<Entry> {
            self.inherited.iter().chain(&self.own).cloned().collect()
        }
    }

    #[test]
    fn a_child_begins_like_its_parent_at_every_depth() {
        let mut compared = 0;
        for seed in 0..200 {
            let mut numbers = Numbers(seed);
            let mut parent = Line {
                inherited: Vec::new(),
                own: conversation(seed),
            };
            for depth in 1..=5 {
                // From any of its own entries, also the first and the last.
                let at = 1 + numbers.below(parent.own.len());
                let child = Line {
                    inherited: [&parent.inherited[..], &parent.own[..at]].concat(),
                    own: conversation(seed * 10 + depth),
                };
                for name in AGENTS {
                    let viewer = viewer(name);
                    let (above, view) = (parent.view(&viewer), child.view(&viewer));
                    assert_eq!(view.system, above.system);
                    assert_eq!(view.blocks[..view.shared], above.blocks[..view.shared]);
                    // One block for each entry, and the opening line if there is
                    // one, which is the parent's too.
                    let opening = view.blocks.len() - child.all().len();
                    assert!(opening <= 1);
                    assert_eq!(view.shared, child.inherited.len() + opening);
                    // It is what the same entries give in one line.
                    let line = render_line(&viewer, &child.all());
                    assert_eq!(view.blocks, line.blocks);
                    compared += 1;
                }
                parent = child;
            }
        }
        assert_eq!(compared, 200 * 5 * AGENTS.len());
    }

    #[test]
    fn the_shared_part_is_cached_by_itself() {
        let inherited = [
            says(user(), "Hello."),
            says(agent("ana"), "Hello to you."),
            says(agent("ben"), "And to you."),
        ];
        let at = |own: &[Entry]| {
            let view = render(&viewer("ana"), &inherited, own);
            assert_eq!(view.shared, 3);
            view.request("model").breakpoints
        };
        // Those of the conversation it comes from, if that ended at the branch.
        let there = render_line(&viewer("ana"), &inherited).request("model");
        assert_eq!(there.breakpoints, [1, 2]);
        assert_eq!(at(&[]), there.breakpoints);
        let asked = says(user(), "And here?");
        assert_eq!(at(std::slice::from_ref(&asked)), [1, 2, 3]);
        let more = [asked, says(agent("ana"), "Yes."), says(user(), "Good.")];
        // Never more than a provider takes.
        assert_eq!(at(&more), [1, 2, 4, 5]);
    }

    /// The opening line is there when the agent spoke first, and then it is
    /// part of what is shared. A thread that inherited nothing has its own.
    #[test]
    fn the_opening_line_is_shared() {
        let first = [says(agent("ana"), "I was here first.")];
        let own = [says(user(), "Indeed.")];
        let view = render(&viewer("ana"), &first, &own);
        assert_eq!((view.shared, view.blocks.len()), (2, 3));
        let alone = render(&viewer("ana"), &[], &first);
        assert_eq!((alone.shared, alone.blocks.len()), (0, 2));
        let notice = says(Speaker::App, "Somebody did not reply.");
        assert_eq!(render(&viewer("ana"), &[notice], &first).shared, 1);
    }
}
