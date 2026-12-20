//! The store, for async code.

use std::path::Path;
use std::sync::Arc;

use goober_store::{Recovered, Store, StoreError, StoreOptions};
use tokio::sync::watch;

/// The engine's database, and the number of the last event in it that is
/// committed. Copies are the same database.
#[derive(Clone)]
pub struct Database {
    /// None for a database that was never opened.
    store: Option<Arc<Store>>,
    committed: Arc<watch::Sender<i64>>,
    /// The search index is damaged, and nobody has begun to make it again.
    index_damaged: Arc<watch::Sender<bool>>,
}

impl Database {
    pub(crate) fn open(data_dir: &Path) -> Result<Self, StoreError> {
        let committed = Arc::new(watch::Sender::new(0));
        let announce = Arc::clone(&committed);
        let index_damaged = Arc::new(watch::Sender::new(false));
        let tell = Arc::clone(&index_damaged);
        let options = StoreOptions {
            // On the writer's thread. It sets a number and wakes tasks, and
            // waits for none of them.
            on_commit: Some(Box::new(move |seq| advance(&announce, seq))),
            on_index_damaged: Some(Box::new(move || {
                tell.send_replace(true);
            })),
            sinks: vec![Box::new(goober_search::IndexSink)],
            ..StoreOptions::default()
        };
        let store = Store::open_with(data_dir, options)?;
        advance(&committed, newest(&store)?);
        Ok(Self {
            store: Some(Arc::new(store)),
            committed,
            index_damaged,
        })
    }

    /// A database that answers everything with [`StoreError::Closed`]. Enough
    /// to list the methods of services that would use it.
    pub(crate) fn closed() -> Self {
        Self {
            store: None,
            committed: Arc::new(watch::Sender::new(0)),
            index_damaged: Arc::new(watch::Sender::new(false)),
        }
    }

    /// For the search service, which makes a damaged index again.
    pub(crate) fn index_damaged(&self) -> &watch::Sender<bool> {
        &self.index_damaged
    }

    /// Run `job` on a thread that may block, and wait for it. It runs to its
    /// end even if the caller stops waiting.
    pub async fn run<T, E, F>(&self, job: F) -> Result<T, E>
    where
        F: FnOnce(&Store) -> Result<T, E> + Send + 'static,
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
    {
        let store = self.store.clone().ok_or(StoreError::Closed)?;
        match tokio::task::spawn_blocking(move || job(&store)).await {
            Ok(done) => done,
            Err(err) if err.is_panic() => Err(StoreError::Panicked.into()),
            Err(_) => Err(StoreError::Closed.into()),
        }
    }

    /// The last committed event. A read that starts now finds it.
    pub(crate) fn committed(&self) -> i64 {
        *self.committed.borrow()
    }

    /// Changes with [`Self::committed`].
    pub(crate) fn watch(&self) -> watch::Receiver<i64> {
        self.committed.subscribe()
    }

    /// Like [`Self::committed`], but asks the database. A reader can see a
    /// commit a moment before the writer's thread gets to announce it.
    pub(crate) async fn look_up_committed(&self) -> Result<i64, StoreError> {
        let seq = self.run(newest).await?;
        advance(&self.committed, seq);
        Ok(self.committed())
    }

    /// See [`Store::recover_orphans`].
    pub(crate) fn recover_orphans(&self) -> Result<Recovered, StoreError> {
        self.store
            .as_ref()
            .ok_or(StoreError::Closed)?
            .recover_orphans()
    }

    /// Finish the writes already asked for and close the files.
    pub(crate) fn close(&self) -> Result<(), StoreError> {
        self.store.as_ref().map_or(Ok(()), |store| store.close())
    }
}

fn newest(store: &Store) -> Result<i64, StoreError> {
    let newest = store.read(|r| {
        r.query("SELECT coalesce(max(seq), 0) FROM events", [], |row| {
            row.get(0)
        })
    })?;
    Ok(newest.first().copied().unwrap_or(0))
}

/// Never goes back: announcements can overtake each other.
fn advance(committed: &watch::Sender<i64>, seq: i64) {
    committed.send_if_modified(|last| {
        let newer = seq > *last;
        *last = seq.max(*last);
        newer
    });
}
