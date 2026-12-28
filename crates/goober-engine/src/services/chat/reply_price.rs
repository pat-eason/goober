//! What a reply can cost before anybody has asked for it.
//!
//! It builds the request that the agent would get, the way `runner` does, and
//! has [`reply_ceiling`] say what all rounds of the reply come to. That is also
//! what the till goes by, so nobody is shown less than what can be spent.
//!
//! It asks nobody, costs nothing, and only numbers leave this file.

use goober_chat::call::reply_ceiling;
use goober_chat::spend::Pays;
use goober_chat::tools::Room;
use goober_protocol::decisions::ReplyPrice;
use goober_store::Id;

use super::history::{Place, Tools, conversation};
use super::{Chat, ChatError, send, settings};
use crate::services::workspace::Rows;

impl Chat {
    /// For a reply of `agent` to one more message of Goober's there, of at most
    /// `more` bytes. Refused when the agent can't reply.
    pub(in crate::services) fn reply_price(
        &self,
        db: &impl Rows,
        place: &Place,
        agent: &Id,
        more: usize,
    ) -> Result<ReplyPrice, ChatError> {
        send::can_go_on(db, place, agent)?;
        let files = self.inner.reading.is_live();
        let conversation = conversation(db, place, Tools::Given { files })?;
        let conversation = conversation.ok_or_else(send::no_session)?;
        let view = conversation.view(agent).ok_or_else(send::nobody)?;
        let provider = view.provider;
        if provider.pays() == Pays::Plan {
            return Ok(ReplyPrice {
                on_plan: true,
                most_micro_usd: None,
                asks_at_micro_usd: None,
            });
        }
        let prices = settings::prices(db, provider, &view.model)?;
        // Only how long it is matters here.
        let render = view.render.saying(&"x".repeat(more));
        let request = view.given.with(render.request(&view.model));
        let known = self.known(&place.session, agent, &request, view.recorded.as_ref());
        let room = view.given.leave.map_or(Room::new(None), |it| it.room);
        let most = reply_ceiling(provider, &request, &prices, known.as_ref(), room);
        let asks_at = settings::limits(db)?.burst_ask.amount();
        Ok(ReplyPrice {
            on_plan: false,
            most_micro_usd: most.map(|it| it.get()),
            // Without a price it is asked about on its way there all the same.
            asks_at_micro_usd: asks_at
                .filter(|limit| most.is_none_or(|most| most > *limit))
                .map(|it| it.get()),
        })
    }
}
