//! How fast the index is when it is large. Run by hand, on a machine that does
//! nothing else:
//!
//! ```sh
//! cargo test --release -p goober-search search_latency -- --ignored --nocapture
//! ```
//!
//! It writes `bench/results/search-latency.json`. `GOOBER_SEARCH_DOCS` is the
//! number of documents, or several with commas between them; without it there are
//! 200,000. What the file says about other numbers stays. Each takes a few
//! minutes. No automated test looks at any of this.

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::{Desk, Dice, To, data_dir, open, raw, replace_files};
use goober_protocol::search::SearchKind;
use goober_search::{MAX_FILES, Query, Reason, Rebuild, Scope, needed, search};
use goober_store::{
    Actor, ContentId, ContentKind, Id, NewEvent, PurgeOutcome, RowChange, Store, StoreError, Value,
};
use serde_json::{Value as Json, json};

/// Words that are used as often as those of a language: the second half as
/// often as the first, the third a third as often, and so on.
struct Words {
    words: Vec<String>,
    sums: Vec<f64>,
}

impl Words {
    fn new(dice: &mut Dice) -> Self {
        let mut sum = 0.0;
        let words = (0..30_000).map(|_| {
            let letters = (0..1 + dice.below(4)).flat_map(|_| {
                let first = *dice.pick(&b"bcdfghklmnprstvwz"[..]);
                let vowel = *dice.pick(&b"aeiou"[..]);
                let last = (dice.below(3) == 0).then(|| *dice.pick(&b"lmnrst"[..]));
                [Some(first), Some(vowel), last].into_iter().flatten()
            });
            letters.map(char::from).collect()
        });
        Self {
            words: words.collect(),
            sums: (0..30_000)
                .map(|rank| {
                    sum += 1.0 / (f64::from(rank) + 2.7);
                    sum
                })
                .collect(),
        }
    }

    fn pick(&self, dice: &mut Dice) -> &str {
        let most = self.sums[self.sums.len() - 1];
        let at = dice.below(1 << 30) as f64 / f64::from(1 << 30) * most;
        let place = self.sums.partition_point(|sum| *sum < at);
        &self.words[place.min(self.words.len() - 1)]
    }

    fn text(&self, dice: &mut Dice, least: usize, most: usize) -> String {
        let count = least + dice.below(most - least + 1);
        let words: Vec<_> = (0..count).map(|_| self.pick(dice)).collect();
        words.join(" ")
    }

    /// A message: most are short, and one in thirty is long.
    fn message(&self, dice: &mut Dice) -> String {
        match dice.below(30) {
            0 => self.text(dice, 200, 600),
            _ => self.text(dice, 15, 60),
        }
    }

    /// The first letters of a word that is in use.
    fn beginning(&self, dice: &mut Dice, letters: usize) -> &str {
        loop {
            if let Some(beginning) = self.pick(dice).get(..letters) {
                return beginning;
            }
        }
    }
}

/// Milliseconds.
fn ms(time: Duration) -> f64 {
    (time.as_secs_f64() * 1e6).round() / 1e3
}

/// The middle and the worst of some times, by the nearest rank.
fn spread(mut times: Vec<Duration>) -> Json {
    times.sort_unstable();
    let at = |percent: usize| {
        let rank = (times.len() * percent).div_ceil(100);
        ms(times[rank.max(1) - 1])
    };
    json!({
        "samples": times.len(), "p50_ms": at(50), "p95_ms": at(95), "p99_ms": at(99),
        "max_ms": at(100),
    })
}

/// What Activity Monitor shows for this process, in megabytes.
fn footprint(scratch: &Path) -> f64 {
    let file = scratch.join("footprint.json");
    let done = std::process::Command::new("/usr/bin/footprint")
        .args(["-p", &std::process::id().to_string(), "-j"])
        .arg(&file)
        .output()
        .expect("runs");
    assert!(done.status.success());
    let report: Json = serde_json::from_slice(&std::fs::read(&file).expect("reads")).expect("JSON");
    let bytes = report["processes"][0]["auxiliary"]["phys_footprint"].as_f64();
    (bytes.expect("a number") / 1e5).round() / 10.0
}

/// Write this many rows in each command.
const TOGETHER: usize = 500;

fn say(store: &Store, sessions: Vec<Id>, texts: Vec<String>) -> Vec<Id> {
    let done = store.write(move |tx| {
        let mut ids = Vec::new();
        for (session, text) in sessions.iter().zip(texts) {
            let id = Id::new();
            let body = tx.text(ContentKind::MESSAGE, text);
            let row = RowChange::insert(
                "message",
                [("id", (&id).into())],
                [
                    ("session_id", session.into()),
                    ("kind", "chat".into()),
                    ("author", "user".into()),
                    ("body_content_id", (&body).into()),
                    ("state", "complete".into()),
                    ("created_seq", Value::SEQ),
                    ("placed_seq", Value::SEQ),
                ],
            );
            tx.append(NewEvent::new(Actor::User, "message.added", "message", &id).row(row))?;
            ids.push(id);
        }
        Ok::<_, StoreError>(ids)
    });
    done.expect("writes").value
}

fn title(store: &Store, session: &Id, text: String) {
    let session = session.clone();
    let done = store.write(move |tx| {
        let text = tx.text(ContentKind::TITLE, text);
        let row = RowChange::update(
            "session",
            [("id", (&session).into())],
            [("title_content_id", (&text).into())],
        );
        tx.append(NewEvent::new(Actor::User, "session.renamed", "session", &session).row(row))
    });
    done.expect("writes");
}

/// The times of some single commands, for comparing a store with the index and
/// one without.
fn commands(store: &Store, words: &Words, sessions: &[Id]) -> Json {
    let mut dice = Dice(99);
    let mut timed = |count: usize, job: &mut dyn FnMut(&mut Dice)| {
        let times = (0..count).map(|_| {
            let started = Instant::now();
            job(&mut dice);
            started.elapsed()
        });
        spread(times.collect())
    };
    let one = |dice: &mut Dice| vec![dice.pick(sessions).clone()];
    let message = timed(1_000, &mut |dice| {
        let text = words.message(dice);
        say(store, one(dice), vec![text]);
    });
    let long = timed(200, &mut |dice| {
        let text = words.text(dice, 1_000, 1_000);
        say(store, one(dice), vec![text]);
    });
    let rename = timed(500, &mut |dice| {
        let text = words.text(dice, 1, 6);
        title(store, dice.pick(sessions), text);
    });
    let started = Instant::now();
    let event = timed(20_000, &mut |dice| touch(store, dice.pick(sessions)));
    let per_second = 20_000.0 / started.elapsed().as_secs_f64();
    json!({
        "message": message, "message_of_4096_characters": long, "rename": rename,
        "event_without_text": event, "events_per_second": per_second.round(),
    })
}

fn queries(store: &Store, words: &Words, letters: &[usize], count: usize) -> Json {
    let mut dice = Dice(3);
    let mut found = 0;
    let times = (0..count).map(|_| {
        let parts: Vec<_> = letters
            .iter()
            .map(|letters| words.beginning(&mut dice, *letters).to_owned())
            .collect();
        let query = Query {
            text: parts.join(" "),
            kinds: SearchKind::ALL.to_vec(),
            scope: Scope::Everything,
            limit: 20,
            near: None,
        };
        let started = Instant::now();
        let answer = search(store, &query).expect("searches");
        let time = started.elapsed();
        found += answer.groups.iter().map(|group| group.total).sum::<u64>();
        time
    });
    let mut times = spread(times.collect());
    times["documents_found_mean"] = json!(found / count as u64);
    times
}

/// Purge these messages, each group at once. Meanwhile somebody else writes one
/// small event after the other, and what counts is the longest that one of them
/// took while a purge was under way.
fn purges(store: &Store, sessions: &[Id], groups: &[&[Id]]) -> Json {
    let groups: Vec<Vec<ContentId>> = groups
        .iter()
        .map(|messages| {
            let ids = messages.iter().map(|message| {
                let sql = "SELECT body_content_id FROM message WHERE id = ?1";
                let body = store.read(|r| r.query(sql, [message.as_str()], |row| row.get(0)));
                let body: String = body.expect("reads").remove(0);
                ContentId::parse(&body).expect("an id")
            });
            ids.collect()
        })
        .collect();
    let done = AtomicBool::new(false);
    let (times, waits) = std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            let mut waits = Vec::new();
            while !done.load(Ordering::Relaxed) {
                let started = Instant::now();
                touch(store, &sessions[waits.len() % sessions.len()]);
                waits.push((started, started.elapsed()));
                std::thread::sleep(Duration::from_millis(1));
            }
            waits
        });
        let times: Vec<_> = groups
            .iter()
            .map(|ids| {
                let started = Instant::now();
                let mut outcome = store.purge(Actor::User, ids).expect("purges");
                // It answers after a while in any case. Ask until it is done.
                while outcome != PurgeOutcome::Finished {
                    outcome = store.finish_purges().expect("goes on");
                }
                let time = started.elapsed();
                std::thread::sleep(Duration::from_millis(50));
                (started, time)
            })
            .collect();
        done.store(true, Ordering::Relaxed);
        (times, other.join().expect("writes"))
    });
    let longest = times.iter().map(|(from, time)| {
        let during = waits
            .iter()
            .filter(|(start, wait)| *start < *from + *time && *start + *wait > *from);
        during.map(|(_, wait)| *wait).max().unwrap_or_default()
    });
    let longest = spread(longest.collect());
    json!({
        "finished_after": spread(times.iter().map(|(_, time)| *time).collect()),
        "longest_wait_of_others": longest,
    })
}

/// What most events are: they say something and change no text.
fn touch(store: &Store, session: &Id) {
    let row = RowChange::update(
        "session",
        [("id", session.into())],
        [("updated_seq", Value::SEQ)],
    );
    let event = NewEvent::new(Actor::System, "session.touched", "session", session);
    store
        .write(move |tx| tx.append(event.row(row)))
        .expect("writes");
}

#[test]
#[ignore = "a benchmark, run by hand"]
fn search_latency() {
    if cfg!(debug_assertions) {
        panic!("only a release build says anything");
    }
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/results/search-latency.json");
    let sizes = std::env::var("GOOBER_SEARCH_DOCS").unwrap_or_else(|_| "200000".to_owned());
    for size in sizes.split(',') {
        let documents: usize = size.trim().parse().expect("a number");
        let before = load();
        let mut measured = measure(documents);
        measured["load_averages"] = json!([before, load()]);
        // Beside what is there about other sizes.
        let report = std::fs::read(&file).ok();
        let report = report.and_then(|report| serde_json::from_slice(&report).ok());
        let mut report: BTreeMap<String, Json> = report.unwrap_or_default();
        report.insert(format!("documents_{documents}"), measured);
        let text = serde_json::to_string_pretty(&report).expect("JSON") + "\n";
        std::fs::write(&file, &text).expect("writes");
        println!("{text}");
    }
}

/// How busy the machine was in the last 1, 5 and 15 minutes.
fn load() -> String {
    let load = std::process::Command::new("/usr/bin/uptime").output();
    let load = String::from_utf8(load.expect("runs").stdout).expect("text");
    let load = load.split("load averages:").nth(1).unwrap_or_default();
    load.trim().to_owned()
}

/// Fills a directory for a measurement of the whole app, and measures nothing:
/// `pnpm -C app bench:search` starts it, with the directory in
/// `GOOBER_SEARCH_INTO`.
#[test]
#[ignore = "a part of a benchmark"]
fn search_fill() {
    let into = std::env::var_os("GOOBER_SEARCH_INTO").expect("where to");
    let documents = std::env::var("GOOBER_SEARCH_DOCS").expect("how many");
    let documents = documents.parse().expect("a number");
    let desk = Desk::new();
    let mut dice = Dice(1);
    let words = Words::new(&mut dice);
    let Filled {
        projects, sessions, ..
    } = fill(&desk, &words, &mut dice, documents);
    // As many again without a title. The app looks through how those began.
    let untitled: Vec<Id> = sessions
        .iter()
        .map(|_| {
            let project = &dice.pick(&projects).0;
            desk.add(
                "session",
                vec![
                    ("project_id", To::Value(project.into())),
                    ("kind", To::Value("chat".into())),
                ],
            )
        })
        .collect();
    for some in untitled.chunks(TOGETHER) {
        let texts = some.iter().map(|_| words.message(&mut dice)).collect();
        say(&desk.store, some.to_vec(), texts);
    }
    desk.store.close().expect("closes");
    common::crash_copy(desk.path(), Path::new(&into));
}

/// What is there to look for, all of it made up.
struct Filled {
    files: usize,
    /// Each with its workspace.
    projects: Vec<(Id, Id)>,
    sessions: Vec<Id>,
    /// Messages of up to 1,000 characters, and of more.
    short: Vec<Id>,
    long: Vec<Id>,
    text_bytes: usize,
    messages_per_second: f64,
}

fn fill(desk: &Desk, words: &Words, dice: &mut Dice, documents: usize) -> Filled {
    // A third of them are files.
    let workspaces = (documents * 3 / 10).div_ceil(MAX_FILES);
    let files = documents * 3 / 10 / workspaces;
    let mut projects = Vec::new();
    let mut text_bytes = 0;
    for number in 0..60 {
        let channel = desk.channel(&words.text(dice, 1, 2), &words.text(dice, 5, 20));
        let name = words.text(dice, 1, 2);
        let (project, workspace) = desk.project(&channel, &name, &words.text(dice, 5, 20));
        desk.agent(&format!("agent-{number}"), &words.text(dice, 1, 2));
        if number < workspaces {
            let mut paths = std::collections::BTreeSet::new();
            while paths.len() < files {
                let folders = words.text(dice, 1, 4).replace(' ', "/");
                let name = words.text(dice, 1, 3).replace(' ', "-");
                paths.insert(format!("{folders}/{name}.ts"));
            }
            text_bytes += paths.iter().map(String::len).sum::<usize>();
            replace_files(&desk.store, &workspace, paths.into_iter().collect());
        }
        projects.push((project, workspace));
    }
    let mut sessions = Vec::new();
    for _ in 0..documents / 70 {
        let title = words.text(dice, 1, 6);
        text_bytes += title.len();
        let project = &dice.pick(&projects).0;
        sessions.push(desk.session(project, &title));
    }
    for session in sessions.iter().step_by(2) {
        desk.thread(session, &words.text(dice, 1, 6));
    }
    let count = || -> usize {
        let sql = "SELECT count(*) FROM search_doc";
        let count: i64 = raw(desk.path())
            .query_row(sql, [], |row| row.get(0))
            .expect("counts");
        usize::try_from(count).expect("a count")
    };
    let mut messages = Vec::new();
    let mut long = Vec::new();
    let missing = documents - count();
    let started = Instant::now();
    while messages.len() < missing {
        let some = TOGETHER.min(missing - messages.len());
        let texts: Vec<_> = (0..some).map(|_| words.message(dice)).collect();
        text_bytes += texts.iter().map(String::len).sum::<usize>();
        let places = (0..some).map(|_| dice.pick(&sessions).clone()).collect();
        let is_long: Vec<bool> = texts.iter().map(|text| text.len() > 1_000).collect();
        let ids = say(&desk.store, places, texts);
        let these = ids.iter().zip(is_long).filter(|(_, is_long)| *is_long);
        long.extend(these.map(|(id, _)| id.clone()));
        messages.extend(ids);
    }
    let long_ones: std::collections::HashSet<Id> = long.iter().cloned().collect();
    let short: Vec<Id> = messages
        .iter()
        .filter(|id| !long_ones.contains(id))
        .cloned()
        .collect();
    let messages_per_second = (missing as f64 / started.elapsed().as_secs_f64()).round();
    assert_eq!(count(), documents);
    println!("{documents} documents");
    Filled {
        files: files * workspaces,
        projects,
        sessions,
        short,
        long,
        text_bytes,
        messages_per_second,
    }
}

fn measure(documents: usize) -> Json {
    let desk = Desk::new();
    let before = footprint(desk.path());
    let mut dice = Dice(1);
    let words = Words::new(&mut dice);
    let Filled {
        files,
        projects,
        sessions,
        short,
        long,
        text_bytes,
        messages_per_second,
    } = fill(&desk, &words, &mut dice, documents);

    let index_bytes = |desk: &Desk| -> f64 {
        let sql = "SELECT sum(pgsize) FROM dbstat WHERE name LIKE 'search_%'";
        let bytes: Result<i64, _> = raw(desk.path()).query_row(sql, [], |row| row.get(0));
        bytes.map_or_else(
            |_| {
                let sql = "SELECT (SELECT sum(length(block)) FROM search_fts_data)
                             + (SELECT sum(length(ref_id) + 120) FROM search_doc)
                             + (SELECT sum(octet_length(title) + octet_length(body) + 8)
                                FROM search_text)";
                let bytes: i64 = raw(desk.path())
                    .query_row(sql, [], |row| row.get(0))
                    .expect("adds up");
                bytes as f64
            },
            |bytes| bytes as f64,
        )
    };
    let size = index_bytes(&desk);

    let latency = json!({
        "letters_2_to_4": {
            "2": queries(&desk.store, &words, &[2], 200),
            "3": queries(&desk.store, &words, &[3], 200),
            "4": queries(&desk.store, &words, &[4], 200),
        },
        "one_letter": queries(&desk.store, &words, &[1], 60),
        "two_words": queries(&desk.store, &words, &[4, 2], 200),
    });
    let after_queries = footprint(desk.path());
    println!("queries done");

    let with_index = commands(&desk.store, &words, &sessions);

    // Somebody writes one small thing after the other while it is made again.
    let started = Instant::now();
    let done = AtomicBool::new(false);
    let (busy, longest_step, waits) = std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let mut dice = Dice(5);
            let mut waits = Vec::new();
            while !done.load(Ordering::Relaxed) {
                let text = words.text(&mut dice, 15, 60);
                let started = Instant::now();
                say(&desk.store, vec![dice.pick(&sessions).clone()], vec![text]);
                waits.push(started.elapsed());
                std::thread::sleep(Duration::from_millis(5));
            }
            waits
        });
        let mut rebuild =
            Rebuild::begin(&desk.store, Actor::User, Reason::Requested).expect("begins");
        let (mut busy, mut longest) = (Duration::ZERO, Duration::ZERO);
        while !rebuild.is_done() {
            let started = Instant::now();
            let pause = rebuild.step(&desk.store).expect("does a part");
            busy += started.elapsed();
            longest = longest.max(started.elapsed());
            std::thread::sleep(pause);
        }
        done.store(true, Ordering::Relaxed);
        (busy, longest, writer.join().expect("writes"))
    });
    let seconds = |time: Duration| (time.as_secs_f64() * 10.0).round() / 10.0;
    let mut rebuild = json!({
        "seconds": seconds(started.elapsed()), "seconds_at_work": seconds(busy),
        "longest_step_ms": ms(longest_step), "write_beside_it": spread(waits),
        "index_mb_after": (index_bytes(&desk) / 1e5).round() / 10.0,
    });
    let after_rebuild = footprint(desk.path());
    println!("rebuild done");

    // What a start does, and what it does after a migration.
    let started = Instant::now();
    assert_eq!(needed(&desk.store).expect("looks"), None);
    rebuild["check_at_start_ms"] = json!(ms(started.elapsed()));
    let started = Instant::now();
    Rebuild::begin(&desk.store, Actor::System, Reason::Migrated)
        .and_then(|rebuild| rebuild.finish(&desk.store))
        .expect("looks at every document");
    rebuild["seconds_at_work_when_nothing_is_wrong"] = json!(seconds(started.elapsed()));

    // Twenty thousand files at once, as when a workspace goes to the Trash.
    let workspace = projects[0].1.clone();
    let started = Instant::now();
    desk.change(
        "workspace",
        &workspace,
        vec![("state", To::Value("trashed".into()))],
    );
    let trashed = started.elapsed();

    // The first one also takes out the words of those files.
    let purge = |groups: &[&[Id]]| purges(&desk.store, &sessions, groups);
    let after_files = purge(&[&short[..1]]);
    let each = |from: &[Id], count: usize| -> Vec<Id> {
        let step = from.len() / count;
        from[1..]
            .iter()
            .step_by(step)
            .take(count)
            .cloned()
            .collect()
    };
    let (few_words, many_words) = (each(&short[1_000..], 60), each(&long, 30));
    let one_by_one = |ids: &[Id]| purge(&ids.chunks(1).collect::<Vec<_>>());
    let purge_of_one_message = json!({
        // Nothing to delete: how long the drive takes to empty its cache, which
        // every purge waits for.
        "of_nothing": purge(&[&[][..]; 60]),
        "of_15_to_60_words": one_by_one(&few_words),
        "of_200_to_600_words": one_by_one(&many_words),
    });
    let at_once = purge(&short[1..1_000].chunks(333).collect::<Vec<_>>());
    println!("purges done");

    // The same commands without the index, on the same database.
    let dir = data_dir();
    desk.store.close().expect("closes");
    common::crash_copy(desk.path(), dir.path());
    let bare = Store::open(dir.path()).expect("opens");
    let without_index = commands(&bare, &words, &sessions);
    bare.close().expect("closes");
    drop(open(desk.path()));

    json!({
        "documents": documents,
        "of_files": files,
        "text_mb": (text_bytes as f64 / 1e5).round() / 10.0,
        "index_mb": (size / 1e5).round() / 10.0,
        "index_times_text": (size / text_bytes as f64 * 100.0).round() / 100.0,
        "messages_filled_per_second": messages_per_second,
        "queries": latency,
        "commands_with_index": with_index,
        "commands_without_index": without_index,
        "rebuild": rebuild,
        "purge_of_one_message": purge_of_one_message,
        "purge_of_333_messages": at_once,
        "workspace_with_files_to_trash_ms": ms(trashed),
        "purge_after_that": after_files,
        "memory": {
            "before_mb": before, "after_queries_mb": after_queries, "after_rebuild_mb": after_rebuild,
        },
    })
}
