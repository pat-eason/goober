//! What Goober itself says about each kind of item, and how the kinds stand to
//! each other. Nothing here depends on what somebody wrote. `docs/INBOX.md` says
//! the same to the user, and a test compares the two.

use goober_protocol::inbox::{InboxAnswer, InboxKind, InboxOffer, InboxPlace, InboxWait};

pub(super) struct Words {
    /// 1 before 2 before 3. Within a class the oldest is first.
    pub(super) class: u8,
    /// The app has the name of the tool where this begins with "A coding agent".
    pub(super) title: &'static str,
    /// What waits because of it.
    pub(super) waits: &'static str,
    pub(super) place: InboxPlace,
    /// On the button that goes there.
    pub(super) open: &'static str,
    /// How it can be put off.
    pub(super) wait: Option<InboxWait>,
}

/// The one table of the kinds.
pub(super) fn of(kind: InboxKind) -> Words {
    use InboxKind::*;
    use InboxWait::{Time, TimeOrChange};
    let (class, title, waits, (place, open), wait) = match kind {
        RunAsks => (
            1,
            "A coding agent waits for your answer",
            "It has stopped until you answer in its terminal.",
            (InboxPlace::Run, "Open terminal"),
            Some(TimeOrChange),
        ),
        BurstAsks => (
            1,
            "Agents wait for your yes to go on",
            "The agents have stopped until you answer.",
            (InboxPlace::Chat, "Open chat"),
            Some(Time),
        ),
        BurstDayLimit => (
            1,
            "Your limit for today stops the agents",
            "The agents have stopped until you raise the limit or a new day begins.",
            (InboxPlace::Limits, "Open limits"),
            Some(Time),
        ),
        PlanUsedUp => (
            1,
            "Out of usage on your plan",
            "The agents have stopped until the plan has usage again.",
            (InboxPlace::Chat, "Open chat"),
            Some(Time),
        ),
        BurstHeld => (
            1,
            "Agents can't go on without something from you",
            "The agents have stopped until it is there.",
            (InboxPlace::Chat, "Open chat"),
            Some(Time),
        ),
        SetupFailed => (
            2,
            "The setup of a workspace failed",
            "Terminals and coding agents wait until the setup works.",
            (InboxPlace::Project, "Open project"),
            Some(Time),
        ),
        FolderMissing => (
            2,
            "The folder of a workspace is gone",
            "Nothing can run in it until the folder is back.",
            (InboxPlace::Project, "Open project"),
            Some(Time),
        ),
        DayLimit => (
            2,
            "Your limit for today is reached",
            "Agents reply again when you raise the limit or a new day begins.",
            (InboxPlace::Limits, "Open spending limits"),
            Some(Time),
        ),
        DecisionOpen => (
            3,
            "A decision waits for you",
            "It stays open until you choose.",
            (InboxPlace::Decision, "Open decision"),
            Some(Time),
        ),
        TasksSuggested => (
            3,
            "Suggested tasks wait for you",
            "They aren't in the plan until you accept them.",
            (InboxPlace::Plan, "Open plan"),
            Some(TimeOrChange),
        ),
        RunFailed => (
            3,
            "A coding agent stopped with an error",
            "Nothing else waits for it.",
            (InboxPlace::Run, "Open terminal"),
            Some(Time),
        ),
        RunCutOff => (
            3,
            "A coding agent ended in the middle of its work",
            "Nothing else waits for it.",
            (InboxPlace::Run, "Open terminal"),
            Some(Time),
        ),
        RunFinished => (
            3,
            "A coding agent is finished",
            "Nothing else waits for it.",
            (InboxPlace::Run, "Open terminal"),
            Some(Time),
        ),
        // It ends by itself after a few minutes, so it cannot be put off.
        Request => (
            3,
            "A tool asks for something",
            "It ends by itself when you don't answer.",
            (InboxPlace::Request, "Open request"),
            None,
        ),
    };
    Words {
        class,
        title,
        waits,
        place,
        open,
        wait,
    }
}

/// For a run that asked something when its program ended. The question was in
/// memory, and nothing else ever had it.
pub(super) const QUESTION_LOST: &str = "The question was not kept. Open the terminal.";

/// Why a setup cannot be run again from here.
pub(super) const REPOSITORY_GONE: &str =
    "Its repository was removed from Goober and the setup with it, so it can't be run again.";
pub(super) const INCOMPLETE: &str =
    "Git didn't finish this workspace, so the setup can't be run in it.";
pub(super) const NOT_SHOWN: &str =
    "The setup has characters that can't be shown, so it can't be run from here.";

/// Why nothing can be chosen here.
pub(super) const TOO_LONG: &str = "This is too long to decide here. Open it to see all of it.";
pub(super) const NOT_WHOLE: &str = "Some of its text was deleted, so nothing can be chosen.";

fn offer(answer: InboxAnswer, label: &str, does: &str) -> InboxOffer {
    InboxOffer {
        answer,
        label: label.to_owned(),
        does: does.to_owned(),
    }
}

/// For agents that want to spend more than the user is asked for.
pub(super) fn to_spend() -> Vec<InboxOffer> {
    let does = "Sends the one reply that waits. It can cost up to the amount shown.";
    vec![offer(InboxAnswer::GoOn, "Go on", does), to_stop()]
}

/// For agents that want to send more requests to a plan than the user is asked
/// for.
pub(super) fn to_send_more() -> Vec<InboxOffer> {
    let does = "Lets the agents of this round send up to the number of requests shown.";
    vec![offer(InboxAnswer::GoOn, "Go on", does), to_stop()]
}

/// For agents that have come to the limit of the day.
pub(super) fn to_try_again() -> Vec<InboxOffer> {
    let does = "Asks once more whether the reply may be sent. Your limit stays as it is.";
    vec![offer(InboxAnswer::GoOn, "Try again", does), to_stop()]
}

/// For agents on a plan that is used up.
pub(super) fn to_ask_the_plan() -> Vec<InboxOffer> {
    let does = "Asks for the reply that waits once more. Nothing is sent to anybody else.";
    vec![offer(InboxAnswer::GoOn, "Try again", does), to_stop()]
}

fn to_stop() -> InboxOffer {
    let does = "Ends this round. The replies that are there stay.";
    offer(InboxAnswer::Stop, "Stop", does)
}

/// Who hears of a decision once it is made.
pub(super) enum Hears {
    /// The agents of the conversation that asked.
    Agents,
    /// Nobody, because no conversation asked for it.
    NobodyAsked,
    /// Nobody as long as the thread that asked is let go. The user has opened the
    /// question again alone.
    ThreadIsGone,
}

/// For a decision, one for each answer. The button has its number and not what
/// it says: that is somebody's text, and it stands above with who wrote it.
pub(super) fn to_choose(
    positions: impl IntoIterator<Item = u32>,
    hears: &Hears,
) -> Vec<InboxOffer> {
    let does = match hears {
        Hears::Agents => "Makes this your decision and tells the agents there.",
        Hears::NobodyAsked => {
            "Makes this your decision. No session asked for it, so no agent is told."
        }
        Hears::ThreadIsGone => {
            "Makes this your decision. You let go of the thread that asked, so no agent is told now."
        }
    };
    let positions = positions.into_iter();
    let offers = positions.map(|position| {
        let label = format!("Choose answer {position}");
        offer(InboxAnswer::Choose(position), &label, does)
    });
    offers.collect()
}

pub(super) fn to_set_up(command: bool, files: bool) -> Vec<InboxOffer> {
    let does = match (command, files) {
        (true, true) => "Copies the files on the list, and then runs exactly this command.",
        (true, false) => "Runs exactly this command in the workspace.",
        (false, true) => "Copies the files on the list. There is no command to run.",
        (false, false) => {
            "There is no setup any more, so this makes the workspace ready without one."
        }
    };
    vec![offer(InboxAnswer::RunSetupAgain, "Run setup again", does)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The part of the document between two comments.
    fn part<'a>(document: &'a str, name: &str) -> &'a str {
        let (_, rest) = document
            .split_once(&format!("<!-- {name} -->\n"))
            .expect("begins");
        rest.split_once(&format!("<!-- end of {name} -->"))
            .expect("ends")
            .0
    }

    #[test]
    fn a_title_of_a_coding_tool_begins_with_who_it_is() {
        use InboxKind::*;
        for kind in InboxKind::ALL {
            let is_run = matches!(kind, RunAsks | RunFailed | RunCutOff | RunFinished);
            let has = of(kind).title.starts_with("A coding agent ");
            assert_eq!(has, is_run, "{kind:?}");
        }
    }

    /// The rules that a user can read are the ones that the code has.
    #[test]
    fn inbox_order_in_the_document() {
        let document = include_str!("../../../../../docs/INBOX.md");
        let mut rows = part(document, "order").lines().filter(|line| {
            let head = line.starts_with("| Group") || line.starts_with("|---");
            line.starts_with('|') && !head
        });
        let mut last = 0;
        let mut kinds = InboxKind::ALL.to_vec();
        kinds.sort_by_key(|kind| of(*kind).class);
        for kind in kinds {
            let words = of(kind);
            assert!(words.class >= last && (1..=3).contains(&words.class));
            last = words.class;
            let expected = format!("| {} | {} | {} |", words.class, words.title, words.waits);
            assert_eq!(rows.next(), Some(expected.as_str()), "{}", kind.as_str());
        }
        assert_eq!(rows.next(), None, "a kind that the code does not have");
    }

    #[test]
    fn every_sentence_is_one() {
        for kind in InboxKind::ALL {
            let words = of(kind);
            assert!(words.waits.ends_with('.') && !words.title.ends_with('.'));
        }
        let to_choose = [Hears::Agents, Hears::NobodyAsked, Hears::ThreadIsGone];
        let to_choose = to_choose.map(|hears| super::to_choose(1..=2, &hears));
        let to_choose = to_choose.concat();
        let on_a_plan = [to_send_more(), to_ask_the_plan()].concat();
        for offer in &on_a_plan {
            // There is no amount for one request to a plan.
            assert!(
                !["cost", "spend", "$", "amount"]
                    .iter()
                    .any(|it| offer.does.contains(it))
            );
        }
        let to_set_up = to_set_up(true, true);
        for offer in [to_spend(), to_try_again(), on_a_plan, to_set_up, to_choose].concat() {
            assert!(offer.does.ends_with('.') && !offer.label.ends_with('.'));
        }
    }
}
