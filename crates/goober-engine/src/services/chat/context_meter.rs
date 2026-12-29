//! How much each agent of a conversation has to read, out of what it can.
//!
//! It builds the request that the agent would get now, the way `runner` does,
//! and has [`goober_chat::meter`] read it. So the answer changes with everything
//! that changes a request, and nothing here has to know what that can be.
//!
//! It is made when somebody asks and kept nowhere. The answer has numbers, ids
//! and names of models. No text gets out of this file, and it logs nothing.

use goober_chat::context::Part;
use goober_chat::meter;
use goober_chat::prices::Prices;
use goober_protocol::context_meter::{
    ContextBasis, ContextCount, ContextMeter, ContextParts, ContextReading, ReadContext,
};
use goober_protocol::workspace::Versioned;
use goober_store::Id;

use super::history::{Tools, View, conversation};
use super::messages::{check_session, newest};
use super::{Chat, ChatError, send, settings};
use crate::services::threads;

impl Chat {
    /// What each agent that can reply would be sent if it were asked now. Asks
    /// nobody and costs nothing.
    pub async fn context_meter(
        &self,
        params: ReadContext,
    ) -> Result<Versioned<ContextMeter>, ChatError> {
        let line = send::place(&params.session_id, params.thread_id.as_deref())?;
        let chat = self.clone();
        self.read(move |r| {
            check_session(r, &line.session)?;
            threads::check_exists(r, &line)?;
            let files = chat.inner.reading.is_live();
            let tools = Tools::Given { files };
            let conversation = conversation(r, &line, tools)?.ok_or_else(send::no_session)?;
            let mut agents = Vec::new();
            for agent in conversation.agents() {
                let Some(view) = conversation.view(agent) else {
                    continue;
                };
                let prices = settings::prices(r, view.provider, &view.model)?;
                agents.push(chat.reading(&line.session, agent, view, &prices));
            }
            Ok(Versioned {
                seq: newest(r)?,
                value: ContextMeter { agents },
            })
        })
        .await
    }

    fn reading(&self, session: &Id, agent: &Id, view: View, prices: &Prices) -> ContextReading {
        let View {
            provider,
            model,
            render,
            counts: _,
            has_skill: _,
            made_from: _,
            last_reply,
            recorded,
            given,
        } = view;
        let parts = render.parts();
        let request = given.with(render.request(&model));
        let known = self.known(session, agent, &request, recorded.as_ref());
        let read = meter::read(provider, &request, &parts, prices, known.as_ref());
        // The count that it goes by has to be one that the books have as well.
        // Another provider may have counted the same text for a model of the
        // same name.
        let counted = known.map(|known| known.count());
        let count = recorded.filter(|it| counted == Some((it.blocks, it.tokens)));
        let is_of_last = count.is_some_and(|it| last_reply.is_some_and(|last| last.at == it.at));
        ContextReading {
            agent_id: agent.to_string(),
            provider: provider.as_str().to_owned(),
            model,
            window: read.context.window,
            tokens: read.context.tokens,
            basis: match read.counted && is_of_last {
                true => ContextBasis::Counted,
                false => ContextBasis::Estimate,
            },
            count: count.map(|it| ContextCount {
                tokens: it.tokens,
                at: it.at,
            }),
            last_reply,
            nearly_full: read.context.nearly_full(),
            parts: ContextParts {
                // The tools are one more thing that it is told it can do.
                instructions: read.shares.of(Part::Instructions) + read.shares.of(Part::Files),
                profile: read.shares.of(Part::Profile),
                conversation: read.shares.of(Part::Conversation),
                threads: read.shares.of(Part::Threads),
                plan: read.shares.of(Part::Plan),
            },
        }
    }
}
