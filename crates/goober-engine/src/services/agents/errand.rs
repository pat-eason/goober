//! What a run is started for, for the service that starts it.
//!
//! Such a service has rows of its own about the run. They have to say the same
//! as the row of the run, so it writes them in the same transactions.

use std::pin::Pin;
use std::sync::Arc;

use goober_store::{Id, WriteTx};

use crate::services::workspace::WorkspaceError;

use super::tool::Found;
use super::{Agents, rows};

/// A run that has just been entered.
pub struct Entered<'a> {
    pub run: &'a Id,
    pub project: &'a Id,
    /// Where it works, as the drive spells it.
    pub folder: &'a str,
    pub tool: &'a Found,
}

/// What [`Errand::look`] does.
pub type Looking<'a> = Pin<Box<dyn Future<Output = Result<(), WorkspaceError>> + Send + 'a>>;

/// What a run is started for. A run that the user starts by hand has none.
///
/// [`look`](Self::look) and [`enter`](Self::enter) come first, and then one of the
/// other two. Neither of those comes when the engine dies while it starts the
/// program, because then nobody knows whether it ran: the run is `lost` and has a
/// terminal. So what follows from the start may only be written by
/// [`started`](Self::started).
pub trait Errand: Send + Sync + 'static {
    /// Right before the transaction of [`enter`](Self::enter), for what cannot be
    /// looked at in one, such as what git says. The tool was found by then, which
    /// can take a while. An error starts nothing.
    fn look(&self) -> Looking<'_> {
        Box::pin(async { Ok(()) })
    }

    /// In the transaction that enters the run, right after its row is there.
    /// Gives the text for the tool, which [`goober_agents::prompt`] makes an
    /// argument of. An error, also about that text, undoes everything, and
    /// nothing is started.
    fn enter(
        &self,
        tx: &mut WriteTx<'_>,
        run: &Entered<'_>,
    ) -> Result<Option<String>, WorkspaceError>;

    /// In a transaction of its own, once the program was started. When this
    /// fails the run goes on all the same.
    fn started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError>;

    /// In the transaction that takes the run back, before its row is deleted. No
    /// row may refer to the run afterwards. When this fails the run stays, as
    /// one that has ended.
    ///
    /// Also at the start of the next engine, for a run that was entered and
    /// certainly not started. See [`Agents::set_recovery`].
    fn not_started(&self, tx: &mut WriteTx<'_>, run: &Id) -> Result<(), WorkspaceError>;
}

impl Agents {
    /// Say who is told about the runs that the last engine has entered and not
    /// started any more. Only `not_started` is called. For the engine to say
    /// before it recovers.
    pub fn set_recovery(&self, errand: Arc<dyn Errand>) {
        *super::lock(&self.inner.recovery) = Some(errand);
    }

    /// Take back what the last engine has entered and not started. A terminal is
    /// entered before its program starts, so without one there was none.
    pub(super) async fn take_back_unstarted(&self) {
        let errand = super::lock(&self.inner.recovery).clone();
        let runs = self.read(|r| rows::unstarted(r)).await;
        let runs = runs.unwrap_or_else(|err| {
            tracing::error!(
                code = err.code(),
                "could not look for runs that never started"
            );
            Vec::new()
        });
        for run in runs {
            let errand = errand.clone();
            let id = run.clone();
            let back = self.write(move |tx| rows::take_back(tx, &id, errand.as_deref()));
            if let Err(err) = back.await {
                // It is tried again at the next start.
                tracing::error!(%run, code = err.code(), "a run that never started stays");
            }
        }
    }

    /// The program was started. Tell whoever asked for it.
    pub(super) async fn tell_started(&self, run: &Id, errand: Arc<dyn Errand>) {
        let id = run.clone();
        let told = self.write(move |tx| errand.started(tx, &id)).await;
        if let Err(err) = told {
            tracing::error!(%run, code = err.code(), "a start was not written down");
        }
    }

    /// The program could not be started.
    pub(super) async fn take_back(&self, run: &Id, errand: Option<Arc<dyn Errand>>) {
        let id = run.clone();
        let back = self.write(move |tx| rows::take_back(tx, &id, errand.as_deref()));
        let Err(err) = back.await else { return };
        tracing::error!(%run, code = err.code(), "could not take a coding run back");
        // It must not keep its workspace for ever.
        let id = run.clone();
        if let Err(err) = self.write(move |tx| rows::give_up(tx, &id)).await {
            tracing::error!(%run, code = err.code(), "could not end a coding run");
        }
    }
}
