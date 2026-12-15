# Migrations

Each file is `NNNN_name.sql`, numbered without gaps. The build picks up every
file here, so adding a migration changes no code. All pending files run in one
transaction, after one backup.

The tables that the app reads are projections: every row comes from an event in
the log, and `rebuild_projections` can empty them and fill them again. An event
names the tables and columns it sets. That is what the rules below protect.

## Rules

1. **Never edit a file that has shipped.** Databases that already ran it will
   not run it again. Add a new file.
2. **Never rename or drop a projection table or column on its own.** Old events
   still name it, and the next rebuild stops at the first of them. Translate the
   old payloads in `src/projection.rs` in the same change, or leave the column
   in place and stop using it.
3. **Never fill a column with `UPDATE` alone.** The log does not have that
   value, so the next rebuild loses it. Append events that set it, or give the
   column a default that is right for every old row.
4. **A column that copies text needs a row in `content_copy`.** Without it a
   purge leaves the text in that column and still reports that it finished.
5. **Rebuild and compare after every migration.** Seed a database at the version
   before, migrate it, dump every projection, run `rebuild_projections`, and
   dump again. The two have to be equal. The tests in `src/migrate.rs` show how.

## Changing a constraint

SQLite cannot alter a `CHECK`, a `NOT NULL` or a key. For a projection this is
cheap: drop the table, create it again with its indexes and triggers, and make
this the first line of the file, so that the rows come back from the log:

```sql
-- goober: rebuild projections
```

`events` and `content` are not projections and cannot be filled again.
