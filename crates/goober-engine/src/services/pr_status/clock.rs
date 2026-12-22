//! What time it is. Tests say so themselves, and need not wait.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::services::chat::now_ms;

/// Copies are the same clock.
#[derive(Clone)]
pub struct Clock(Kind);

#[derive(Clone)]
enum Kind {
    Real(Instant),
    Told(Arc<watch::Sender<Now>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// Milliseconds that this clock has run. It only goes forward, and stands
    /// still while the Mac sleeps. For how long to wait.
    pub ran: u64,
    /// Milliseconds since 1970. For what the user is told, and for how old
    /// something is: a night asleep makes it old.
    pub wall: i64,
}

impl Clock {
    pub fn real() -> Self {
        Self(Kind::Real(Instant::now()))
    }

    /// One that stands still until somebody moves it.
    pub fn told(now: Now) -> Self {
        Self(Kind::Told(Arc::new(watch::Sender::new(now))))
    }

    /// Move one that is told. The real one takes no orders.
    pub fn set(&self, now: Now) {
        if let Kind::Told(sender) = &self.0 {
            sender.send_replace(now);
        }
    }

    pub fn now(&self) -> Now {
        match &self.0 {
            Kind::Real(began) => Now {
                ran: u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
                wall: now_ms(),
            },
            Kind::Told(sender) => *sender.borrow(),
        }
    }

    /// Wait until it has run this long.
    pub(super) async fn sleep_until(&self, ran: u64) {
        match &self.0 {
            Kind::Real(_) => {
                let left = ran.saturating_sub(self.now().ran);
                tokio::time::sleep(Duration::from_millis(left)).await;
            }
            Kind::Told(sender) => {
                let mut told = sender.subscribe();
                // It is there as long as this clock is.
                let _ = told.wait_for(|now| now.ran >= ran).await;
            }
        }
    }
}
