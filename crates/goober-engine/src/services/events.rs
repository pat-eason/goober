//! Following the event log.

use goober_protocol::events::{Subscribe, Subscribed};
use goober_protocol::message::{Empty, ErrorBody};

use crate::connection::AppOrigin;
use crate::registry::Registry;
use crate::subscriptions::Subscriptions;

pub(super) fn register(registry: &mut Registry, subscriptions: &Subscriptions) {
    let all = subscriptions.clone();
    registry.method(
        "events.subscribe",
        move |origin: AppOrigin, params: Subscribe| {
            let all = all.clone();
            async move {
                let seq = all.subscribe(&origin, params.since_seq).await?;
                Ok::<_, ErrorBody>(Subscribed {
                    seq: seq.unsigned_abs(),
                })
            }
        },
    );
    let all = subscriptions.clone();
    registry.method("events.unsubscribe", move |origin: AppOrigin, _: Empty| {
        let done = all.unsubscribe(&origin);
        async move { done.map(|()| Empty {}) }
    });
}
