//! Acting on exactly what the user was shown.
//!
//! Somebody who agrees to something has seen it on a screen. Until they click,
//! and until the thing is done, anything can change below it: an agent writes, a
//! second window is open, a program swaps a folder. So for everything that the
//! user has to see before it is done there is one way:
//!
//! 1. The service makes the whole of what it shows as bytes, and puts them here
//!    with [`Previews::show`]. The answer is an id.
//! 2. With the id the user agrees. [`Previews::take`] gives back what was shown,
//!    once. Whoever comes second, comes late, or comes after the engine was
//!    started again gets nothing.
//! 3. The service makes the bytes again from what there is now, in the transaction
//!    in which it acts, and asks [`Shown::check`]. If a single one is different,
//!    nothing is done.
//!
//! Both steps of the user's need an [`AppOrigin`], which only the app's own
//! connection has.
//!
//! A list that is there all the time is not put here. Everything in it says which
//! version it is, the screen sends that back, and [`same`] compares.
//!
//! The codes that say "this is not what was shown" are made here and nowhere
//! else, and `scripts/check-bound-action.sh` makes sure of it. A service that
//! made one itself would have compared in a way of its own.
//!
//! Nothing of this is stored. What was shown can be text of the user's, and a
//! yes does not outlive the engine that asked.

use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use goober_store::Id;

use crate::connection::AppOrigin;
use crate::services::workspace::WorkspaceError;

/// How long something that was shown can be agreed to.
pub const LIFE: Duration = Duration::from_secs(30 * 60);

/// Previews that are kept. With one more the oldest is forgotten.
const KEPT: usize = 64;

/// What was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The tasks of a build, to be confirmed.
    TaskReview,
    /// Tasks that were confirmed, to start a build with.
    TaskConfirmation,
    /// Everything that a handoff starts with.
    Handoff,
    /// What a review sends.
    Review,
    /// What the assistant or an outside tool asks for.
    Card,
    /// Something that waits in the decision inbox, or its command elsewhere.
    Item,
    /// A question with its answers, wherever the user chooses one.
    Decision,
}

impl Kind {
    const ALL: [Self; 7] = [
        Self::TaskReview,
        Self::TaskConfirmation,
        Self::Handoff,
        Self::Review,
        Self::Card,
        Self::Item,
        Self::Decision,
    ];

    fn changed(self) -> WorkspaceError {
        let code = match self {
            Self::TaskReview | Self::TaskConfirmation => "tasks_changed",
            Self::Handoff | Self::Review => "preview_stale",
            Self::Card => "card_stale",
            Self::Item => "item_stale",
            Self::Decision => "decision_stale",
        };
        WorkspaceError::refused(
            code,
            "this is not what was shown any more; look at it again",
        )
    }
}

/// Whether what the screen sends back is what there is now. For something with a
/// version of its own: an id or a number that no other version of it ever has,
/// and None for what is not there any more. Whoever acts on it has to ask in the
/// transaction in which that is done.
pub fn same<T: PartialEq + ?Sized>(kind: Kind, shown: &T, now: &T) -> Result<(), WorkspaceError> {
    match shown == now {
        true => Ok(()),
        false => Err(kind.changed()),
    }
}

/// Whether this error says that something is not what was shown any more.
pub fn is_changed(err: &WorkspaceError) -> bool {
    Kind::ALL.iter().any(|it| it.changed().code() == err.code())
}

fn over() -> WorkspaceError {
    WorkspaceError::refused(
        "preview_over",
        "this was used, took too long, or is from before the engine started; look at it again",
    )
}

/// Everything that is being shown. Copies are the same.
#[derive(Clone, Default)]
pub struct Previews {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    all: HashMap<Id, Entry>,
    /// Grows by one with each entry.
    count: u64,
    /// Only a test lets time pass.
    ahead: Duration,
}

struct Entry {
    number: u64,
    kind: Kind,
    shown: Arc<[u8]>,
    from: Arc<dyn Any + Send + Sync>,
    /// By two clocks. The first one stands still while the computer sleeps, and
    /// the second one can be set back.
    began: (Instant, SystemTime),
    ahead: Duration,
}

/// What was shown, and what the service needs to make it again.
pub struct Shown<T> {
    kind: Kind,
    bytes: Arc<[u8]>,
    pub from: Arc<T>,
}

impl<T> Shown<T> {
    /// Whether it is the same now, to the byte.
    pub fn check(&self, now: &[u8]) -> Result<(), WorkspaceError> {
        match *self.bytes == *now {
            true => Ok(()),
            false => Err(self.kind.changed()),
        }
    }
}

impl Previews {
    /// Remember what the user is being shown. `from` is for making it again.
    pub fn show<T: Any + Send + Sync>(
        &self,
        origin: &AppOrigin,
        kind: Kind,
        bytes: Vec<u8>,
        from: T,
    ) -> Id {
        let id = Id::new();
        self.show_as(origin, id.clone(), kind, bytes, from);
        id
    }

    /// The same under an id that there is already.
    pub fn show_as<T: Any + Send + Sync>(
        &self,
        _origin: &AppOrigin,
        id: Id,
        kind: Kind,
        bytes: Vec<u8>,
        from: T,
    ) {
        self.put(id, kind, bytes, from);
    }

    fn put<T: Any + Send + Sync>(&self, id: Id, kind: Kind, bytes: Vec<u8>, from: T) {
        let mut inner = self.lock();
        inner.count += 1;
        let entry = Entry {
            number: inner.count,
            kind,
            shown: bytes.into(),
            from: Arc::new(from),
            began: (Instant::now(), SystemTime::now()),
            ahead: inner.ahead,
        };
        inner.all.insert(id, entry);
        inner.forget_old();
        if inner.all.len() > KEPT {
            let oldest = inner.all.iter().min_by_key(|(_, it)| it.number);
            if let Some(oldest) = oldest.map(|(id, _)| id.clone()) {
                inner.all.remove(&oldest);
            }
        }
    }

    /// What was shown under this id, for the one who agrees. Nobody gets it
    /// again, also when nothing comes of it.
    pub fn take<T: Any + Send + Sync>(
        &self,
        _origin: &AppOrigin,
        kind: Kind,
        id: &str,
    ) -> Result<Shown<T>, WorkspaceError> {
        self.remove(kind, id)
    }

    fn remove<T: Any + Send + Sync>(
        &self,
        kind: Kind,
        id: &str,
    ) -> Result<Shown<T>, WorkspaceError> {
        let shown = self.look(kind, id)?;
        let id = Id::parse(id).map_err(|_| over())?;
        // Of two that looked at the same moment only one takes it away.
        match self.lock().all.remove(&id) {
            Some(_) => Ok(shown),
            None => Err(over()),
        }
    }

    /// The same, and it stays. For something that says by itself when it was
    /// used, such as a row that changes in the same transaction.
    pub fn look<T: Any + Send + Sync>(
        &self,
        kind: Kind,
        id: &str,
    ) -> Result<Shown<T>, WorkspaceError> {
        let id = Id::parse(id).map_err(|_| over())?;
        let mut inner = self.lock();
        inner.forget_old();
        let entry = inner.all.get(&id).filter(|it| it.kind == kind);
        let entry = entry.ok_or_else(over)?;
        let from = Arc::clone(&entry.from).downcast::<T>();
        Ok(Shown {
            kind,
            bytes: Arc::clone(&entry.shown),
            from: from.map_err(|_| over())?,
        })
    }

    /// How long this can still be agreed to. None when it cannot any more.
    pub fn time_left(&self, id: &Id) -> Option<Duration> {
        let mut inner = self.lock();
        inner.forget_old();
        let now = (Instant::now(), SystemTime::now());
        let entry = inner.all.get(id)?;
        LIFE.checked_sub(entry.age(now, inner.ahead))
    }

    /// Forget it, so that nobody can agree to it any more.
    pub fn forget(&self, id: &Id) {
        self.lock().all.remove(id);
    }

    /// Let this much time pass, for a test.
    #[cfg(feature = "test-providers")]
    pub fn let_pass(&self, time: Duration) {
        self.lock().ahead += time;
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // What is behind it is whole at every step.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn forget_old(&mut self) {
        let ahead = self.ahead;
        let now = (Instant::now(), SystemTime::now());
        self.all.retain(|_, it| it.age(now, ahead) < LIFE);
    }
}

impl Entry {
    fn age(&self, now: (Instant, SystemTime), ahead: Duration) -> Duration {
        let awake = now.0.duration_since(self.began.0);
        let passed = now.1.duration_since(self.began.1).unwrap_or_default();
        awake.max(passed) + ahead.saturating_sub(self.ahead)
    }
}

// The tests go without an origin, which nobody but a connection can make.
#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    fn shown(previews: &Previews, kind: Kind) -> Id {
        let id = Id::new();
        previews.put(id.clone(), kind, b"bytes".to_vec(), 7u32);
        id
    }

    fn code<T>(result: Result<T, WorkspaceError>) -> String {
        match result {
            Ok(_) => "ok".to_owned(),
            Err(err) => err.code().to_owned(),
        }
    }

    #[test]
    fn bound_action_shared() {
        let previews = Previews::default();
        for (kind, stale) in [
            (Kind::TaskReview, "tasks_changed"),
            (Kind::TaskConfirmation, "tasks_changed"),
            (Kind::Handoff, "preview_stale"),
            (Kind::Review, "preview_stale"),
            (Kind::Card, "card_stale"),
            (Kind::Item, "item_stale"),
            (Kind::Decision, "decision_stale"),
        ] {
            assert_eq!(code(same(kind, &Some("7"), &Some("7"))), "ok");
            for now in [Some("8"), Some("77"), None] {
                let changed = same(kind, &Some("7"), &now);
                assert!(changed.as_ref().is_err_and(is_changed));
                assert_eq!(code(changed), stale);
            }
            let id = shown(&previews, kind);
            let taken = previews.remove::<u32>(kind, id.as_str());
            let taken = taken.expect("it is there");
            assert_eq!(*taken.from, 7);
            assert_eq!(code(taken.check(b"bytes")), "ok");
            for other in [&b"byte"[..], b"bytes ", b""] {
                assert_eq!(code(taken.check(other)), stale);
            }
            let again = previews.remove::<u32>(kind, id.as_str());
            assert_eq!(code(again), "preview_over");
        }
    }

    #[test]
    fn only_what_was_shown_as_that() {
        let previews = Previews::default();
        let id = shown(&previews, Kind::Handoff);
        let id = id.as_str();
        let wrong = [
            code(previews.remove::<u32>(Kind::Card, id)),
            code(previews.look::<String>(Kind::Handoff, id)),
            code(previews.look::<u32>(Kind::Handoff, "x")),
            // Another engine knows nothing of it.
            code(Previews::default().look::<u32>(Kind::Handoff, id)),
        ];
        assert_eq!(wrong, ["preview_over"; 4]);
        // None of these has used it.
        assert_eq!(code(previews.remove::<u32>(Kind::Handoff, id)), "ok");
    }

    #[test]
    fn two_at_the_same_moment() {
        let previews = Previews::default();
        for _ in 0..200 {
            let id = shown(&previews, Kind::Handoff);
            let barrier = std::sync::Barrier::new(4);
            let take = || {
                barrier.wait();
                previews.remove::<u32>(Kind::Handoff, id.as_str()).is_ok()
            };
            let won = std::thread::scope(|scope| {
                let all: Vec<_> = (0..4).map(|_| scope.spawn(take)).collect();
                let all = all.into_iter().map(|it| it.join().expect("ends"));
                all.filter(|won| *won).count()
            });
            assert_eq!(won, 1);
        }
    }

    #[test]
    fn it_ends() {
        let previews = Previews::default();
        let look = |id: &Id| code(previews.look::<u32>(Kind::Card, id.as_str()));
        let changed = |change: fn(&mut Entry)| {
            let id = shown(&previews, Kind::Card);
            change(previews.lock().all.get_mut(&id).expect("it is there"));
            look(&id)
        };
        // The clock on the wall was set back, and the other one has gone on.
        assert_eq!(changed(|it| it.began.1 += LIFE), "ok");
        // The computer slept.
        assert_eq!(changed(|it| it.began.1 -= LIFE), "preview_over");
        let first = shown(&previews, Kind::Card);
        assert!(previews.time_left(&first).is_some_and(|it| it > MINUTE));
        previews.lock().ahead = LIFE - MINUTE;
        assert_eq!(look(&first), "ok");
        assert!(previews.time_left(&first).is_some_and(|it| it <= MINUTE));
        previews.lock().ahead = LIFE;
        assert_eq!(look(&first), "preview_over");
        assert_eq!(previews.time_left(&first), None);
        assert!(!is_changed(&over()));
        // And there are not more than there is room for.
        previews.lock().ahead = Duration::ZERO;
        let first = shown(&previews, Kind::Card);
        let last: Vec<_> = (0..KEPT).map(|_| shown(&previews, Kind::Card)).collect();
        assert_eq!(look(&first), "preview_over");
        assert_eq!(look(&last[0]), "ok");
    }
}
