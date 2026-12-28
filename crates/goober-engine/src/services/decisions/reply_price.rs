//! What it costs at most when an agent goes on with an answer. The app shows it
//! beside the box for that, before the user chooses.

use goober_protocol::decisions::{Decision, PriceReply, ReplyPrice};
use goober_protocol::workspace::{StoredText, Versioned};
use goober_store::Id;
use goober_tasks::limits::ANSWER;

use super::answer::{nobody_there, open_place};
use super::rows::{find, parse};
use super::{DecisionError, Decisions};
use crate::services::workspace::versioned;

/// More than the words of Goober's around a question and its answer, with the
/// names of two writers.
const AROUND: usize = 1_200;
/// Of one character, however it is written out.
const LONGEST: usize = "<U+10FFFF>".len();

impl Decisions {
    /// Nothing is asked or changed. The price is for whichever answer the user
    /// chooses, also for one that they write.
    pub async fn reply_price(
        &self,
        params: PriceReply,
    ) -> Result<Versioned<ReplyPrice>, DecisionError> {
        let chat = self.chat.clone();
        self.read(move |r| {
            let it = find(r, &parse(&params.decision_id)?)?;
            let agent = Id::parse(&params.agent_id).map_err(|_| nobody_there())?;
            let place = open_place(r, &it)?.ok_or_else(nobody_there)?;
            versioned(r, chat.reply_price(r, &place, &agent, most_of(&it))?)
        })
        .await
    }
}

/// How long the message can be that tells the agents of an answer to this.
fn most_of(it: &Decision) -> usize {
    let length = |text: &StoredText| match text {
        StoredText::Text(text) => text.len(),
        StoredText::Purged => 0,
    };
    let answers = it.answers.iter().map(|answer| length(&answer.text));
    let answer = answers.max().unwrap_or(0).max(ANSWER * LONGEST);
    AROUND + length(&it.question) + answer
}
