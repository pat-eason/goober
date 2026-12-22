//! Taking back that a thread was let go.
//!
//! Letting a thread go leaves nothing anywhere else, so it can be open again as
//! if nothing had happened: its messages were never touched, and what its agents
//! are shown is the same as before. A thread that was merged or handed off has
//! left something in another conversation, and stays over.
//!
//! The line that it branched from can be over by now. Then what comes out of it
//! goes further up, as for any other thread, and the answer says where.

use goober_protocol::message::ErrorBody;
use goober_protocol::tasks::RestoredThread;
use goober_protocol::threads::ThreadStatus;
use goober_protocol::workspace::{ById, Versioned};
use goober_store::{Actor, Id, NewEvent, RowChange, Value, WriteTx};

use super::decisions;
use super::tasks;
use super::thread_merge::route;
use super::threads::{ThreadError, find, look_up, parse};
use super::workspace::{FirstWords, versioned};
use crate::connection::AppOrigin;
use crate::database::Database;
use crate::registry::Registry;

/// In one transaction. The tasks that were set aside with the thread are back on
/// the list. Suggestions that were skipped with it stay skipped. Questions that
/// were open are open again, and builds are told again what was decided.
pub(super) fn restore(
    tx: &mut WriteTx<'_>,
    actor: Actor,
    id: &Id,
    told: FirstWords,
) -> Result<RestoredThread, ThreadError> {
    let now = find(tx, id)?;
    if now.status != ThreadStatus::Discarded {
        return Err(ThreadError::refused(
            "thread_not_discarded",
            "only a thread that was let go can be opened again",
        ));
    }
    let session = Id::parse(&now.session_id)?;
    let row = [
        ("status", ThreadStatus::Open.as_str().into()),
        ("updated_seq", Value::SEQ),
    ];
    tx.append(
        NewEvent::new(actor, "thread.restored", "thread", id)
            .data("session_id", &session)
            .row(RowChange::update("thread", [("id", id.into())], row)),
    )?;
    let (tasks, tasks_elsewhere) = tasks::thread_back(tx, actor, id)?;
    decisions::thread_back(tx, actor, id)?;
    // The session can have been closed when the user decided, and the thread let
    // go when it was opened again.
    decisions::deliver(tx, &session)?;
    let route = route(tx, id)?;
    let into = route.into.thread.as_ref();
    Ok(RestoredThread {
        into: into.map(|into| look_up(tx, into, told)).transpose()?,
        rerouted: route.rerouted,
        thread: look_up(tx, id, told)?,
        tasks,
        tasks_elsewhere,
    })
}

/// The one method. The app acts for the user.
pub(super) fn register(registry: &mut Registry, database: &Database) {
    let database = database.clone();
    registry.method("thread.restore", move |origin: AppOrigin, params: ById| {
        let database = database.clone();
        let told = FirstWords::for_app(&origin);
        async move {
            let job = move |tx: &mut WriteTx<'_>| {
                let restored = restore(tx, Actor::User, &parse(&params.id)?, told)?;
                versioned(tx, restored)
            };
            let done = database.run(move |store| store.write(job)).await;
            let done: Result<Versioned<_>, ErrorBody> =
                done.map(|done| done.value).map_err(ThreadError::into);
            done
        }
    });
}
