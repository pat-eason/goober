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

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use goober_agents::Report;
use goober_hook::report::REPORT_BYTES;
use tokio::io::AsyncReadExt;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tokio::time::{sleep, timeout};

use crate::peer::{Gatekeeper, lineage};
use crate::process::{Kernel, Processes, Ticks};

use super::Agents;
use super::run::{Live, Message};

/// Somebody who may report something about a run.
struct Visitor {
    run: Arc<Live>,
    /// The tool itself started the hook, and not something that runs in it.
    by_the_tool: bool,
    _place: OwnedSemaphorePermit,
}

/// Processes of runs that have connected too often. For a moment they are turned
/// away by their number alone, because to find out where a process comes from
/// takes longer than it does to connect again. A hook is a new process each time,
/// so none is ever in here.
#[derive(Default)]
struct Noisy(HashMap<i32, (Ticks, Instant)>);

impl Noisy {
    const MOMENT: Duration = Duration::from_secs(1);
    const MOST: usize = 1000;

    fn add(&mut self, pid: i32) {
        if self.0.len() >= Self::MOST {
            self.0.retain(|_, (_, at)| at.elapsed() < Self::MOMENT);
        }
        if let Some(started) = Kernel.started(pid)
            && self.0.len() < Self::MOST
        {
            self.0.insert(pid, (started, Instant::now()));
        }
    }

    /// The number can be that of another process by now.
    fn has(&self, pid: i32) -> bool {
        self.0.get(&pid).is_some_and(|(started, at)| {
            at.elapsed() < Self::MOMENT && Kernel.started(pid) == Some(*started)
        })
    }
}

/// How long a run may take to look at a report.
const TAKE: Duration = Duration::from_secs(1);

const ACCEPT_RETRY: Duration = Duration::from_millis(250);

impl Agents {
    /// Take reports until the engine ends.
    pub(crate) async fn listen(self, listener: UnixListener) {
        let gatekeeper = Gatekeeper::this_process();
        let mut noisy = Noisy::default();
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
            let visitor = match self.admit(&connection, gatekeeper, &mut noisy) {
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
        noisy: &mut Noisy,
    ) -> Result<Visitor, &'static str> {
        let at = Ticks::now();
        let pid = gatekeeper.pid(connection).map_err(|it| it.code())?;
        if noisy.has(pid) {
            return Err("too_many");
        }
        let lineage = lineage(pid, at, &Kernel).map_err(|it| it.code())?;
        let program = self.inner.terminals.program_among(&lineage);
        let (terminal, program) = program.ok_or("from_elsewhere")?;
        // Who runs in a terminal without a coding run has nothing to say.
        let run = self.run_in(&terminal).ok_or("no_coding_run")?;
        let Some(place) = run.place() else {
            noisy.add(pid);
            return Err("too_many");
        };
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
        match timeout(self.limits().read, limited.read_to_end(&mut bytes)).await {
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
