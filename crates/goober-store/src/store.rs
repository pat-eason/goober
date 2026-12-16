//! The store and its one writer thread.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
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
use crate::words;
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
    /// Called when the search index turns out to be damaged. Commands go through
    /// without it, until somebody calls [`Store::empty_index`] and fills it
    /// again. Like `on_commit`, it must not wait for anything.
    pub on_index_damaged: Option<Box<dyn Fn() + Send>>,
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
            on_index_damaged: None,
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
        if checked && !is_sound(&db)? && version >= words::SINCE {
            words::alone(&db, words::give_up)?;
        }
        // Before the migration, which would otherwise take a new backup and
        // then lose it to this.
        let mut purge = PurgeOutcome::Finished;
        if version > 0 {
            purge = purge::finish_at_start(&db, &files, version, options.purge_patience);
        }
        let from_version = migrate(&mut db, &files, migrations)?;
        let catalog = Catalog::load(&db)?;
        let cleaning = migrations.len() as i64 >= words::SINCE && words::has_gone(&db)?;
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
            cleaning,
            step: words::STEP,
            waiting: Vec::new(),
            wait: words::WAIT,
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
    ///
    /// When it purged text, this also waits until the words of that text are out
    /// of the search index, which can take seconds for a lot of text. Other
    /// commands go on meanwhile. After ten seconds the answer is that it is not
    /// finished, and it goes on by itself.
    pub fn write<T, E, F>(&self, f: F) -> Result<Committed<T>, E>
    where
        F: FnOnce(&mut WriteTx<'_>) -> Result<T, E> + Send + 'static,
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
    {
        let Done {
            value,
            last_seq,
            purging,
        } = self.run(|writer| writer.command(f))?;
        Ok(Committed {
            value,
            last_seq,
            purge: purging.map(Purging::wait),
        })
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
        let purging = self.run(|writer| Ok::<_, StoreError>(writer.finish_purges()))?;
        Ok(purging.wait())
    }

    /// Throw everything out of the search index, so that it can be filled again.
    /// It works on a damaged index too, and is the only thing that does. Files
    /// keep their documents, without any words: a path is in `ref_id`, and
    /// nothing else in the database has it.
    ///
    /// Everybody waits while it is done.
    pub fn empty_index(&self) -> Result<()> {
        self.run(|writer| words::alone(&writer.db, words::empty))
    }

    /// Say that the search index is damaged, when reading it has shown that.
    /// See [`WriteTx::indexing`] for what that means.
    pub fn give_up_index(&self) -> Result<()> {
        self.run(|writer| {
            words::alone(&writer.db, words::give_up)?;
            writer.tell_of_damage();
            Ok(())
        })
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

/// Whether all of the database is sound. False when only the search index is
/// not, which can be made again, and an error when something else is.
fn is_sound(db: &Connection) -> Result<bool> {
    let passes = |sql: &str| -> Result<bool> {
        let answer: String = db.query_row(sql, [], |row| row.get(0))?;
        Ok(answer == "ok")
    };
    if passes("PRAGMA quick_check(1)")? {
        return Ok(true);
    }
    let others: Vec<String> = db
        .prepare(
            "SELECT name FROM sqlite_schema WHERE type = 'table'
               AND name NOT LIKE 'search\\_%' ESCAPE '\\'",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for table in others {
        // The name comes from a migration.
        if !passes(&format!("PRAGMA quick_check(\"{table}\")"))? {
            return Err(StoreError::Corrupt);
        }
    }
    Ok(false)
}

/// What the writer thread says about a command.
struct Done<T> {
    value: T,
    last_seq: i64,
    purging: Option<Purging>,
}

/// How a purge ends.
enum Purging {
    Over(PurgeOutcome),
    /// The search index is being cleaned, and the answer comes after that.
    Later(Receiver<PurgeOutcome>),
}

impl Purging {
    /// Not for the writer thread, which does the work that this waits for.
    fn wait(self) -> PurgeOutcome {
        match self {
            Self::Over(outcome) => outcome,
            // Without an answer the thread has ended, and the next start does
            // the rest.
            Self::Later(answer) => answer
                .recv()
                .unwrap_or(PurgeOutcome::NotFinished(PurgeBlock::Index)),
        }
    }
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
    /// There are words to take out of the search index, and it is at it.
    cleaning: bool,
    /// For how long at a time.
    step: Duration,
    /// Who wants to know when that is done, and how long each waits.
    waiting: Vec<(Instant, SyncSender<PurgeOutcome>)>,
    wait: Duration,
}

impl Writer {
    fn serve(mut self, inbox: &Receiver<Message>) {
        loop {
            let message = if self.cleaning {
                // One command, if there is one, and then a step.
                inbox.recv_timeout(Duration::ZERO)
            } else if let Some(at) = self.retry_at {
                inbox.recv_timeout(at.saturating_duration_since(Instant::now()))
            } else {
                inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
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
            if self.cleaning {
                self.clean_a_little();
            } else if self.retry_at.is_some_and(|at| at <= Instant::now()) {
                // Does not wait, and leaves the store's own reads alone: what
                // is in the way may stay for hours.
                let outcome = purge::finish(&self.db, &self.files, None, Duration::ZERO);
                self.schedule(outcome);
                self.cleaning = outcome == PurgeOutcome::NotFinished(PurgeBlock::Index);
            }
        }
        self.shut_down();
    }

    fn shut_down(mut self) {
        self.readers.close(self.options.purge_patience);
        if self.retry_at.is_some() {
            self.cleaning |= !words::is_clean(&self.db).unwrap_or(true);
        }
        // Whoever quits does not wait for long, and only for a purge. The next
        // start does the rest.
        if self.waiting.is_empty() && self.retry_at.is_none() {
            self.cleaning = false;
        }
        let deadline = Instant::now() + self.options.purge_patience;
        while self.cleaning && Instant::now() < deadline {
            self.clean_a_little();
        }
        if self.cleaning {
            self.answer(PurgeOutcome::NotFinished(PurgeBlock::Index));
        } else if self.retry_at.is_some() {
            let _ = self.finish_files();
        }
        // Closing does this too, but without telling anyone to wait. What
        // cannot be copied now is still in the log for the next start.
        let _ = empty_log(&self.db, &self.files, Duration::from_millis(500));
    }

    /// Do one step of cleaning the search index, and if it was the last one,
    /// the rest of the purge.
    fn clean_a_little(&mut self) {
        let mut damaged = false;
        let done = words::clean_alone(&self.db, self.step, || damaged = true);
        if damaged {
            self.tell_of_damage();
        }
        match done {
            Ok(false) => {
                let now = Instant::now();
                let patient = |(until, answer): &(Instant, SyncSender<PurgeOutcome>)| {
                    let waits = now < *until;
                    if !waits {
                        let _ = answer.send(PurgeOutcome::NotFinished(PurgeBlock::Index));
                    }
                    waits
                };
                self.waiting.retain(patient);
            }
            // Nobody else is asked to wait when nobody waits for this.
            Ok(true) if self.waiting.is_empty() => {
                let outcome = purge::finish(&self.db, &self.files, None, Duration::ZERO);
                self.schedule(outcome);
                self.answer(outcome);
            }
            Ok(true) => {
                let outcome = self.finish_files();
                self.answer(outcome);
            }
            Err(_) => {
                self.roll_back();
                let outcome = PurgeOutcome::NotFinished(PurgeBlock::Database);
                self.schedule(outcome);
                self.answer(outcome);
            }
        }
    }

    /// The cleaning is over, for now or for good.
    fn answer(&mut self, outcome: PurgeOutcome) {
        self.cleaning = false;
        for (_, answer) in self.waiting.drain(..) {
            let _ = answer.send(outcome);
        }
    }

    fn tell_of_damage(&self) {
        if let Some(tell) = &self.options.on_index_damaged {
            let _ = catch_unwind(AssertUnwindSafe(tell));
        }
    }

    fn command<T, E, F>(&mut self, f: F) -> Result<Done<T>, E>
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
        let (found_damage, left_words) = (tx.found_damage, tx.left_words);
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
        if found_damage {
            self.tell_of_damage();
        }
        self.cleaning |= left_words;
        let purging = purged.then(|| {
            // The answer may be "not finished", and then this row has to
            // survive a power cut. Committing alone does not promise that.
            match self.files.flush_wal() {
                Ok(()) => self.finish_purges(),
                Err(_) => {
                    let outcome = PurgeOutcome::NotFinished(PurgeBlock::Database);
                    self.schedule(outcome);
                    Purging::Over(outcome)
                }
            }
        });
        Ok(Done {
            value,
            last_seq,
            purging,
        })
    }

    fn finish_purges(&mut self) -> Purging {
        if !matches!(words::is_clean(&self.db), Ok(false)) {
            return Purging::Over(self.finish_files());
        }
        let (answer, later) = mpsc::sync_channel(1);
        self.waiting.push((Instant::now() + self.wait, answer));
        self.cleaning = true;
        Purging::Later(later)
    }

    fn finish_files(&mut self) -> PurgeOutcome {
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

#[cfg(test)]
#[path = "words_tests.rs"]
mod words_tests;
