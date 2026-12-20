-- The list of tasks that a project keeps while people and agents plan.

-- Whether its agents are asked to suggest tasks.
ALTER TABLE project ADD COLUMN tasks_suggest INTEGER NOT NULL DEFAULT 1
  CHECK (tasks_suggest IN (0, 1));

-- Something to do, or a suggestion of it. What it says is in `task_version`.
--
-- 'suggested' waits for the user and is no task yet. 'open' is on the list.
-- 'asked' was given to a coding tool. 'done' is only what the user says is done.
-- 'dropped' is a task that the user took off the list, or a suggestion that was
-- skipped or has had its effect.
CREATE TABLE task (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES project (id),
  -- What people call it. Given once and to no other task of the project.
  number INTEGER NOT NULL CHECK (number > 0),
  -- Where it came up. NULL when the user added it outside of a conversation.
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  state TEXT NOT NULL
    CHECK (state IN ('suggested', 'open', 'asked', 'done', 'dropped')),
  added_by TEXT NOT NULL CHECK (added_by IN ('user', 'agent', 'draft')),
  -- Who suggested it. For a 'draft', the one that compared the list.
  agent_id TEXT REFERENCES agent (id),
  -- Its place in the list. Not the number, which stays the same.
  position INTEGER NOT NULL,
  current_revision INTEGER NOT NULL,
  suggestion_kind TEXT CHECK (suggestion_kind IN ('add', 'replace', 'drop')),
  -- The task that the suggestion is about, and the version of it that the agent
  -- was shown.
  replaces_task_id TEXT REFERENCES task (id),
  replaces_revision INTEGER,
  -- The number of a task that the agent wanted to change and could not.
  named_number INTEGER,
  -- When the user said yes. NULL for a suggestion that they never accepted.
  accepted_seq INTEGER,
  -- Set while the thread that an open task came from is let go.
  set_aside_seq INTEGER,
  done_seq INTEGER,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  UNIQUE (project_id, number),
  FOREIGN KEY (id, current_revision) REFERENCES task_version (task_id, revision)
    DEFERRABLE INITIALLY DEFERRED,
  CHECK (thread_id IS NULL OR session_id IS NOT NULL),
  CHECK ((added_by = 'user') = (agent_id IS NULL)),
  CHECK ((added_by = 'user') = (suggestion_kind IS NULL)),
  CHECK ((coalesce(suggestion_kind, 'add') = 'add') = (replaces_task_id IS NULL)),
  CHECK ((replaces_task_id IS NULL) = (replaces_revision IS NULL)),
  CHECK (replaces_task_id IS NOT id),
  -- Only who is shown the list can name a task in it.
  CHECK (added_by = 'draft' OR (replaces_task_id IS NULL AND named_number IS NULL)),
  -- A suggestion to change a task never becomes one itself.
  CHECK (replaces_task_id IS NULL OR state IN ('suggested', 'dropped')),
  CHECK (CASE state WHEN 'suggested' THEN accepted_seq IS NULL AND added_by <> 'user'
    WHEN 'dropped' THEN 1 ELSE accepted_seq IS NOT NULL END),
  CHECK (added_by <> 'user' OR accepted_seq IS NOT NULL),
  CHECK (set_aside_seq IS NULL OR state = 'open'),
  CHECK ((state = 'done') = (done_seq IS NOT NULL))
) STRICT;
CREATE INDEX task_list ON task (project_id, state, position);
CREATE INDEX task_thread ON task (thread_id);

-- What a task said at some time. Never changed: an edit is a new row. So what a
-- coding tool was asked can always be read again.
CREATE TABLE task_version (
  id TEXT PRIMARY KEY NOT NULL,
  task_id TEXT NOT NULL REFERENCES task (id),
  revision INTEGER NOT NULL CHECK (revision > 0),
  title_content_id TEXT NOT NULL,
  details_content_id TEXT,
  -- How to tell that it is done.
  acceptance_content_id TEXT,
  -- Who wrote this version: an agent in a message, an agent that compared the
  -- list with a conversation, or the user.
  source_kind TEXT NOT NULL CHECK (source_kind IN ('message', 'draft', 'user')),
  agent_id TEXT REFERENCES agent (id),
  source_message_id TEXT REFERENCES message (id),
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  created_seq INTEGER NOT NULL,
  UNIQUE (task_id, revision),
  CHECK ((source_kind = 'message') = (source_message_id IS NOT NULL)),
  CHECK ((source_kind = 'user') = (agent_id IS NULL)),
  CHECK (source_kind = 'user' OR session_id IS NOT NULL),
  CHECK (thread_id IS NULL OR session_id IS NOT NULL)
) STRICT;
CREATE INDEX task_version_message ON task_version (source_message_id);
CREATE INDEX task_version_session ON task_version (session_id);

-- Which tasks come after which. Both are in one project.
CREATE TABLE task_dep (
  task_id TEXT NOT NULL REFERENCES task (id),
  depends_on_task_id TEXT NOT NULL REFERENCES task (id),
  PRIMARY KEY (task_id, depends_on_task_id),
  CHECK (task_id <> depends_on_task_id)
) STRICT;

-- A message of an agent that had a list of suggestions at its end, and what
-- became of the lines of it.
CREATE TABLE task_block (
  message_id TEXT PRIMARY KEY NOT NULL REFERENCES message (id),
  suggested INTEGER NOT NULL,
  -- The project had the same already.
  repeated INTEGER NOT NULL,
  -- Not in the form that is read.
  skipped INTEGER NOT NULL,
  -- More than can be taken.
  over INTEGER NOT NULL,
  created_seq INTEGER NOT NULL
) STRICT;

-- What a coding run was asked to do.
CREATE TABLE task_asked (
  coding_run_id TEXT NOT NULL REFERENCES coding_run (id),
  task_id TEXT NOT NULL REFERENCES task (id),
  revision INTEGER NOT NULL,
  created_seq INTEGER NOT NULL,
  PRIMARY KEY (coding_run_id, task_id),
  FOREIGN KEY (task_id, revision) REFERENCES task_version (task_id, revision)
) STRICT;
CREATE INDEX task_asked_task ON task_asked (task_id);

CREATE TRIGGER task_belongs_to_its_project BEFORE INSERT ON task
BEGIN
  SELECT RAISE(ABORT, 'a task comes from a session of its project')
    WHERE NEW.session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
      WHERE id = NEW.session_id AND project_id = NEW.project_id);
  SELECT RAISE(ABORT, 'a task replaces one of its project')
    WHERE NEW.replaces_task_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM task
      WHERE id = NEW.replaces_task_id AND project_id = NEW.project_id);
END;
CREATE TRIGGER task_is_fixed
BEFORE UPDATE OF id, project_id, number, session_id, thread_id, added_by, agent_id,
  suggestion_kind, replaces_task_id, replaces_revision, named_number, created_seq ON task
WHEN OLD.id IS NOT NEW.id
  OR OLD.project_id IS NOT NEW.project_id
  OR OLD.number IS NOT NEW.number
  OR OLD.session_id IS NOT NEW.session_id
  OR OLD.thread_id IS NOT NEW.thread_id
  OR OLD.added_by IS NOT NEW.added_by
  OR OLD.agent_id IS NOT NEW.agent_id
  OR OLD.suggestion_kind IS NOT NEW.suggestion_kind
  OR OLD.replaces_task_id IS NOT NEW.replaces_task_id
  OR OLD.replaces_revision IS NOT NEW.replaces_revision
  OR OLD.named_number IS NOT NEW.named_number
  OR OLD.created_seq IS NOT NEW.created_seq
BEGIN SELECT RAISE(ABORT, 'where a task came from never changes'); END;
CREATE TRIGGER task_version_is_fixed BEFORE UPDATE ON task_version
BEGIN SELECT RAISE(ABORT, 'a version of a task is never changed'); END;
CREATE TRIGGER task_asked_is_fixed BEFORE UPDATE ON task_asked
BEGIN SELECT RAISE(ABORT, 'what a run was asked never changes'); END;
CREATE TRIGGER task_asked_in_one_project BEFORE INSERT ON task_asked
WHEN NOT EXISTS (SELECT 1 FROM coding_run AS r JOIN task AS t ON t.project_id = r.project_id
  WHERE r.id = NEW.coding_run_id AND t.id = NEW.task_id)
BEGIN SELECT RAISE(ABORT, 'a run is asked for tasks of its project'); END;

CREATE TRIGGER task_dep_is_fixed BEFORE UPDATE ON task_dep
BEGIN SELECT RAISE(ABORT, 'remove it and add another'); END;
CREATE TRIGGER task_dep_has_no_circle BEFORE INSERT ON task_dep
BEGIN
  SELECT RAISE(ABORT, 'tasks of two projects')
    WHERE NOT EXISTS (SELECT 1 FROM task AS a JOIN task AS b ON b.project_id = a.project_id
      WHERE a.id = NEW.task_id AND b.id = NEW.depends_on_task_id);
  SELECT RAISE(ABORT, 'tasks in a circle')
    WHERE EXISTS (
      WITH RECURSIVE before (id) AS (
        SELECT NEW.depends_on_task_id
        UNION
        SELECT d.depends_on_task_id FROM before JOIN task_dep AS d ON d.task_id = before.id)
      SELECT 1 FROM before WHERE id = NEW.task_id);
END;
