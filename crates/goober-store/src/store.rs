//! The store and its one writer thread.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use crate::connection::{Guard, lock, open_writer};
use crate::error::{Result, StoreError};
use crate::event::{Actor, ContentId};
use crate::files::Files;
use crate::migrate::{MIGRATIONS, Migration, check_version, migrate};
use crate::projection::{Catalog, rebuild};
use crate::purge::{self, PurgeBlock, PurgeOutcome, empty_log};
use crate::readers::{Reader, Readers};
use crate::write::{Sink, WriteTx};

/// Settings that tests and the engine may change. The defaults suit the app.
pub struct StoreOptions {
    /// How many reads can run at once.
    pub readers: usize,
    /// How long one read may run before the store may end it.
    pub read_limit: Duration,
    /// How long a purge waits for readers before it answers "not finished".
    /// Other writes wait meanwhile.
    pub purge_patience: Duration,
    /// How often an unfinished purge is tried again. No timer runs otherwise.
    pub purge_retry: Duration,
    /// Called in each command's transaction, in this order.
    pub sinks: Vec<Box<dyn Sink>>,
    /// Called after each command that appended events, once they are committed,
    /// with the number of the last one. A read that starts now finds them. The
    /// command's caller has not been answered yet.
    ///
    /// It runs on the writer thread, so it must not wait for anything.
    pub on_commit: Option<Box<dyn Fn(i64) + Send>>,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            readers: 4,
            read_limit: Duration::from_secs(10),
            purge_patience: Duration::from_secs(2),
            purge_retry: Duration::from_secs(5),
            sinks: Vec::new(),
            on_commit: None,
        }
    }
}

/// What happened while opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened {
    /// The version the database had, 0 for a new one.
    pub from_version: i64,
    /// The last engine did not close the database, so it was checked.
    pub checked: bool,
    /// A purge the last engine could not finish, if there was one, was tried
    /// again.
    pub purge: PurgeOutcome,
}

/// What a command returned, once it is committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Committed<T> {
    pub value: T,
    /// The number of the last event it appended, 0 when it appended none.
    pub last_seq: i64,
    /// Set when the command purged text.
    pub purge: Option<PurgeOutcome>,
}

/// The database. One per data directory and process.
///
/// Writes run one at a time on a thread of their own, in the order they were
/// asked for. Reads run on the caller's thread beside them. Methods block, so
/// async code should call them from a blocking task.
pub struct Store {
    jobs: Sender<Message>,
    readers: Arc<Readers>,
    writer: ThreadId,
    thread: Mutex<Option<JoinHandle<()>>>,
    opened: Opened,
}

enum Message {
    Run(Box<dyn FnOnce(&mut Writer) + Send>),
    Stop,
}

impl Store {
    /// Open the database in `data_dir`, creating or migrating it if needed.
    ///
    /// Development builds refuse the real data directory, as `goober-paths`
    /// does.
    pub fn open(data_dir: &Path) -> Result<Self> {
        Self::open_with(data_dir, StoreOptions::default())
    }

    pub fn open_with(data_dir: &Path, options: StoreOptions) -> Result<Self> {
        Self::open_at(data_dir, options, MIGRATIONS)
    }

    /// With fewer migrations it is the store of an earlier build.
    pub(crate) fn open_at(
        data_dir: &Path,
        options: StoreOptions,
        migrations: &[Migration],
    ) -> Result<Self> {
        let home = std::env::var_os("HOME");
        goober_paths::resolve(
            Some(data_dir.as_os_str()),
            home.as_deref().map(Path::new),
            cfg!(debug_assertions),
        )?;
        let files = Files::open(data_dir)?;
        let version = check_version(&files, migrations)?;
        let checked = files.was_left_open();
        files.prepare_database()?;

        let guard = Guard::default();
        let mut db = open_writer(&files.database(), &guard)?;
        if checked {
            quick_check(&db)?;
        }
        // Before the migration, which would otherwise take a new backup and
        // then lose it to this.
        let mut purge = PurgeOutcome::Finished;
        if version > 0 {
            purge = purge::finish(&db, &files, None, options.purge_patience);
        }
        let from_version = migrate(&mut db, &files, migrations)?;
        let catalog = Catalog::load(&db)?;
        let readers = Arc::new(Readers::open(&files.database(), options.readers)?);

        let (jobs, inbox) = mpsc::channel();
        let mut writer = Writer {
            db,
            guard,
            catalog,
            files,
            readers: Arc::clone(&readers),
            options,
            retry_at: None,
        };
        writer.schedule(purge);
        let thread = std::thread::Builder::new()
            .name("goober-store".to_owned())
            .spawn(move || writer.serve(&inbox))?;
        Ok(Self {
            jobs,
            readers,
            writer: thread.thread().id(),
            thread: Mutex::new(Some(thread)),
            opened: Opened {
                from_version,
                checked,
                purge,
            },
        })
    }

    pub fn opened(&self) -> Opened {
        self.opened
    }

    /// Run one command in one transaction and wait until it is committed.
    ///
    /// When `f` fails or panics, nothing it did is kept.
    pub fn write<T, E, F>(&self, f: F) -> Result<Committed<T>, E>
    where
        F: FnOnce(&mut WriteTx<'_>) -> Result<T, E> + Send + 'static,
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
    {
        self.run(|writer| writer.command(f))
    }

    /// Run `f` on the calling thread. All its queries see the same moment.
    ///
    /// Keep it short. While it runs, a purge has to wait for it, and after
    /// [`StoreOptions::read_limit`] the store may end it.
    pub fn read<T, E: From<StoreError>>(
        &self,
        f: impl FnOnce(&Reader<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.readers.read(f)
    }

    /// Delete text for good. See [`WriteTx::purge`] to do it as part of a
    /// larger command. Ids whose text is already gone are not an error, and
    /// the files are cleaned of words removed from the search index either way.
    pub fn purge(&self, actor: Actor, ids: &[ContentId]) -> Result<PurgeOutcome> {
        let ids = ids.to_vec();
        let done = self.write(move |tx| tx.purge(actor, &ids))?;
        Ok(done.purge.unwrap_or(PurgeOutcome::Finished))
    }

    /// Try an unfinished purge again now. `Finished` when there is none.
    pub fn finish_purges(&self) -> Result<PurgeOutcome> {
        self.run(|writer| Ok(writer.finish_purges()))
    }

    /// Empty every projection and fill it again from the log.
    pub fn rebuild_projections(&self) -> Result<()> {
        self.run(|writer| {
            let transaction = writer.db.unchecked_transaction()?;
            rebuild(&transaction, &writer.catalog)?;
            Ok(transaction.commit()?)
        })
    }

    /// Finish the writes already asked for, then close the database. Later
    /// calls fail with [`StoreError::Closed`]. Closing twice is fine.
    pub fn close(&self) -> Result<()> {
        if std::thread::current().id() == self.writer {
            return Err(StoreError::Nested);
        }
        // Fails only when the thread has already stopped.
        let _ = self.jobs.send(Message::Stop);
        let thread = lock(&self.thread).take();
        match thread.map(JoinHandle::join) {
            Some(Err(_)) => Err(StoreError::Panicked),
            Some(Ok(())) | None => Ok(()),
        }
    }

    /// Run `job` on the writer thread and wait for its answer.
    fn run<T, E>(
        &self,
        job: impl FnOnce(&mut Writer) -> Result<T, E> + Send + 'static,
    ) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
    {
        // It would wait for itself.
        if std::thread::current().id() == self.writer {
            return Err(StoreError::Nested.into());
        }
        let (answer, result) = mpsc::sync_channel(1);
        let job = Box::new(move |writer: &mut Writer| {
            // The caller may be gone; the work is done either way.
            let _ = answer.send(job(writer));
        });
        self.jobs
            .send(Message::Run(job))
            .map_err(|_| StoreError::Closed)?;
        result.recv().map_err(|_| StoreError::Closed)?
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // On the writer's own thread this fails, and the thread stops by
        // itself when `jobs` is dropped.
        let _ = self.close();
    }
}

fn quick_check(db: &Connection) -> Result<()> {
    let answer: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if answer != "ok" {
        return Err(StoreError::Corrupt);
    }
    Ok(())
}

/// Everything that only the writer thread touches.
struct Writer {
    db: Connection,
    guard: Guard,
    catalog: Catalog,
    files: Files,
    readers: Arc<Readers>,
    options: StoreOptions,
    /// Set while a purge still has to clean the files.
    retry_at: Option<Instant>,
}

impl Writer {
    fn serve(mut self, inbox: &Receiver<Message>) {
        loop {
            let message = match self.retry_at {
                Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            // Before the job, so that the log it adds to can be copied back.
            self.readers.end_older_than(self.options.read_limit);
            match message {
                Ok(Message::Run(job)) => {
                    // A command's own panic is caught closer to it. This is
                    // for the rest, so that one fault cannot stop all writes.
                    let _ = catch_unwind(AssertUnwindSafe(|| job(&mut self)));
                    self.roll_back();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            }
            // Looked at after each job too, so that a stream of writes cannot
            // put it off.
            if self.retry_at.is_some_and(|at| at <= Instant::now()) {
                // Does not wait, and leaves the store's own reads alone: what
                // is in the way may stay for hours.
                let outcome = purge::finish(&self.db, &self.files, None, Duration::ZERO);
                self.schedule(outcome);
            }
        }
        self.shut_down();
    }

    fn shut_down(mut self) {
        self.readers.close(self.options.purge_patience);
        if self.retry_at.is_some() {
            let _ = self.finish_purges();
        }
        // Closing does this too, but without telling anyone to wait. What
        // cannot be copied now is still in the log for the next start.
        let _ = empty_log(&self.db, &self.files, Duration::from_millis(500));
    }

    fn command<T, E, F>(&mut self, f: F) -> Result<Committed<T>, E>
    where
        F: FnOnce(&mut WriteTx<'_>) -> Result<T, E>,
        E: From<StoreError>,
    {
        self.db
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(StoreError::from)?;
        let mut tx = WriteTx::new(&self.db, &self.guard, &self.catalog);
        let sinks = &mut self.options.sinks;
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let value = f(&mut tx)?;
            tx.finish(sinks)?;
            Ok(value)
        }));
        let (last_seq, purged) = (tx.last_seq, tx.purged);
        let value = match outcome {
            Ok(Ok(value)) => value,
            Ok(Err(err)) => {
                self.roll_back();
                return Err(err);
            }
            Err(_) => {
                self.roll_back();
                return Err(StoreError::Panicked.into());
            }
        };
        if let Err(err) = self.db.execute_batch("COMMIT") {
            self.roll_back();
            return Err(StoreError::from(err).into());
        }
        if let Some(on_commit) = self.options.on_commit.as_ref().filter(|_| last_seq > 0) {
            // The command is done, whatever happens in there.
            let _ = catch_unwind(AssertUnwindSafe(|| on_commit(last_seq)));
        }
        let purge = purged.then(|| {
            // The answer may be "not finished", and then this row has to
            // survive a power cut. Committing alone does not promise that.
            match self.files.flush_wal() {
                Ok(()) => self.finish_purges(),
                Err(_) => {
                    let outcome = PurgeOutcome::NotFinished(PurgeBlock::Database);
                    self.schedule(outcome);
                    outcome
                }
            }
        });
        Ok(Committed {
            value,
            last_seq,
            purge,
        })
    }

    fn finish_purges(&mut self) -> PurgeOutcome {
        let patience = self.options.purge_patience;
        let outcome = purge::finish(&self.db, &self.files, Some(&self.readers), patience);
        self.schedule(outcome);
        outcome
    }

    /// Plan another try when there has to be one.
    fn schedule(&mut self, outcome: PurgeOutcome) {
        self.retry_at = match outcome {
            PurgeOutcome::Finished => None,
            PurgeOutcome::NotFinished(_) => Some(Instant::now() + self.options.purge_retry),
        };
    }

    fn roll_back(&self) {
        if !self.db.is_autocommit() {
            let _ = self.db.execute_batch("ROLLBACK");
        }
    }
}

#[cfg(test)]
#[path = "purge_tests.rs"]
mod purge_tests;
