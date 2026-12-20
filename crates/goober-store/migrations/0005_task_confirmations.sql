-- What the user confirmed for a build, and what each build was started with.

-- The user has seen these tasks in these versions and in this order, and said
-- yes. 'confirmed' can start one build, 'used' has started it, or is about to,
-- and 'void' never will. None is 'confirmed' when the engine starts.
CREATE TABLE task_confirmation (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES project (id),
  state TEXT NOT NULL CHECK (state IN ('confirmed', 'used', 'void')),
  void_code TEXT CHECK (void_code <> '' AND void_code NOT GLOB '*[^a-z_]*'),
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  CHECK ((state = 'void') = (void_code IS NOT NULL))
) STRICT;
CREATE INDEX task_confirmation_project ON task_confirmation (project_id, created_seq);

-- What it says is the version, and a version never changes.
CREATE TABLE task_confirmation_item (
  confirmation_id TEXT NOT NULL REFERENCES task_confirmation (id),
  task_id TEXT NOT NULL REFERENCES task (id),
  revision INTEGER NOT NULL,
  -- From 1 on, in the order in which they were shown.
  place INTEGER NOT NULL CHECK (place > 0),
  PRIMARY KEY (confirmation_id, task_id),
  UNIQUE (confirmation_id, place),
  FOREIGN KEY (task_id, revision) REFERENCES task_version (task_id, revision)
) STRICT;

-- Which of them come after which.
CREATE TABLE task_confirmation_after (
  confirmation_id TEXT NOT NULL,
  task_id TEXT NOT NULL,
  after_task_id TEXT NOT NULL,
  PRIMARY KEY (confirmation_id, task_id, after_task_id),
  FOREIGN KEY (confirmation_id, task_id)
    REFERENCES task_confirmation_item (confirmation_id, task_id),
  FOREIGN KEY (confirmation_id, after_task_id)
    REFERENCES task_confirmation_item (confirmation_id, task_id)
) STRICT;

-- "Not this time", for this build only.
CREATE TABLE task_confirmation_left_out (
  confirmation_id TEXT NOT NULL REFERENCES task_confirmation (id),
  task_id TEXT NOT NULL REFERENCES task (id),
  revision INTEGER NOT NULL,
  PRIMARY KEY (confirmation_id, task_id),
  FOREIGN KEY (task_id, revision) REFERENCES task_version (task_id, revision)
) STRICT;

-- How a run was started: with a confirmation, or without a task list because
-- the user wanted that.
CREATE TABLE task_kickoff (
  coding_run_id TEXT PRIMARY KEY NOT NULL REFERENCES coding_run (id),
  confirmation_id TEXT UNIQUE REFERENCES task_confirmation (id),
  skipped INTEGER NOT NULL CHECK (skipped IN (0, 1)),
  -- Which fixed lines stand around the texts.
  template INTEGER NOT NULL CHECK (template > 0),
  -- Each `@` was written out, because the tool may take it for a file to read.
  mentions_written_out INTEGER NOT NULL CHECK (mentions_written_out IN (0, 1)),
  -- How many decisions the text had beside the tasks.
  decisions INTEGER NOT NULL DEFAULT 0 CHECK (decisions >= 0),
  -- When the program had really started. NULL when nobody knows that it did.
  started_seq INTEGER,
  created_seq INTEGER NOT NULL,
  CHECK ((confirmation_id IS NULL) = (skipped = 1))
) STRICT;

ALTER TABLE task_asked ADD COLUMN confirmation_id TEXT REFERENCES task_confirmation (id);

CREATE TRIGGER task_confirmation_ends_once BEFORE UPDATE ON task_confirmation
WHEN OLD.id IS NOT NEW.id OR OLD.project_id IS NOT NEW.project_id
  OR OLD.created_seq IS NOT NEW.created_seq
  OR OLD.state = 'void' OR NEW.state = 'confirmed' OR OLD.state = NEW.state
BEGIN SELECT RAISE(ABORT, 'a confirmation is used once'); END;
CREATE TRIGGER task_confirmation_item_in_its_project BEFORE INSERT ON task_confirmation_item
WHEN NOT EXISTS (SELECT 1 FROM task_confirmation AS c JOIN task AS t
  ON t.project_id = c.project_id WHERE c.id = NEW.confirmation_id AND t.id = NEW.task_id)
BEGIN SELECT RAISE(ABORT, 'a confirmation has tasks of its project'); END;
CREATE TRIGGER task_confirmation_left_out_in_its_project
BEFORE INSERT ON task_confirmation_left_out
WHEN NOT EXISTS (SELECT 1 FROM task_confirmation AS c JOIN task AS t
    ON t.project_id = c.project_id WHERE c.id = NEW.confirmation_id AND t.id = NEW.task_id)
  OR EXISTS (SELECT 1 FROM task_confirmation_item
    WHERE confirmation_id = NEW.confirmation_id AND task_id = NEW.task_id)
BEGIN SELECT RAISE(ABORT, 'a confirmation leaves out other tasks of its project'); END;
CREATE TRIGGER task_confirmation_item_is_fixed BEFORE UPDATE ON task_confirmation_item
BEGIN SELECT RAISE(ABORT, 'what was confirmed never changes'); END;
CREATE TRIGGER task_confirmation_after_is_fixed BEFORE UPDATE ON task_confirmation_after
BEGIN SELECT RAISE(ABORT, 'what was confirmed never changes'); END;
CREATE TRIGGER task_confirmation_left_out_is_fixed BEFORE UPDATE ON task_confirmation_left_out
BEGIN SELECT RAISE(ABORT, 'what was confirmed never changes'); END;

CREATE TRIGGER task_kickoff_uses_a_confirmation BEFORE INSERT ON task_kickoff
WHEN NEW.confirmation_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM task_confirmation AS c JOIN coding_run AS r ON r.project_id = c.project_id
  WHERE c.id = NEW.confirmation_id AND r.id = NEW.coding_run_id AND c.state = 'used')
BEGIN SELECT RAISE(ABORT, 'a run starts with a confirmation of its project'); END;
CREATE TRIGGER task_kickoff_is_fixed BEFORE UPDATE ON task_kickoff
WHEN OLD.started_seq IS NOT NULL
  OR OLD.coding_run_id IS NOT NEW.coding_run_id
  OR OLD.confirmation_id IS NOT NEW.confirmation_id
  OR OLD.skipped IS NOT NEW.skipped
  OR OLD.template IS NOT NEW.template
  OR OLD.mentions_written_out IS NOT NEW.mentions_written_out
  OR OLD.decisions IS NOT NEW.decisions
  OR OLD.created_seq IS NOT NEW.created_seq
BEGIN SELECT RAISE(ABORT, 'a run is started once'); END;
