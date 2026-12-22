-- What a terminal is called, the files that are open in tabs, and how the tabs
-- of a session are arranged.
--
-- The name and the paths are text, so they are content, and events tell of them.
-- The arrangement holds ids, kinds, sizes and switches, and no text at all.
-- Moving a tab is not worth an event that stays for ever, so no event tells of
-- it: the last two tables are no projections, a rebuild leaves them alone, and
-- src/work_layout.rs writes them.

-- NULL for a terminal that nobody has given a name.
ALTER TABLE terminal ADD COLUMN name_content_id TEXT;

-- A file that was opened in a session. A tab holds the id of the path, so that
-- a purge of the path is a purge of all there is.
CREATE TABLE work_layout_file (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES session (id),
  -- Of a workspace or a build worktree. The path starts at the top of it.
  folder_id TEXT NOT NULL,
  path_content_id TEXT NOT NULL UNIQUE,
  created_seq INTEGER NOT NULL
) STRICT;
CREATE INDEX work_layout_file_session ON work_layout_file (session_id, folder_id);

CREATE TABLE work_layout (
  -- A session. Or the session that a project does not have yet. Or the
  -- terminals that belong to no project.
  place_kind TEXT NOT NULL CHECK (place_kind IN ('session', 'new', 'home')),
  -- The id of the session or of the project. Empty for `home`.
  place_id TEXT NOT NULL,
  -- Another one after every change. Zero before the first.
  version INTEGER NOT NULL DEFAULT 0,
  -- JSON. NULL before the first change.
  layout TEXT CHECK (json_valid(layout)),
  drawer TEXT CHECK (json_valid(drawer)),
  -- Counts up over all places each time one is shown. NULL for never.
  shown INTEGER,
  PRIMARY KEY (place_kind, place_id),
  CHECK ((place_kind = 'home') = (place_id = '')),
  CHECK ((version = 0) = (layout IS NULL)),
  CHECK (drawer IS NULL OR place_kind = 'session')
) STRICT;

-- Which place a program has its tab in. The key is what makes that one place.
CREATE TABLE work_layout_ref (
  kind TEXT NOT NULL CHECK (kind IN ('terminal', 'coding_run')),
  ref TEXT NOT NULL,
  place_kind TEXT NOT NULL,
  place_id TEXT NOT NULL,
  PRIMARY KEY (kind, ref),
  FOREIGN KEY (place_kind, place_id) REFERENCES work_layout ON DELETE CASCADE
) STRICT;
CREATE INDEX work_layout_ref_place ON work_layout_ref (place_kind, place_id);

-- The code that writes a layout takes no text. This is for the day on which some
-- other code does. A new kind of tab, side or part of the drawer has to be
-- added here, by a migration.
CREATE TRIGGER work_layout_starts_without_text BEFORE INSERT ON work_layout
BEGIN
  SELECT RAISE(ABORT, 'a layout holds ids and no text') WHERE EXISTS (
    SELECT 1 FROM (
      SELECT type, atom FROM json_tree(NEW.layout)
      UNION ALL SELECT type, atom FROM json_tree(NEW.drawer))
    WHERE type = 'text'
      AND atom NOT IN ('row', 'column', 'session', 'thread', 'plan', 'coding_run', 'terminal',
        'file', 'diff', 'whole', 'files', 'changes', 'pull_request', 'since_base', 'uncommitted')
      AND (length(atom) <> 26 OR atom GLOB '*[^0-9A-Z]*'));
END;
CREATE TRIGGER work_layout_stays_without_text BEFORE UPDATE OF layout, drawer ON work_layout
BEGIN
  SELECT RAISE(ABORT, 'a layout holds ids and no text') WHERE EXISTS (
    SELECT 1 FROM (
      SELECT type, atom FROM json_tree(NEW.layout)
      UNION ALL SELECT type, atom FROM json_tree(NEW.drawer))
    WHERE type = 'text'
      AND atom NOT IN ('row', 'column', 'session', 'thread', 'plan', 'coding_run', 'terminal',
        'file', 'diff', 'whole', 'files', 'changes', 'pull_request', 'since_base', 'uncommitted')
      AND (length(atom) <> 26 OR atom GLOB '*[^0-9A-Z]*'));
END;

-- A program that a coding run started has no tab but that of the run.
CREATE TRIGGER work_layout_ref_is_the_run BEFORE INSERT ON work_layout_ref
WHEN NEW.kind = 'terminal'
BEGIN
  SELECT RAISE(ABORT, 'this terminal belongs to a coding run') WHERE EXISTS (
    SELECT 1 FROM terminal WHERE id = NEW.ref AND coding_run_id IS NOT NULL);
END;
