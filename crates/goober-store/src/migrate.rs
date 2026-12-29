//! Bringing a database to the version this build knows.
//!
//! Forward only. All pending migrations run in one transaction, so a failure
//! leaves the database at the version it had, and the one backup, taken before
//! the first of them, is never a copy of something in between.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::error::{Result, StoreError};
use crate::event::now_ms;
use crate::files::Files;
use crate::projection::{Catalog, rebuild};

pub(crate) struct Migration {
    pub(crate) version: i64,
    pub(crate) name: &'static str,
    pub(crate) sql: &'static str,
}

/// Every file in `migrations/`, put here by `build.rs`.
pub(crate) const MIGRATIONS: &[Migration] = include!(concat!(env!("OUT_DIR"), "/migrations.rs"));

/// A migration whose first line is this has changed a projection in a way that
/// the log can fill again, for example by dropping and recreating it.
const REBUILD: &str = "-- goober: rebuild projections";

fn latest(migrations: &[Migration]) -> i64 {
    migrations.last().map_or(0, |last| last.version)
}

/// The version of the database, or an error when this build must not open it.
/// Changes nothing, not even the files SQLite keeps beside the database.
pub(crate) fn check_version(files: &Files, migrations: &[Migration]) -> Result<i64> {
    let Some(db) = files.inspect()? else {
        return Ok(0);
    };
    let found = version(&db)?;
    let supported = latest(migrations);
    if found > supported {
        return Err(StoreError::NewerDatabase { found, supported });
    }
    if found == 0 {
        // A crash while creating the database leaves one without tables.
        let tables: i64 =
            db.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
        if tables > 0 {
            return Err(StoreError::NotGoober);
        }
    }
    Ok(found)
}

fn version(db: &Connection) -> Result<i64> {
    let known = db
        .query_row(
            "SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'schema_version'",
            [],
            |_| Ok(()),
        )
        .optional()?;
    match known {
        None => Ok(0),
        Some(()) => Ok(db.query_row(
            "SELECT coalesce(max(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )?),
    }
}

/// Apply what is missing. Returns the version the database had.
pub(crate) fn migrate(db: &mut Connection, files: &Files, migrations: &[Migration]) -> Result<i64> {
    let from = version(db)?;
    let pending: Vec<&Migration> = migrations.iter().filter(|m| m.version > from).collect();
    let Some(last) = pending.last() else {
        return Ok(from);
    };
    if from > 0 {
        files.back_up(db)?;
    }
    run(db, &pending).map_err(|err| StoreError::Migration {
        version: last.version,
        why: err.to_string(),
    })?;
    Ok(from)
}

fn run(db: &mut Connection, pending: &[&Migration]) -> Result<()> {
    let transaction = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Lets a migration recreate a table that others refer to. What it leaves
    // is checked below.
    transaction.execute_batch(
        "PRAGMA defer_foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS schema_version (
           version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL
         ) STRICT;",
    )?;
    for migration in pending {
        transaction.execute_batch(migration.sql)?;
        transaction.execute(
            "INSERT INTO schema_version VALUES (?1, ?2, ?3)",
            (migration.version, migration.name, now_ms()),
        )?;
    }
    if pending.iter().any(|m| m.sql.starts_with(REBUILD)) {
        rebuild(&transaction, &Catalog::load(&transaction)?)?;
    }
    let broken = transaction
        .query_row("PRAGMA foreign_key_check", [], |row| {
            row.get::<_, String>(0)
        })
        .optional()?;
    if let Some(table) = broken {
        return Err(StoreError::invalid(format!("{table} has a dangling key")));
    }
    Ok(transaction.commit()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::{Guard, open_writer};
    use crate::history::watch::Watch;
    use crate::history::{
        projections, seed_chat, seed_decisions, seed_document_replies, seed_documents,
        seed_every_decision, seed_first, seed_handed_documents, seed_inbox, seed_layout,
        seed_plan_use, seed_plans, seed_reading, seed_sent_plans, seed_tasks, seed_unsent,
        seed_viewed,
    };
    use crate::testing::{data_dir, read_raw};
    use crate::{Actor, ContentKind, Id, LayoutPlace, LayoutProgram, NewEvent, RowChange, Value};

    const FIRST: Migration = Migration {
        version: 1,
        name: "0001_core",
        sql: MIGRATIONS[0].sql,
    };
    const SECOND: Migration = Migration {
        version: 2,
        name: "0002_more",
        sql: "ALTER TABLE project ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
    };

    fn open(files: &Files, migrations: &[Migration]) -> Result<(Connection, i64)> {
        check_version(files, migrations)?;
        files.prepare_database()?;
        let mut db = open_writer(&files.database(), &Guard::default())?;
        let from = migrate(&mut db, files, migrations)?;
        Ok((db, from))
    }

    fn columns(db: &Connection) -> Vec<String> {
        db.prepare("SELECT name FROM pragma_table_info('project')")
            .and_then(|mut names| names.query_map([], |row| row.get(0))?.collect())
            .expect("lists")
    }

    /// The store of the first build.
    fn first_store(dir: &std::path::Path) -> crate::Store {
        crate::Store::open_at(dir, crate::StoreOptions::default(), &[FIRST]).expect("opens")
    }

    /// A migrated database and one that was filled again from its log are the
    /// same, so no value came from the migration alone.
    #[test]
    fn migration_rebuild_identical() {
        let dir = data_dir();
        let store = first_store(dir.path());
        let world = seed_first(&store);
        store.close().expect("closes");
        let first = projections(dir.path());

        let store = crate::Store::open(dir.path()).expect("migrates");
        assert_eq!(store.opened().from_version, 1);
        let migrated = projections(dir.path());
        for (table, rows) in &first {
            let now = &migrated[table];
            assert_eq!(rows.len(), now.len(), "{table}");
            for row in rows {
                // New columns come last. An old row has nothing in them, or the
                // default: every project is asked to suggest tasks, and to bring
                // up what the user has to decide, none asks GitHub anything, and
                // nobody was told that agents can read files. No agent works on
                // plan documents. Nobody has changed a comment.
                let added = match table.as_str() {
                    "agent" | "review_comment" | "review_send" => "|Integer(0)".to_owned(),
                    "project" => {
                        format!("|Integer(1)|Integer(1)|Integer(0)|Text({:?})", b"not_told")
                    }
                    _ => String::new(),
                };
                let same = |new: &&String| {
                    let rest = new.strip_prefix(row.as_str());
                    rest.is_some_and(|rest| rest.replace("|Null", "") == added)
                };
                assert!(now.iter().any(|new| same(&new)), "{table}: {row}");
            }
        }
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        let world = seed_chat(&store, world);
        let world = seed_tasks(&store, world);
        let world = seed_viewed(&store, world);
        let world = seed_plans(&store, world);
        let world = seed_layout(&store, world);
        let world = seed_inbox(&store, world);
        let world = seed_unsent(&store, world);
        let world = seed_decisions(&store, world);
        let world = seed_documents(&store, world);
        let world = seed_plan_use(&store, world);
        let world = seed_reading(&store, world);
        let world = seed_document_replies(&store, world);
        let world = seed_handed_documents(&store, world);
        seed_sent_plans(&store, world);
        let filled = projections(dir.path());
        assert!(filled != migrated);
        let empty: Vec<_> = filled.iter().filter(|(_, rows)| rows.is_empty()).collect();
        assert!(empty.is_empty(), "the history leaves out {empty:?}");
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled);
    }

    /// The store of the build before a migration, whatever number that has.
    fn store_before(dir: &std::path::Path, name: &str) -> crate::Store {
        let at = MIGRATIONS.iter().position(|it| it.name.ends_with(name));
        let before = &MIGRATIONS[..at.expect("there is such a migration")];
        crate::Store::open_at(dir, crate::StoreOptions::default(), before).expect("opens")
    }

    /// A task as builds stored it that knew of no plans.
    fn old_task(
        tx: &mut crate::WriteTx<'_>,
        number: i64,
        project: &Id,
        from: Option<(&Id, Option<&Id>)>,
    ) -> Id {
        let (id, version) = (Id::new(), Id::new());
        let title = tx.text(ContentKind("task"), format!("Old {number}"));
        let (session, thread) =
            from.map_or((None, None), |(session, thread)| (Some(session), thread));
        let row = RowChange::insert(
            "task",
            [("id", (&id).into())],
            [
                ("project_id", project.into()),
                ("number", number.into()),
                ("session_id", session.into()),
                ("thread_id", thread.into()),
                ("state", "open".into()),
                ("added_by", "user".into()),
                ("position", number.into()),
                ("current_revision", 1i64.into()),
                ("accepted_seq", Value::SEQ),
                ("created_seq", Value::SEQ),
                ("updated_seq", Value::SEQ),
            ],
        );
        let says = RowChange::insert(
            "task_version",
            [("id", (&version).into())],
            [
                ("task_id", (&id).into()),
                ("revision", 1i64.into()),
                ("title_content_id", (&title).into()),
                ("source_kind", "user".into()),
                ("created_seq", Value::SEQ),
            ],
        );
        let event = NewEvent::new(Actor::User, "task.added", "task", &id);
        tx.append(event.row(row).row(says)).expect("appends");
        id
    }

    /// A session was deleted, as builds stored that.
    fn purged(tx: &mut crate::WriteTx<'_>, session: &Id) {
        let row = RowChange::update(
            "session",
            [("id", session.into())],
            [("updated_seq", Value::SEQ)],
        );
        let event = NewEvent::new(Actor::User, "session.purged", "session", session);
        tx.append(event.row(row)).expect("appends");
    }

    /// Every task gets the plan of the session that it came up in, and keeps it
    /// when the tables are filled again from the log. So do the moves after that,
    /// also those to no plan.
    #[test]
    fn plan_session_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "plan_session");
        let world = seed_first(&store);
        let world = seed_chat(&store, world);
        let world = seed_tasks(&store, world);
        let (project, session) = (world.id("project").clone(), world.id("session").clone());
        let thread = world.id("thread").clone();
        let made = store.write(move |tx| {
            // One of each kind: from a session, from a thread, and by hand. The
            // first two are from before the text of the session was deleted.
            let gone = [
                old_task(tx, 21, &project, Some((&session, None))),
                old_task(tx, 22, &project, Some((&session, Some(&thread)))),
            ];
            purged(tx, &session);
            let kept = [
                old_task(tx, 23, &project, Some((&session, None))),
                old_task(tx, 24, &project, Some((&session, Some(&thread)))),
            ];
            let by_hand = old_task(tx, 25, &project, None);
            Ok::<_, StoreError>((gone, kept, by_hand))
        });
        let (gone, kept, by_hand) = made.expect("writes").value;
        store.close().expect("closes");
        let old = projections(dir.path());

        let store = crate::Store::open(dir.path()).expect("migrates");
        let migrated = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);
        // Nothing but the two new columns is different.
        for (table, rows) in &old {
            let now = &migrated[table];
            assert_eq!(rows.len(), now.len(), "{table}");
            for row in rows {
                let same = now.iter().any(|new| new.starts_with(row.as_str()));
                assert!(same, "{table}: {row}");
            }
        }
        let plan = |store: &crate::Store, task: &Id| {
            let plan = store.read(|r| {
                let sql = "SELECT plan_session_id, session_id FROM task WHERE id = ?1";
                r.query(sql, [task.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))
            });
            let plan: Vec<(Option<String>, Option<String>)> = plan.expect("reads");
            plan.into_iter().next().expect("a task")
        };
        let session = world.id("session").to_string();
        for task in &kept {
            assert_eq!(
                plan(&store, task),
                (Some(session.clone()), Some(session.clone()))
            );
        }
        // Where they came from is still known.
        for task in &gone {
            assert_eq!(plan(&store, task), (None, Some(session.clone())));
        }
        assert_eq!(plan(&store, &by_hand), (None, None));
        let old_ones = store.read(|r| {
            r.query("SELECT session_id FROM task_confirmation", [], |row| {
                row.get::<_, Option<String>>(0)
            })
        });
        assert_eq!(old_ones.expect("reads"), [None]);

        // The log tells of each like of any other event, with ids and no text.
        let events = store.read(|r| {
            r.query(
                "SELECT id, ts, actor, payload FROM events WHERE kind = 'task.moved'",
                [],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
        });
        let events = events.expect("reads");
        assert_eq!(events.len(), 2);
        for (id, ts, actor, payload) in events {
            assert!(Id::parse(&id).is_ok() && id.starts_with('0'), "{id}");
            assert!((now_ms() - ts).abs() < 24 * 60 * 60 * 1000, "{ts}");
            assert_eq!(actor, "system");
            assert!(!payload.contains("Old "), "{payload}");
        }

        // A task that was moved to no plan is in none, wherever it came from.
        let moved = kept[0].clone();
        let write = store.write(move |tx| {
            let set = [("plan_session_id", Value::NULL)];
            let row = RowChange::update("task", [("id", (&moved).into())], set);
            tx.append(NewEvent::new(Actor::User, "task.moved", "task", &moved).row(row))
        });
        write.expect("writes");
        let before = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == before);
        assert_eq!(plan(&store, &kept[0]), (None, Some(session.clone())));
        assert_eq!(plan(&store, &kept[1]).0, Some(session));
        store.close().expect("closes");

        // It is done once.
        let store = crate::Store::open(dir.path()).expect("opens");
        assert!(projections(dir.path()) == before);
        drop(store);
    }

    /// A shell as builds stored it that knew of no numbers. It starts later than
    /// the one before it: the app counted those of one millisecond by their ids,
    /// which are random then.
    fn old_shell(tx: &mut crate::WriteTx<'_>, project: Option<&Id>) -> Id {
        std::thread::sleep(std::time::Duration::from_millis(2));
        let id = Id::new();
        let cwd = tx.text(ContentKind::PATH, "/somewhere");
        let row = RowChange::insert(
            "terminal",
            [("id", (&id).into())],
            [
                ("project_id", project.into()),
                ("owner", "shell".into()),
                ("cwd_content_id", (&cwd).into()),
                ("state", "running".into()),
                ("created_seq", Value::SEQ),
            ],
        );
        let event = NewEvent::new(Actor::User, "terminal.started", "terminal", &id);
        tx.append(event.row(row)).expect("appends");
        id
    }

    fn numbers(store: &crate::Store) -> std::collections::BTreeMap<String, Option<i64>> {
        let found = store.read(|r| {
            r.query("SELECT id, number FROM terminal", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        });
        found.expect("reads").into_iter().collect()
    }

    /// A terminal that still has a tab keeps the number that the app has shown
    /// there. One that nobody sees any more, and that of a coding run, has none.
    #[test]
    fn number_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "terminal_number");
        let world = seed_first(&store);
        let (project, session) = (world.id("project").clone(), world.id("session").clone());
        let made = store.write(move |tx| {
            let [_, second, _, fourth] = [(); 4].map(|()| old_shell(tx, Some(&project)));
            let [_, of_nobody] = [(); 2].map(|()| old_shell(tx, None));
            for (place, shells) in [
                (LayoutPlace::Session(session), vec![&second, &fourth]),
                (LayoutPlace::Home, vec![&of_nobody]),
            ] {
                let programs = shells.into_iter().cloned().map(LayoutProgram::Terminal);
                tx.set_work_layout(&place, "{}", None, &programs.collect())?;
            }
            Ok::<_, StoreError>([(second, 2), (fourth, 4), (of_nobody, 2)])
        });
        let kept = made.expect("writes").value;
        store.close().expect("closes");
        let old = projections(dir.path());

        let store = crate::Store::open(dir.path()).expect("migrates");
        let migrated = projections(dir.path());
        let found = numbers(&store);
        assert_eq!(found.len(), 7, "with that of the coding run");
        for (id, number) in &kept {
            assert_eq!(found[id.as_str()], Some(*number));
        }
        assert_eq!(found.values().flatten().count(), kept.len());
        // It is in the log, and nothing but the new column is different.
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);
        assert_eq!(numbers(&store), found);
        for (table, rows) in &old {
            let now = &migrated[table];
            assert_eq!(rows.len(), now.len(), "{table}");
            for row in rows {
                let same = now.iter().any(|new| new.starts_with(row.as_str()));
                assert!(same, "{table}: {row}");
            }
        }
        let events = store.read(|r| {
            let sql = "SELECT id, actor, json_extract(payload, '$.data') FROM events
                       WHERE kind = 'terminal.numbered' ORDER BY seq";
            r.query(sql, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        });
        let events: Vec<(String, String, String)> = events.expect("reads");
        let data: Vec<_> = events.iter().map(|(_, _, data)| data.as_str()).collect();
        assert_eq!(
            data,
            [r#"{"number":2}"#, r#"{"number":4}"#, r#"{"number":2}"#]
        );
        for (id, actor, _) in &events {
            assert!(Id::parse(id).is_ok() && id.starts_with('0'), "{id}");
            assert_eq!(actor, "system");
        }

        // Whatever the code does, a number stays and is there once.
        let set = |id: &Id, number: i64| {
            let id = id.clone();
            store.write(move |tx| {
                let set = [("number", number.into())];
                let row = RowChange::update("terminal", [("id", (&id).into())], set);
                let event = NewEvent::new(Actor::System, "terminal.numbered", "terminal", &id);
                tx.append(event.row(row))
            })
        };
        let refused = |id: &Id, number: i64| {
            assert!(matches!(set(id, number), Err(StoreError::Constraint(_))));
        };
        let of_run = world.id("terminal");
        let without = found
            .iter()
            .find(|(id, number)| number.is_none() && id.as_str() != of_run.as_str());
        let without = Id::parse(without.expect("one without").0).expect("an id");
        refused(&kept[0].0, 3);
        refused(of_run, 9);
        refused(&without, 0);
        store.close().expect("closes");

        // It is done once.
        let store = crate::Store::open(dir.path()).expect("opens");
        assert!(projections(dir.path()) == migrated);
        drop(store);
    }

    /// No project asks GitHub anything because Goober was updated. What the user
    /// decides later is in the log.
    #[test]
    fn pr_status_switch_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "pr_status_switch");
        let project = seed_first(&store).id("project").clone();
        store.close().expect("closes");

        let store = crate::Store::open(dir.path()).expect("migrates");
        let on = |store: &crate::Store| {
            let found = store.read(|r| {
                r.query("SELECT id FROM project WHERE pr_status <> 0", [], |row| {
                    row.get::<_, String>(0)
                })
            });
            found.expect("reads")
        };
        assert_eq!(on(&store), [""; 0]);
        let migrated = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        let set = |value: i64| {
            let project = project.clone();
            store.write(move |tx| {
                let row = RowChange::update(
                    "project",
                    [("id", (&project).into())],
                    [("pr_status", value.into())],
                );
                let event =
                    NewEvent::new(Actor::User, "project.pr_status_set", "project", &project);
                tx.append(event.row(row))
            })
        };
        set(1).expect("turns it on");
        assert!(matches!(set(2), Err(StoreError::Constraint(_))));
        assert_eq!(on(&store), [project.as_str()]);
        let filled = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled && filled != migrated);
    }

    /// Nobody has told the user of a project from before that its agents can read
    /// its files, so none of them does. What the user says later is in the log.
    #[test]
    fn agent_reading_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "agent_reading");
        let world = seed_chat(&store, seed_first(&store));
        let world = seed_tasks(&store, world);
        let world = seed_decisions(&store, world);
        store.close().expect("closes");

        let store = crate::Store::open(dir.path()).expect("migrates");
        let read = |sql: &str| {
            let found = store.read(|r| r.query(sql, [], |row| row.get::<_, String>(0)));
            found.expect("reads")
        };
        let answers = "SELECT DISTINCT agent_reading FROM project";
        assert_eq!(read(answers), ["not_told"]);
        let marked = "SELECT id FROM task WHERE after_reading <> 0
             UNION ALL SELECT id FROM decision WHERE after_reading <> 0";
        assert_eq!(read(marked), [""; 0]);
        let migrated = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        let project = world.id("project").clone();
        let set = |value: &'static str| {
            let project = project.clone();
            store.write(move |tx| {
                let row = RowChange::update(
                    "project",
                    [("id", (&project).into())],
                    [("agent_reading", value.into())],
                );
                let kind = "project.agent_reading_set";
                tx.append(NewEvent::new(Actor::User, kind, "project", &project).row(row))
            })
        };
        set("off").expect("says no");
        assert!(matches!(set("always"), Err(StoreError::Constraint(_))));
        seed_reading(&store, world);
        assert_eq!(read(answers), ["on", "not_told"]);
        assert_eq!(read(marked).len(), 2);
        let filled = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled && filled != migrated);
    }

    /// A database that has everything but documents is as it was, and can have
    /// them. Who wrote which line comes out of the log again.
    #[test]
    fn plan_document_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "plan_document");
        let world = seed_first(&store);
        let world = seed_chat(&store, world);
        let world = seed_tasks(&store, world);
        let world = seed_plans(&store, world);
        let world = seed_decisions(&store, world);
        store.close().expect("closes");
        let before = projections(dir.path());

        // Not further: what came later gives other tables a column more.
        let store = store_before(dir.path(), "plan_basis");
        let mut migrated = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);
        migrated.retain(|table, rows| {
            let new = !before.contains_key(table);
            assert!(!new || rows.is_empty(), "{table}");
            !new
        });
        assert!(migrated == before);

        seed_documents(&store, world);
        let filled = projections(dir.path());
        assert_eq!(filled["plan_document"].len(), 1);
        assert_eq!(filled["plan_document_version"].len(), 3);
        assert_eq!(filled["plan_document_run"].len(), 5);
        assert_eq!(filled["plan_document_proposal"].len(), 2);
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled);
    }

    /// No agent works on plan documents before the user has said so, and no reply
    /// from before has read one. What is different later is in the log.
    #[test]
    fn documents_in_replies_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "documents_in_replies");
        let world = seed_chat(&store, seed_first(&store));
        let world = seed_documents(&store, world);
        store.close().expect("closes");

        let store = crate::Store::open(dir.path()).expect("migrates");
        let read = |sql: &str| {
            let found = store.read(|r| r.query(sql, [], |row| row.get::<_, i64>(0)));
            found.expect("reads")
        };
        let on = "SELECT DISTINCT plan_documents FROM agent ORDER BY 1";
        assert_eq!(read(on), [0]);
        assert_eq!(read("SELECT count(*) FROM message_read_document"), [0]);
        let migrated = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        seed_document_replies(&store, world);
        assert_eq!(read(on), [0, 1]);
        assert_eq!(read("SELECT count(*) FROM message_read_document"), [1]);
        let filled = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled && filled != migrated);
    }

    /// No run from before was given a plan document, and nobody knows in which order
    /// its decisions stood. What is different later is in the log.
    #[test]
    fn kickoff_document_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "kickoff_document");
        let world = seed_chat(&store, seed_first(&store));
        let world = seed_tasks(&store, world);
        let world = seed_plans(&store, world);
        let world = seed_decisions(&store, world);
        let world = seed_documents(&store, world);
        store.close().expect("closes");

        let store = crate::Store::open(dir.path()).expect("migrates");
        let read = |sql: &str| {
            let found = store.read(|r| r.query(sql, [], |row| row.get::<_, Option<i64>>(0)));
            found.expect("reads")
        };
        let given = "SELECT document_version FROM task_kickoff ORDER BY 1";
        let places = "SELECT place FROM decision_asked ORDER BY 1";
        assert_eq!((read(given), read(places)), (vec![None], vec![None]));
        let migrated = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        seed_handed_documents(&store, world);
        assert_eq!(read(given), [None, Some(2)]);
        assert_eq!(read(places), [None, Some(1)]);
        let filled = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled && filled != migrated);
    }

    /// Four tables are made again, and everything in them is as it was. Whatever a run
    /// was given before this, it was started with.
    #[test]
    fn handoff_send_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "handoff_send");
        let world = seed_chat(&store, seed_first(&store));
        let world = seed_tasks(&store, world);
        let world = seed_plans(&store, world);
        let world = seed_decisions(&store, world);
        let world = seed_documents(&store, world);
        let world = seed_handed_documents(&store, world);
        store.close().expect("closes");
        let old = projections(dir.path());

        let store = crate::Store::open(dir.path()).expect("migrates");
        let migrated = projections(dir.path());
        for (table, rows) in &old {
            let more = match table.as_str() {
                "review_send" => "|Null|Null",
                "task_kickoff" | "task_asked" | "decision_asked" => "|Null",
                _ => "",
            };
            assert!(!rows.is_empty() || more.is_empty(), "{table} is empty");
            let rows: Vec<_> = rows.iter().map(|row| format!("{row}{more}")).collect();
            assert_eq!(rows, migrated[table], "{table}");
        }
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        seed_sent_plans(&store, world);
        let filled = projections(dir.path());
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled && filled != migrated);
    }

    /// What the schema has that belongs to `decision_option` or names it, but for
    /// the table itself.
    fn around_the_answers(dir: &std::path::Path) -> Vec<(String, String, Option<String>)> {
        let db = crate::history::raw(dir);
        let mut all = db
            .prepare(
                "SELECT type, name, sql FROM sqlite_schema
                 WHERE name <> 'decision_option'
                   AND (tbl_name = 'decision_option' OR sql LIKE '%decision_option%')
                 ORDER BY type, name",
            )
            .expect("prepares");
        let rows = all.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)));
        rows.expect("runs")
            .collect::<rusqlite::Result<_>>()
            .expect("reads")
    }

    /// The table of the answers is made again with one more place. Every decision
    /// is as it was, in whatever state, and what was deleted stays that.
    #[test]
    fn own_answer_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "own_answer");
        let world = seed_first(&store);
        let world = seed_chat(&store, world);
        let world = seed_tasks(&store, world);
        let world = seed_plans(&store, world);
        let world = seed_decisions(&store, world);
        let world = seed_every_decision(&store, world);
        store.close().expect("closes");
        let before = projections(dir.path());
        let around = around_the_answers(dir.path());
        assert_eq!(before["decision"].len(), 6);
        assert_eq!(before["decision_option"].len(), 14);
        for table in ["decision_told", "decision_asked", "decision_block"] {
            assert_eq!(before[table].len(), 1, "{table}");
        }
        let names: Vec<_> = around.iter().map(|it| it.1.as_str()).collect();
        assert_eq!(
            names,
            [
                "decision_option_message",
                "sqlite_autoindex_decision_option_1",
                "sqlite_autoindex_decision_option_2",
                "decision",
                "decision_asked",
                "decision_told",
                "decision_version",
                "decision_option_in_order",
                "decision_option_is_fixed",
            ]
        );

        // Not further: what came later gives these tables a column more.
        let store = store_before(dir.path(), "plan_document");
        assert_eq!(store.opened().from_version, 14);
        let check = |store: &crate::Store, after: &str| {
            // Later migrations add tables, and leave these alone.
            let mut now = projections(dir.path());
            now.retain(|table, _| before.contains_key(table));
            assert!(now == before, "{after}");
            assert_eq!(around_the_answers(dir.path()), around, "{after}");
            let db = crate::history::raw(dir.path());
            let broken = db
                .query_row("PRAGMA foreign_key_check", [], |row| {
                    row.get::<_, String>(0)
                })
                .optional();
            assert_eq!(broken.expect("runs"), None, "{after}");
            // No row brings back a text that was deleted, and the others have
            // theirs.
            let texts = store.read(|r| {
                r.query(
                    "SELECT c.body FROM decision_option AS o
                       LEFT JOIN content AS c ON c.id = o.text_content_id
                     ORDER BY o.decision_id, o.revision, o.position",
                    [],
                    |row| row.get::<_, Option<String>>(0),
                )
            });
            let texts = texts.expect("reads");
            assert_eq!(texts.len(), 14, "{after}");
            assert_eq!(texts.iter().filter(|it| it.is_none()).count(), 2, "{after}");
        };
        check(&store, "the migration");
        store.rebuild_projections().expect("rebuilds");
        check(&store, "a rebuild");
        store.close().expect("closes");
        let deleted = crate::history::testing::Canary::any_of(
            [
                "purged question",
                "purged reason",
                "purged first answer",
                "purged second answer",
            ]
            .map(|name| world.canary(name)),
        );
        // Neither the backup that was made before it.
        assert_eq!(deleted.files(dir.path()), []);

        // There is a fifth place now, and no sixth.
        let store = crate::Store::open(dir.path()).expect("opens");
        let id = world.id("open decision").clone();
        let add = |at: i64| {
            let id = id.clone();
            store.write(move |tx| {
                let text = tx.text(ContentKind("decision"), format!("Answer {at}"));
                let row = RowChange::insert(
                    "decision_option",
                    [("id", (&Id::new()).into())],
                    [
                        ("decision_id", (&id).into()),
                        ("revision", 1i64.into()),
                        ("position", at.into()),
                        ("text_content_id", (&text).into()),
                        ("written_by", "user".into()),
                        ("created_seq", Value::SEQ),
                    ],
                );
                let event = NewEvent::new(Actor::User, "test.added", "decision", &id);
                tx.append(event.row(row))
            })
        };
        assert!(matches!(add(4), Err(StoreError::Constraint(_))));
        for at in 3..=5 {
            add(at).expect("there is room");
        }
        assert!(matches!(add(6), Err(StoreError::Constraint(_))));
        let filled = projections(dir.path());
        assert_eq!(filled["decision_option"].len(), 17);
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled);
    }

    /// What the ledger has stays as it is, and its indexes with it. After that a
    /// request can be paid by a plan.
    #[test]
    fn plan_basis_migration() {
        let dir = data_dir();
        let store = store_before(dir.path(), "plan_basis");
        let world = seed_first(&store);
        let world = seed_chat(&store, world);
        let agent = world.id("sage").clone();
        // One that has no amount, as a build from before this wrote it.
        let unknown = store.write(move |tx| {
            let id = Id::new();
            let row = RowChange::insert(
                "usage_event",
                [("id", (&id).into())],
                [
                    ("ts", Value::NOW),
                    ("source", "chat".into()),
                    ("kind", "response".into()),
                    ("agent_id", (&agent).into()),
                    ("cost_basis", "unknown".into()),
                    ("seq", Value::SEQ),
                ],
            );
            tx.append(NewEvent::new(Actor::System, "test.added", "usage_event", &id).row(row))
        });
        unknown.expect("adds it");
        store.close().expect("closes");
        let before = projections(dir.path());
        assert_eq!(before["usage_event"].len(), 2);
        let indexes = || {
            let db = crate::history::raw(dir.path());
            let mut all = db
                .prepare(
                    "SELECT name, sql FROM sqlite_schema
                     WHERE type = 'index' AND tbl_name = 'usage_event' ORDER BY name",
                )
                .expect("prepares");
            let rows = all.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            });
            rows.expect("runs")
                .collect::<rusqlite::Result<Vec<_>>>()
                .expect("reads")
        };
        let indexed = indexes();
        assert_eq!(indexed.len(), 7);

        let store = crate::Store::open(dir.path()).expect("migrates");
        let migrated = projections(dir.path());
        assert!(migrated["usage_event"] == before["usage_event"]);
        assert_eq!(indexes(), indexed);
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == migrated);

        seed_plan_use(&store, world);
        let filled = projections(dir.path());
        assert_eq!(filled["usage_event"].len(), 3);
        store.rebuild_projections().expect("rebuilds");
        assert!(projections(dir.path()) == filled);
    }

    #[test]
    fn migrate_an_empty_database() {
        let dir = data_dir();
        let files = Files::open(dir.path()).expect("opens");
        let (db, from) = open(&files, MIGRATIONS).expect("migrates");
        assert_eq!(from, 0);
        assert_eq!(version(&db).expect("reads"), latest(MIGRATIONS));
        assert!(!files.backup().exists(), "nothing to back up");
        drop(db);

        let (_, from) = open(&files, MIGRATIONS).expect("opens again");
        assert_eq!(from, latest(MIGRATIONS), "nothing left to do");
    }

    #[test]
    fn migrate_an_older_database_after_one_backup() {
        let dir = data_dir();
        let files = Files::open(dir.path()).expect("opens");
        drop(open(&files, &[FIRST]).expect("creates version 1"));

        let third = Migration {
            version: 3,
            name: "0003_rebuild",
            sql: "-- goober: rebuild projections\nALTER TABLE agent ADD COLUMN note INTEGER",
        };
        let (db, from) = open(&files, &[FIRST, SECOND, third]).expect("migrates");
        assert_eq!(from, 1);
        assert_eq!(version(&db).expect("reads"), 3);
        assert!(columns(&db).contains(&"pinned".to_owned()));

        let copy = Connection::open(files.backup()).expect("opens");
        assert_eq!(version(&copy).expect("reads"), 1, "from before the first");
        assert!(!columns(&copy).contains(&"pinned".to_owned()));
        let copies = std::fs::read_dir(dir.path())
            .expect("lists")
            .filter(|entry| {
                let name = entry.as_ref().expect("an entry").file_name();
                name.to_string_lossy().contains("bak")
            })
            .count();
        assert_eq!(copies, 1);
    }

    /// The documented way to change a constraint: recreate the tables and let
    /// the log fill them, in the migration's own transaction.
    #[test]
    fn migrate_recreates_tables_from_the_log() {
        let dir = data_dir();
        let store = first_store(dir.path());
        seed_first(&store);
        store.close().expect("closes");
        let before = projections(dir.path());

        let changes = [
            (
                "workspace",
                "'trashed', 'forgotten'",
                "'trashed', 'forgotten', 'paused'",
            ),
            (
                "thread",
                "'discarded', 'handed_off'",
                "'discarded', 'handed_off', 'paused'",
            ),
            (
                "message",
                "'complete', 'interrupted'",
                "'complete', 'interrupted', 'paused'",
            ),
        ];
        let mut sql = format!("{REBUILD}\n");
        let db = Connection::open(dir.path().join("goober.db")).expect("opens");
        for (table, old, new) in changes {
            let parts: Vec<String> = db
                .prepare(
                    "SELECT sql FROM sqlite_schema WHERE tbl_name = ?1 AND sql IS NOT NULL
                     ORDER BY type <> 'table', type, name",
                )
                .and_then(|mut parts| parts.query_map([table], |row| row.get(0))?.collect())
                .expect("reads");
            assert!(parts.len() > 2 && parts[0].contains(old), "{table}");
            sql.push_str(
                &format!("DROP TABLE {table};\n{};\n", parts.join(";\n")).replace(old, new),
            );
        }
        drop(db);
        let recreate = Migration {
            version: 2,
            name: "0002_recreate",
            sql: sql.leak(),
        };

        let files = Files::open(dir.path()).expect("opens");
        let (db, from) = open(&files, &[FIRST, recreate]).expect("migrates");
        assert_eq!(from, 1);
        let after = projections(dir.path());
        for (table, rows) in &before {
            assert_eq!(rows, &after[table], "{table}");
        }
        assert_eq!(before.len(), after.len());
        // The new constraint holds, and so do the triggers that came back.
        for (table, column) in [
            ("workspace", "state"),
            ("thread", "status"),
            ("message", "state"),
        ] {
            let set = |value: &str| {
                let id = format!("(SELECT min(id) FROM {table})");
                let place = if table == "message" {
                    ", placed_seq = coalesce(placed_seq, 900)"
                } else {
                    ""
                };
                let sql = format!("UPDATE {table} SET {column} = '{value}'{place} WHERE id = {id}");
                db.execute(&sql, [])
            };
            assert_eq!(set("paused").expect("is allowed now"), 1, "{table}");
            assert!(set("other").is_err(), "{table}");
            let moved = db.execute(&format!("UPDATE {table} SET id = 'x'"), []);
            assert!(moved.is_err(), "{table}");
        }
    }

    const MASK: &str = "GOOBER_TEST_MASK";

    /// The store names the mode of every file itself, also of those that SQLite
    /// makes: the log, its index and the copy from before a migration.
    #[test]
    fn migrate_and_purge_in_private_under_any_mask() {
        for mask in ["000", "022"] {
            // In a process of its own, because the mask is the whole process's.
            let done = std::process::Command::new("/bin/sh")
                .args(["-c", "umask \"$0\"; exec \"$@\"", mask])
                .arg(std::env::current_exe().expect("this binary"))
                .args(["--exact", "migrate::tests::migrate_under_a_mask"])
                .args(["--ignored", "--nocapture"])
                .env(MASK, mask)
                .output()
                .expect("runs");
            let said =
                String::from_utf8_lossy(&done.stdout) + String::from_utf8_lossy(&done.stderr);
            assert!(done.status.success(), "{mask}: {said}");
            assert!(said.contains("1 passed"), "{mask}: {said}");
        }
    }

    /// Not a test by itself. The one above runs it.
    #[test]
    #[ignore = "started by another test"]
    fn migrate_under_a_mask() {
        let Ok(mask) = std::env::var(MASK) else {
            return;
        };
        let mode = |path: &std::path::Path| {
            use std::os::unix::fs::PermissionsExt;
            let data = std::fs::metadata(path).expect("exists");
            data.permissions().mode() & 0o777
        };
        let outside = data_dir();
        let probe = outside.path().join("probe");
        std::fs::write(&probe, "").expect("writes");
        let mask = u32::from_str_radix(&mask, 8).expect("a mask");
        assert_eq!(mode(&probe), 0o666 & !mask, "the mask is in force");

        const COPY: [&str; 3] = [
            "goober.db.bak.tmp",
            "goober.db.bak",
            "goober.db.bak.tmp-journal",
        ];
        const DATABASE: [&str; 4] = [
            "goober.db",
            "goober.db-wal",
            "goober.db-shm",
            "goober.db-journal",
        ];
        let dir = outside.path().join("data");
        let watch = Watch::start(&dir, &[&COPY, &DATABASE]);
        let store = crate::Store::open(&dir).expect("opens");
        let world = seed_first(&store);
        // A copy for the purge to find, and then one that a migration takes.
        let files = Files::open(&dir).expect("opens");
        let copy_to_purge = open_writer(&files.database(), &Guard::default()).expect("opens");
        files.back_up(&copy_to_purge).expect("copies");
        drop(copy_to_purge);
        let outcome = store.purge(crate::Actor::User, &world.contents(&["message"]));
        assert_eq!(outcome.expect("purges"), crate::PurgeOutcome::Finished);
        assert!(!files.backup().exists());
        store.close().expect("closes");
        let next = Migration {
            version: latest(MIGRATIONS) + 1,
            ..SECOND
        };
        let all = MIGRATIONS.iter().map(|it| Migration { ..*it });
        let all: Vec<Migration> = all.chain([next]).collect();
        drop(open(&files, &all).expect("migrates"));
        assert!(files.backup().exists());

        let seen = watch.assert_private();
        // It was quick enough to see what is there only for a moment.
        for name in ["", COPY[0], COPY[1], DATABASE[0], DATABASE[1], DATABASE[2]] {
            assert!(seen.contains_key(name), "{name:?} is not in {seen:?}");
        }
    }

    #[test]
    fn migrate_failure_changes_nothing() {
        let dir = data_dir();
        let files = Files::open(dir.path()).expect("opens");
        drop(open(&files, &[FIRST]).expect("creates version 1"));
        let broken = Migration {
            version: 3,
            name: "0003_broken",
            sql: "CREATE TABLE extra (x); SELECT * FROM missing;",
        };
        let failed = open(&files, &[FIRST, SECOND, broken]).map(|_| ());
        assert!(matches!(
            failed,
            Err(StoreError::Migration { version: 3, .. })
        ));
        let (db, from) = open(&files, &[FIRST]).expect("still opens");
        assert_eq!(from, 1, "the second was undone with the third");
        assert!(!columns(&db).contains(&"pinned".to_owned()));
    }

    #[test]
    fn migrate_refuses_a_newer_database_and_leaves_it_alone() {
        for crashed in [false, true] {
            let dir = data_dir();
            let files = Files::open(dir.path()).expect("opens");
            let (db, _) = open(&files, &[FIRST, SECOND]).expect("creates version 2");
            if crashed {
                // Keeps the log, with the version only in it.
                std::mem::forget(db);
            } else {
                drop(db);
            }
            let names = || {
                let mut names: Vec<_> = std::fs::read_dir(dir.path())
                    .expect("lists")
                    .map(|entry| entry.expect("an entry").file_name())
                    .collect();
                names.sort();
                names
            };
            let before = (names(), read_raw(&files.database()), read_raw(&files.wal()));
            assert_eq!(files.was_left_open(), crashed);

            let refused = open(&files, &[FIRST]).map(|_| ());
            assert!(matches!(
                refused,
                Err(StoreError::NewerDatabase {
                    found: 2,
                    supported: 1
                })
            ));
            let after = (names(), read_raw(&files.database()), read_raw(&files.wal()));
            assert!(before == after, "a file changed (crashed: {crashed})");
        }
    }

    #[test]
    fn migrate_refuses_a_database_that_is_not_ours() {
        let dir = data_dir();
        let files = Files::open(dir.path()).expect("opens");
        Connection::open(files.database())
            .and_then(|db| db.execute_batch("CREATE TABLE notes (x)"))
            .expect("creates");
        assert!(matches!(
            open(&files, MIGRATIONS).map(|_| ()),
            Err(StoreError::NotGoober)
        ));

        std::fs::write(files.database(), "not a database at all, only some text").expect("writes");
        assert!(matches!(
            open(&files, MIGRATIONS).map(|_| ()),
            Err(StoreError::Corrupt)
        ));
    }
}
