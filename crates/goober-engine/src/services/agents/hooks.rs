//! The socket that hooks report to.
//!
//! It is not the app's socket and can do nothing that one can. It takes one kind
//! of message, [`Report`], and never answers. A report can say that something
//! happened in a coding run. It cannot say in which: that is decided by two
//! things that nobody can write into a text.
//!
//! - **The token.** Each terminal has its own, and it is worth nothing once the
//!   program of the terminal has ended.
//! - **The process.** The kernel says who is at the other end. It has to descend
//!   from the program that runs in that terminal. A token that got out of there
//!   is worth nothing.
//!
//! Whoever is turned away is told nothing, and the log says why with one word.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use goober_agents::Report;
use goober_hook::report::REPORT_BYTES;
use tokio::io::AsyncReadExt;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tokio::time::{sleep, timeout};

use crate::peer::Gatekeeper;
use crate::process::{Kernel, Ticks};

use super::Agents;
use super::run::{Live, Message};

/// Somebody who may report something about a run.
struct Visitor {
    run: Arc<Live>,
    /// The tool itself started the hook, and not something that runs in it.
    by_the_tool: bool,
    _place: OwnedSemaphorePermit,
}

/// How long a hook may take to say what it has to say. It ends sooner itself.
const READ: Duration = Duration::from_secs(1);

/// How long a run may take to look at a report.
const TAKE: Duration = Duration::from_secs(1);

const ACCEPT_RETRY: Duration = Duration::from_millis(250);

impl Agents {
    /// Take reports until the engine ends.
    pub(crate) async fn listen(self, listener: UnixListener) {
        let gatekeeper = Gatekeeper::this_process();
        loop {
            let connection = match listener.accept().await {
                Ok((connection, _)) => connection,
                Err(err) => {
                    tracing::error!(%err, "could not accept the connection of a hook");
                    sleep(ACCEPT_RETRY).await;
                    continue;
                }
            };
            // Here and not in a task of its own. It takes microseconds, and a
            // program that connects without end would fill the engine with tasks.
            let visitor = match self.admit(&connection, gatekeeper) {
                Ok(visitor) => visitor,
                Err(why) => {
                    tracing::debug!(why, "a hook was turned away");
                    continue;
                }
            };
            let service = self.clone();
            tokio::spawn(async move {
                if let Err(why) = service.take_report(connection, visitor).await {
                    tracing::debug!(why, "a report was turned away");
                }
            });
        }
    }

    /// Find out from which run a connection comes, before anything is read from
    /// it. One that comes from none, or from one that has too many already, is
    /// closed at once, so nobody can take the places of another run.
    fn admit(
        &self,
        connection: &UnixStream,
        gatekeeper: Gatekeeper,
    ) -> Result<Visitor, &'static str> {
        let lineage = gatekeeper.lineage(connection, Ticks::now(), &Kernel);
        let lineage = lineage.map_err(|refusal| refusal.code())?;
        let program = self.inner.terminals.program_among(&lineage);
        let (terminal, program) = program.ok_or("from_elsewhere")?;
        // Who runs in a terminal without a coding run has nothing to say.
        let run = self.run_in(&terminal).ok_or("no_coding_run")?;
        let place = run.place().ok_or("too_many_connections")?;
        Ok(Visitor {
            run,
            by_the_tool: lineage.get(1) == Some(&program),
            _place: place,
        })
    }

    /// The connection is closed when this returns, and the hook waits for that.
    async fn take_report(
        &self,
        mut connection: UnixStream,
        visitor: Visitor,
    ) -> Result<(), &'static str> {
        let run = &visitor.run;
        let mut bytes = Vec::new();
        // One more, to know that it is too much.
        let mut limited = (&mut connection).take(REPORT_BYTES as u64 + 1);
        match timeout(READ, limited.read_to_end(&mut bytes)).await {
            Ok(Ok(_)) if bytes.len() <= REPORT_BYTES => {}
            Ok(Ok(_)) => return Err("too_large"),
            Ok(Err(_)) => return Err("not_read"),
            Err(_) => return Err("too_slow"),
        }
        // What is wrong with it is not said: it can have text of the user's.
        let mut report: Report = serde_json::from_slice(&bytes).map_err(|_| "not_a_report")?;

        let terminal = self.inner.terminals.hook_terminal(&report.token);
        report.token.clear();
        if terminal.ok_or("no_such_token")? != run.terminal {
            return Err("from_another_run");
        }
        if !run.may_report() {
            return Err("too_many");
        }
        // A time that has not come yet would make all later reports too late.
        report.at = report.at.min(now());
        let (taken, taking) = oneshot::channel();
        let message = Message::Report {
            report: Box::new(report),
            by_the_tool: visitor.by_the_tool,
            taken,
        };
        let told = async {
            run.say(message).await?;
            // Fails as soon as it counts.
            let _ = taking.await;
            Ok(())
        };
        match timeout(TAKE, told).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(())) => Err("run_ended"),
            Err(_) => Err("run_too_slow"),
        }
    }
}

/// In the same measure as the time in a report.
fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |it| u64::try_from(it.as_micros()).unwrap_or(u64::MAX))
}
