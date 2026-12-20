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
use tokio::sync::{Semaphore, oneshot};
use tokio::time::{sleep, timeout};

use crate::peer::Gatekeeper;
use crate::process::{Kernel, Ticks};

use super::Agents;
use super::run::Message;

/// Reports that are being read at once. The hooks of hundreds of runs take turns
/// with this.
const AT_ONCE: usize = 64;

/// How long a hook may take to say what it has to say. It ends sooner itself.
const READ: Duration = Duration::from_secs(1);

/// How long a run may take to look at a report.
const TAKE: Duration = Duration::from_secs(1);

const ACCEPT_RETRY: Duration = Duration::from_millis(250);

impl Agents {
    /// Take reports until the engine ends.
    pub(crate) async fn listen(self, listener: UnixListener) {
        let places = Arc::new(Semaphore::new(AT_ONCE));
        let gatekeeper = Gatekeeper::this_process();
        loop {
            // Nothing closes this semaphore.
            let Ok(place) = Arc::clone(&places).acquire_owned().await else {
                return;
            };
            let connection = match listener.accept().await {
                Ok((connection, _)) => connection,
                Err(err) => {
                    tracing::error!(%err, "could not accept the connection of a hook");
                    sleep(ACCEPT_RETRY).await;
                    continue;
                }
            };
            let at = Ticks::now();
            let service = self.clone();
            tokio::spawn(async move {
                let _place = place;
                match service.take_report(connection, at, gatekeeper).await {
                    Ok(()) => {}
                    Err(why) => tracing::debug!(why, "a report was turned away"),
                }
            });
        }
    }

    /// The connection is closed when this returns, and the hook waits for that.
    async fn take_report(
        &self,
        mut connection: UnixStream,
        at: Ticks,
        gatekeeper: Gatekeeper,
    ) -> Result<(), &'static str> {
        // Before anything is read, while the process is sure to be there.
        let lineage = gatekeeper.lineage(&connection, at, &Kernel);
        let lineage = lineage.map_err(|refusal| refusal.code())?;
        // So nothing else can take the places of those that may report.
        if !self.is_in_a_run(&lineage) {
            return Err("from_elsewhere");
        }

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

        let terminals = &self.inner.terminals;
        let terminal = terminals.hook_terminal(&report.token);
        let terminal = terminal.ok_or("no_such_token")?;
        report.token.clear();
        let program = terminals.look(terminal.as_str()).ok_or("terminal_gone")?;
        let program = program.pid as i32;
        if !lineage.contains(&program) {
            return Err("from_another_run");
        }
        // Who runs in a terminal without a coding run has nothing to say.
        let run = self.run_in(&terminal).ok_or("no_coding_run")?;
        if !run.may_report() {
            return Err("too_many");
        }
        // A time that has not come yet would make all later reports too late.
        report.at = report.at.min(now());
        let (taken, taking) = oneshot::channel();
        let message = Message::Report {
            report: Box::new(report),
            by_the_tool: lineage.get(1) == Some(&program),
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

    /// Whether the program of any run is among these processes.
    fn is_in_a_run(&self, lineage: &[i32]) -> bool {
        let terminals: Vec<_> = {
            let runs = super::lock(&self.inner.runs);
            runs.live.values().map(|it| it.terminal.clone()).collect()
        };
        let looks = terminals
            .iter()
            .filter_map(|it| self.inner.terminals.look(it.as_str()));
        looks
            .map(|it| it.pid as i32)
            .any(|pid| lineage.contains(&pid))
    }
}

/// In the same measure as the time in a report.
fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |it| u64::try_from(it.as_micros()).unwrap_or(u64::MAX))
}
