//! `engine-bench sqlite`: appending events at a steady rate.
//!
//! Each event is written the way the store will write it: one transaction on
//! one writer thread that appends to an append-only log, stores a piece of
//! text, and updates one projection row.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

use rusqlite::{Connection, params};
use serde_json::json;

use crate::data_dir::DataDir;
use crate::metrics::{CpuMeter, Timings, mb, round};
use crate::{Result, report};

#[derive(clap::Args)]
pub struct Args {
    /// Events offered per second. 0 means as fast as they can be written.
    #[arg(long, default_value_t = 5_000)]
    events_per_sec: u64,
    #[arg(long, default_value_t = 20)]
    seconds: u64,
    /// Most events in one transaction. 1 is the hardest case.
    #[arg(long, default_value_t = 1)]
    batch: usize,
    /// Report file. Standard output when missing.
    #[arg(long)]
    json: Option<PathBuf>,
}

const SCHEMA: &str = "
    CREATE TABLE events (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        id TEXT NOT NULL UNIQUE,
        ts INTEGER NOT NULL,
        actor TEXT NOT NULL,
        kind TEXT NOT NULL,
        entity_type TEXT NOT NULL,
        entity_id TEXT NOT NULL,
        payload TEXT NOT NULL,
        v INTEGER NOT NULL
    );
    CREATE TRIGGER events_no_update BEFORE UPDATE ON events
        BEGIN SELECT RAISE(ABORT, 'append only'); END;
    CREATE TRIGGER events_no_delete BEFORE DELETE ON events
        BEGIN SELECT RAISE(ABORT, 'append only'); END;
    CREATE TABLE content (
        id TEXT PRIMARY KEY, kind TEXT NOT NULL, body TEXT NOT NULL, created_seq INTEGER NOT NULL
    );
    CREATE TABLE session (id TEXT PRIMARY KEY, messages INTEGER NOT NULL, last_seq INTEGER NOT NULL);
";

struct Event {
    number: u64,
    due: Instant,
}

pub fn run(args: Args) -> Result<()> {
    if args.seconds == 0 || args.batch == 0 {
        return Err("--seconds and --batch must be at least 1".into());
    }
    let data_dir = DataDir::open()?;
    let file = data_dir
        .path()
        .join(format!("bench-{}.db", std::process::id()));
    let database = open(&file)?;
    let journal: String = database.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;

    let (send, receive) = sync_channel(100_000);
    let batch = args.batch;
    let cpu = CpuMeter::start()?;
    let started = Instant::now();
    let writer = std::thread::spawn(move || write(database, &receive, batch));

    let run_for = Duration::from_secs(args.seconds);
    let mut number = 0;
    while started.elapsed() < run_for {
        let due = match args.events_per_sec {
            0 => u64::MAX,
            rate => (started.elapsed().as_secs_f64() * rate as f64) as u64,
        };
        if number >= due {
            std::thread::sleep(Duration::from_micros(500));
            continue;
        }
        let event = Event {
            number,
            due: Instant::now(),
        };
        // Fails only when the writer has stopped; its error is reported below.
        if send.send(event).is_err() {
            break;
        }
        number += 1;
    }
    drop(send);
    let written = writer.join().map_err(|_| "the writer thread panicked")??;
    // From the first event offered to the last one committed, so a backlog
    // lowers the result.
    let elapsed = started.elapsed().as_secs_f64();
    let cpu = cpu.percent()?;

    let check = Connection::open(&file)?;
    let stored: i64 = check.query_row("SELECT count(*) FROM events", [], |row| row.get(0))?;
    if stored as u64 != number {
        return Err(format!("stored {stored} events of {number}").into());
    }
    drop(check);
    let size = std::fs::metadata(&file)?.len();
    for suffix in ["", "-wal", "-shm"] {
        let mut path = file.clone().into_os_string();
        path.push(suffix);
        let _ = std::fs::remove_file(path);
    }

    let result = json!({
        "tool": "engine-bench sqlite",
        "events_per_sec_offered": args.events_per_sec,
        "seconds": args.seconds,
        "batch_max": args.batch,
        "events": stored,
        "commits": written.commits.count(),
        "elapsed_s": round(elapsed, 3),
        "sustained_events_per_sec": round(stored as f64 / elapsed, 1),
        "p50_commit_ms": written.commits.percentile(50.0),
        "p95_commit_ms": written.commits.percentile(95.0),
        "p99_commit_ms": written.commits.percentile(99.0),
        "max_commit_ms": written.commits.percentile(100.0),
        "p99_queued_ms": written.queued.percentile(99.0),
        "max_queued_ms": written.queued.percentile(100.0),
        "cpu_pct": cpu,
        "samples": written.commits.count(),
        "database_mb": mb(size),
        "sqlite_version": rusqlite::version(),
        "journal_mode": journal,
        "synchronous": "NORMAL",
    });
    report(args.json, &result)
}

fn open(file: &PathBuf) -> Result<Connection> {
    let database = Connection::open(file)?;
    database.pragma_update(None, "journal_mode", "WAL")?;
    database.pragma_update(None, "synchronous", "NORMAL")?;
    database.execute_batch(SCHEMA)?;
    Ok(database)
}

struct Written {
    /// One whole transaction each, commit included.
    commits: Timings,
    /// From an event being offered to it being committed.
    queued: Timings,
}

fn write(mut database: Connection, events: &Receiver<Event>, batch: usize) -> Result<Written> {
    let mut commits = Vec::new();
    let mut queued = Vec::new();
    while let Ok(first) = events.recv() {
        let pending: Vec<Event> = std::iter::once(first)
            .chain(events.try_iter().take(batch - 1))
            .collect();
        let started = Instant::now();
        let transaction = database.transaction()?;
        for event in &pending {
            append(&transaction, event.number)?;
        }
        transaction.commit()?;
        commits.push(started.elapsed());
        queued.extend(pending.iter().map(|event| event.due.elapsed()));
    }
    Ok(Written {
        commits: Timings::new(commits),
        queued: Timings::new(queued),
    })
}

fn append(database: &Connection, number: u64) -> Result<()> {
    let id = format!("01J{number:023}");
    let session = format!("01S{:023}", number % 300);
    let payload = format!(r#"{{"message":"{id}","session":"{session}","kind":"chat"}}"#);
    let body = format!(
        "message {number} {}",
        "lorem ipsum dolor sit amet ".repeat(8)
    );
    database
        .prepare_cached(
            "INSERT INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
             VALUES (?1, ?2, 'app', 'message.created', 'message', ?1, ?3, 1)",
        )?
        .execute(params![id, number as i64, payload])?;
    let seq = database.last_insert_rowid();
    database
        .prepare_cached("INSERT INTO content VALUES (?1, 'message', ?2, ?3)")?
        .execute(params![id, body, seq])?;
    database
        .prepare_cached(
            "INSERT INTO session VALUES (?1, 1, ?2) ON CONFLICT (id)
             DO UPDATE SET messages = messages + 1, last_seq = excluded.last_seq",
        )?
        .execute(params![session, seq])?;
    Ok(())
}
