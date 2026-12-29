//! Asking the Keychain once.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::store::check_name;
use crate::{Secret, SecretError, SecretStore};

/// A store that reads each secret of another one once, and has it in memory from
/// then on.
///
/// macOS can ask the user each time that a program reads an entry which another
/// program wrote, and every new build of Goober is another program to it. An
/// agent needs its key for every request, and one reply can take many. So
/// without this a single message can bring one question after the other.
///
/// - Whoever needs a secret while somebody else is asking for it waits for that
///   answer. If it is no, that goes for all who were waiting. The next one asks
///   again, because the user can have changed their mind.
/// - Every change goes to the other store. What is remembered never says that
///   something was stored that was not.
/// - A secret that is gone from the other store is forgotten when somebody needs
///   it, so deleting it in Keychain Access works at once. Another value that is
///   written there counts from the next start.
#[derive(Debug, Default)]
pub struct Remembering<S> {
    behind: S,
    /// One for each name that somebody has asked for. There are a handful.
    slots: Mutex<BTreeMap<String, Arc<Slot>>>,
}

#[derive(Debug, Default)]
struct Slot {
    /// How often the other store was asked. It is read before the lock is taken,
    /// to tell who was waiting for an answer from who came after it.
    asked: AtomicU64,
    known: Mutex<Known>,
}

#[derive(Debug, Default)]
struct Known {
    secret: Option<Secret>,
    /// Why there was none the last time.
    refused: Option<SecretError>,
}

impl<S: SecretStore> Remembering<S> {
    pub fn new(behind: S) -> Self {
        Self {
            behind,
            slots: Mutex::default(),
        }
    }

    /// The place for this name, with how often its secret was asked for so far.
    fn slot(&self, name: &str) -> (Arc<Slot>, u64) {
        let mut slots = lock(&self.slots);
        let slot = slots.entry(name.to_owned()).or_default();
        let asked = slot.asked.load(Ordering::Acquire);
        (Arc::clone(slot), asked)
    }
}

/// Nothing is left half done where one of these is held, so what a panic leaves
/// behind can be used.
fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: SecretStore> SecretStore for Remembering<S> {
    fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError> {
        check_name(name)?;
        let (slot, _) = self.slot(name);
        let mut known = lock(&slot.known);
        // If it fails, nobody knows which of the two is there.
        *known = Known::default();
        self.behind.set(name, secret)?;
        known.secret = Some(secret.duplicate());
        Ok(())
    }

    fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
        check_name(name)?;
        let (slot, before) = self.slot(name);
        let mut known = lock(&slot.known);
        if known.secret.is_some() && self.behind.exists(name) == Ok(false) {
            *known = Known::default();
        }
        if let Some(secret) = &known.secret {
            return Ok(Some(secret.duplicate()));
        }
        if let Some(refused) = known.refused
            && slot.asked.load(Ordering::Acquire) != before
        {
            return Err(refused);
        }
        let answer = self.behind.get(name);
        known.refused = answer.as_ref().err().copied();
        known.secret = match &answer {
            Ok(Some(secret)) => Some(secret.duplicate()),
            Ok(None) | Err(_) => None,
        };
        slot.asked.fetch_add(1, Ordering::Release);
        answer
    }

    fn exists(&self, name: &str) -> Result<bool, SecretError> {
        self.behind.exists(name)
    }

    fn delete(&self, name: &str) -> Result<bool, SecretError> {
        check_name(name)?;
        let (slot, _) = self.slot(name);
        let mut known = lock(&slot.known);
        // Before the other store is asked: the user wants it gone, also when
        // that does not work.
        *known = Known::default();
        self.behind.delete(name)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;

    use super::*;
    use crate::MemoryStore;

    const NO: SecretError = SecretError::Denied(-128);

    /// Counts how often it is read, and does what the test says.
    #[derive(Default)]
    struct Counted {
        store: MemoryStore,
        reads: AtomicU64,
        /// Every use fails while there is one.
        fails: Mutex<Option<SecretError>>,
        /// Says that somebody is asking, and waits for the user.
        question: Mutex<Option<(Sender<()>, Receiver<()>)>>,
    }

    impl Counted {
        fn check(&self) -> Result<(), SecretError> {
            lock(&self.fails).map_or(Ok(()), Err)
        }
    }

    impl SecretStore for Counted {
        fn set(&self, name: &str, secret: &Secret) -> Result<(), SecretError> {
            self.check()?;
            self.store.set(name, secret)
        }

        fn get(&self, name: &str) -> Result<Option<Secret>, SecretError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            if let Some((asks, answered)) = &*lock(&self.question) {
                asks.send(()).expect("the test listens");
                answered.recv().expect("the test answers");
            }
            self.check()?;
            self.store.get(name)
        }

        fn exists(&self, name: &str) -> Result<bool, SecretError> {
            self.store.exists(name)
        }

        fn delete(&self, name: &str) -> Result<bool, SecretError> {
            self.check()?;
            self.store.delete(name)
        }
    }

    fn secret(text: &str) -> Secret {
        Secret::new(text.to_owned())
    }

    /// A key that was there before the program started.
    fn holding(name: &str, text: &str) -> Remembering<Counted> {
        let store = Remembering::new(Counted::default());
        store.behind.store.set(name, &secret(text)).expect("sets");
        store
    }

    fn read(store: &Remembering<Counted>, name: &str) -> Result<Option<String>, SecretError> {
        Ok(store.get(name)?.map(|it| it.expose().to_owned()))
    }

    fn reads(store: &Remembering<Counted>) -> u64 {
        store.behind.reads.load(Ordering::SeqCst)
    }

    fn some(text: &str) -> Result<Option<String>, SecretError> {
        Ok(Some(text.to_owned()))
    }

    #[test]
    fn remembering_round_trip() {
        crate::store::round_trip(&Remembering::new(MemoryStore::new()), "example");
    }

    #[test]
    fn a_secret_is_read_once() {
        let store = holding("one", "first");
        store
            .behind
            .store
            .set("two", &secret("other"))
            .expect("sets");
        for _ in 0..20 {
            assert_eq!(read(&store, "one"), some("first"));
        }
        assert_eq!(reads(&store), 1);
        // Each name for itself.
        assert_eq!(read(&store, "two"), some("other"));
        assert_eq!(read(&store, "two"), some("other"));
        assert_eq!(reads(&store), 2);
    }

    /// Several agents need the key at once, and the user gets one question.
    #[test]
    fn many_at_once_ask_one_question() {
        const AGENTS: usize = 8;
        for (fails, expected) in [(None, some("first")), (Some(NO), Err(NO))] {
            let store = holding("one", "first");
            *lock(&store.behind.fails) = fails;
            let (asks, asked) = channel();
            let (answer, answered) = channel();
            *lock(&store.behind.question) = Some((asks, answered));
            thread::scope(|scope| {
                let first = scope.spawn(|| read(&store, "one"));
                asked.recv().expect("asks");
                let others: Vec<_> = (1..AGENTS)
                    .map(|_| scope.spawn(|| read(&store, "one")))
                    .collect();
                // They wait for the answer once each of them has the slot: beside
                // the store, this test and the one that asks.
                let (slot, _) = store.slot("one");
                while Arc::strong_count(&slot) < 2 + AGENTS {
                    thread::yield_now();
                }
                answer.send(()).expect("somebody waits");
                assert_eq!(first.join().expect("ends"), expected);
                // A second question would find nobody who answers it.
                drop(answer);
                for other in others {
                    assert_eq!(other.join().expect("ends"), expected);
                }
            });
            assert_eq!(reads(&store), 1);
        }
    }

    #[test]
    fn after_a_no_the_next_one_asks_again() {
        let store = holding("one", "first");
        *lock(&store.behind.fails) = Some(NO);
        assert_eq!(read(&store, "one"), Err(NO));
        assert_eq!(read(&store, "one"), Err(NO));
        assert_eq!(reads(&store), 2);
        *lock(&store.behind.fails) = None;
        assert_eq!(read(&store, "one"), some("first"));
        assert_eq!(read(&store, "one"), some("first"));
        assert_eq!(reads(&store), 3);
    }

    #[test]
    fn what_is_missing_is_looked_for_again() {
        let store = Remembering::new(Counted::default());
        assert_eq!(read(&store, "one"), Ok(None));
        store
            .behind
            .store
            .set("one", &secret("late"))
            .expect("sets");
        assert_eq!(read(&store, "one"), some("late"));
    }

    #[test]
    fn a_change_counts_at_once() {
        let store = holding("one", "first");
        assert_eq!(read(&store, "one"), some("first"));
        store.set("one", &secret("second")).expect("sets");
        assert_eq!(read(&store, "one"), some("second"));
        assert_eq!(reads(&store), 1, "it knows what it has just stored");
        let behind = store.behind.store.get("one").expect("reads");
        assert_eq!(behind.expect("is there").expose(), "second");
        assert_eq!(store.delete("one"), Ok(true));
        assert_eq!(read(&store, "one"), Ok(None));
    }

    /// It never goes on with something that may not be what is stored.
    #[test]
    fn a_change_that_failed_is_not_remembered() {
        let store = holding("one", "first");
        assert_eq!(read(&store, "one"), some("first"));
        *lock(&store.behind.fails) = Some(NO);
        assert_eq!(store.set("one", &secret("second")), Err(NO));
        *lock(&store.behind.fails) = None;
        assert_eq!(read(&store, "one"), some("first"));
        assert_eq!(reads(&store), 2);

        *lock(&store.behind.fails) = Some(NO);
        assert_eq!(store.delete("one"), Err(NO));
        assert_eq!(read(&store, "one"), Err(NO), "it is not used from memory");
    }

    /// The user can delete a key in Keychain Access, without Goober.
    #[test]
    fn one_that_is_gone_is_forgotten() {
        let store = holding("one", "first");
        assert_eq!(read(&store, "one"), some("first"));
        store.behind.store.delete("one").expect("deletes");
        assert_eq!(read(&store, "one"), Ok(None));
        assert_eq!(store.exists("one"), Ok(false));
    }

    #[test]
    fn it_prints_no_secret() {
        let store = Remembering::new(MemoryStore::new());
        store
            .set("one", &secret("sk-not-a-real-key"))
            .expect("sets");
        let (slot, _) = store.slot("one");
        assert!(!format!("{slot:?}").contains("sk-"));
    }
}
