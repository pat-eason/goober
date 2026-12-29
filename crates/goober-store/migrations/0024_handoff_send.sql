-- goober: rebuild projections
-- A plan can go to a coding tool that is open already. The run was not started with it
-- then, and it can be given more than one.

-- Such a text goes the way of the comments: it is stored first, waits until the run has
-- nothing to do, and can be taken back until then. New are `handoff` and the plan. All
-- else is as it was.
DROP TABLE review_send;
CREATE TABLE review_send (
  id TEXT PRIMARY KEY NOT NULL,
  source TEXT NOT NULL DEFAULT 'comments' CHECK (source IN ('comments', 'note', 'handoff')),
  target_kind TEXT NOT NULL CHECK (target_kind IN ('chat', 'coding')),
  sent_via TEXT NOT NULL CHECK (sent_via IN ('argv', 'chat', 'copied')),
  -- The conversation in Goober that it was sent to. Not whose plan it is.
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  run_id TEXT REFERENCES coding_run (id),
  state TEXT NOT NULL CHECK (state IN ('queued', 'sent', 'cancelled', 'returned_to_draft')),
  rendered_content_id TEXT NOT NULL,
  message_content_id TEXT,
  brief_content_id TEXT,
  created_seq INTEGER NOT NULL,
  sent_seq INTEGER,
  workspace_id TEXT REFERENCES workspace (id),
  build_worktree_id TEXT REFERENCES build_worktree (id),
  reason TEXT CHECK (reason IS NULL OR (length(reason) BETWEEN 1 AND 64
    AND reason NOT GLOB '*[^_a-z]*')),
  updated_seq INTEGER NOT NULL DEFAULT 0,
  -- Whose plan a handoff is of. It stays when the text was taken back, and then nothing
  -- else says it.
  plan_session_id TEXT REFERENCES session (id),
  plan_thread_id TEXT REFERENCES thread (id),
  CHECK (state <> 'sent' OR sent_seq IS NOT NULL),
  CHECK ((source = 'handoff') = (plan_session_id IS NOT NULL)),
  CHECK (source <> 'handoff' OR run_id IS NOT NULL),
  CHECK (plan_thread_id IS NULL OR plan_session_id IS NOT NULL)
) STRICT;
CREATE INDEX review_send_workspace ON review_send (workspace_id);
CREATE INDEX review_send_build_worktree ON review_send (build_worktree_id);
CREATE INDEX review_send_run ON review_send (run_id, state);
CREATE INDEX review_send_plan ON review_send (plan_session_id, created_seq)
  WHERE plan_session_id IS NOT NULL;

CREATE TRIGGER review_send_of_a_plan_of_its_project BEFORE INSERT ON review_send
WHEN NEW.source = 'handoff' AND NOT EXISTS (
  SELECT 1 FROM coding_run AS r JOIN session AS s ON s.project_id = r.project_id
  WHERE r.id = NEW.run_id AND s.id = NEW.plan_session_id
    AND (NEW.plan_thread_id IS NULL OR EXISTS (SELECT 1 FROM thread
      WHERE id = NEW.plan_thread_id AND session_id = s.id)))
BEGIN SELECT RAISE(ABORT, 'a plan goes to a run of its project'); END;
CREATE TRIGGER review_send_stays_of_its_plan
BEFORE UPDATE OF source, run_id, plan_session_id, plan_thread_id ON review_send
WHEN (OLD.source = 'handoff' OR NEW.source = 'handoff') AND (
  OLD.source IS NOT NEW.source
  OR OLD.run_id IS NOT NEW.run_id
  OR OLD.plan_session_id IS NOT NEW.plan_session_id
  OR OLD.plan_thread_id IS NOT NEW.plan_thread_id)
BEGIN SELECT RAISE(ABORT, 'a plan is sent to one run'); END;

-- What a run was given of a plan: when it was started, or with a send later on.
DROP TABLE task_kickoff;
CREATE TABLE task_kickoff (
  coding_run_id TEXT NOT NULL REFERENCES coding_run (id),
  confirmation_id TEXT UNIQUE REFERENCES task_confirmation (id),
  skipped INTEGER NOT NULL CHECK (skipped IN (0, 1)),
  -- Which fixed lines stand around the texts.
  template INTEGER NOT NULL CHECK (template > 0),
  -- Each `@` was written out, because the tool may take it for a file to read.
  mentions_written_out INTEGER NOT NULL CHECK (mentions_written_out IN (0, 1)),
  -- How many decisions the text had beside the tasks.
  decisions INTEGER NOT NULL DEFAULT 0 CHECK (decisions >= 0),
  -- When a program had really started with it. NULL when nobody knows that one did, and
  -- while it waits.
  started_seq INTEGER,
  created_seq INTEGER NOT NULL,
  -- The plan document that was its brief, and in which version. There is no copy of its
  -- text: whoever deletes the document has deleted it here as well.
  document_id TEXT REFERENCES plan_document (id),
  document_version INTEGER CHECK ((document_version IS NULL) = (document_id IS NULL)),
  -- NULL for what the run was started with.
  send_id TEXT UNIQUE REFERENCES review_send (id),
  CHECK ((confirmation_id IS NULL) = (skipped = 1))
) STRICT;
CREATE UNIQUE INDEX task_kickoff_start ON task_kickoff (coding_run_id) WHERE send_id IS NULL;
CREATE INDEX task_kickoff_run ON task_kickoff (coding_run_id, created_seq);
CREATE INDEX task_kickoff_document ON task_kickoff (document_id, document_version)
  WHERE document_id IS NOT NULL;

CREATE TRIGGER task_kickoff_uses_a_confirmation BEFORE INSERT ON task_kickoff
WHEN NEW.confirmation_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM task_confirmation AS c JOIN coding_run AS r ON r.project_id = c.project_id
  WHERE c.id = NEW.confirmation_id AND r.id = NEW.coding_run_id AND c.state = 'used')
BEGIN SELECT RAISE(ABORT, 'a run starts with a confirmation of its project'); END;
CREATE TRIGGER task_kickoff_goes_with_its_send BEFORE INSERT ON task_kickoff
WHEN NEW.send_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM review_send
  WHERE id = NEW.send_id AND source = 'handoff' AND run_id = NEW.coding_run_id)
BEGIN SELECT RAISE(ABORT, 'a plan is sent to the run that gets it'); END;
CREATE TRIGGER task_kickoff_in_its_session BEFORE INSERT ON task_kickoff
WHEN EXISTS (SELECT 1 FROM task_confirmation AS c JOIN coding_run AS r
    ON r.id = NEW.coding_run_id LEFT JOIN review_send AS s ON s.id = NEW.send_id
  WHERE c.id = NEW.confirmation_id AND c.session_id IS NOT NULL
    AND c.session_id IS NOT CASE WHEN NEW.send_id IS NULL THEN r.session_id
      ELSE s.plan_session_id END)
BEGIN SELECT RAISE(ABORT, 'a run starts with a confirmation of its session'); END;
CREATE TRIGGER task_kickoff_has_a_document_of_its_project BEFORE INSERT ON task_kickoff
WHEN NEW.document_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM plan_document AS d
    JOIN coding_run AS r ON r.project_id = d.project_id
    JOIN plan_document_version AS v ON v.document_id = d.id
  WHERE d.id = NEW.document_id AND r.id = NEW.coding_run_id
    AND v.version = NEW.document_version)
BEGIN SELECT RAISE(ABORT, 'a run is given a version of a document of its project'); END;
CREATE TRIGGER task_kickoff_is_fixed BEFORE UPDATE ON task_kickoff
WHEN OLD.started_seq IS NOT NULL
  OR OLD.coding_run_id IS NOT NEW.coding_run_id
  OR OLD.confirmation_id IS NOT NEW.confirmation_id
  OR OLD.skipped IS NOT NEW.skipped
  OR OLD.template IS NOT NEW.template
  OR OLD.mentions_written_out IS NOT NEW.mentions_written_out
  OR OLD.decisions IS NOT NEW.decisions
  OR OLD.created_seq IS NOT NEW.created_seq
  OR OLD.send_id IS NOT NEW.send_id
BEGIN SELECT RAISE(ABORT, 'a run is started once'); END;
CREATE TRIGGER task_kickoff_keeps_its_document
BEFORE UPDATE OF document_id, document_version ON task_kickoff
WHEN OLD.document_id IS NOT NEW.document_id
  OR OLD.document_version IS NOT NEW.document_version
BEGIN SELECT RAISE(ABORT, 'what a run was given never changes'); END;

-- The tasks and the decisions of each. The same one can be in several of a run.
DROP TABLE task_asked;
CREATE TABLE task_asked (
  coding_run_id TEXT NOT NULL REFERENCES coding_run (id),
  task_id TEXT NOT NULL REFERENCES task (id),
  revision INTEGER NOT NULL,
  created_seq INTEGER NOT NULL,
  confirmation_id TEXT REFERENCES task_confirmation (id),
  -- As in `task_kickoff`.
  send_id TEXT REFERENCES review_send (id),
  UNIQUE (send_id, task_id),
  FOREIGN KEY (task_id, revision) REFERENCES task_version (task_id, revision)
) STRICT;
CREATE UNIQUE INDEX task_asked_start ON task_asked (coding_run_id, task_id)
  WHERE send_id IS NULL;
CREATE INDEX task_asked_run ON task_asked (coding_run_id);
CREATE INDEX task_asked_task ON task_asked (task_id);

CREATE TRIGGER task_asked_is_fixed BEFORE UPDATE ON task_asked
BEGIN SELECT RAISE(ABORT, 'what a run was asked never changes'); END;
CREATE TRIGGER task_asked_in_one_project BEFORE INSERT ON task_asked
WHEN NOT EXISTS (SELECT 1 FROM coding_run AS r JOIN task AS t ON t.project_id = r.project_id
  WHERE r.id = NEW.coding_run_id AND t.id = NEW.task_id)
BEGIN SELECT RAISE(ABORT, 'a run is asked for tasks of its project'); END;
CREATE TRIGGER task_asked_goes_with_its_send BEFORE INSERT ON task_asked
WHEN NEW.send_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM task_kickoff
  WHERE send_id = NEW.send_id AND coding_run_id = NEW.coding_run_id)
BEGIN SELECT RAISE(ABORT, 'a plan is sent to the run that gets it'); END;

DROP TABLE decision_asked;
CREATE TABLE decision_asked (
  coding_run_id TEXT NOT NULL REFERENCES coding_run (id),
  decision_id TEXT NOT NULL REFERENCES decision (id),
  revision INTEGER NOT NULL,
  state_then TEXT NOT NULL CHECK (state_then IN ('open', 'decided')),
  position INTEGER,
  created_seq INTEGER NOT NULL,
  -- Where it stood among the decisions, counted from 1. NULL for a run from before this.
  place INTEGER CHECK (place > 0),
  -- As in `task_kickoff`.
  send_id TEXT REFERENCES review_send (id),
  UNIQUE (send_id, decision_id),
  FOREIGN KEY (decision_id, revision) REFERENCES decision_version (decision_id, revision),
  FOREIGN KEY (decision_id, revision, position)
    REFERENCES decision_option (decision_id, revision, position),
  CHECK ((state_then = 'decided') = (position IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX decision_asked_start ON decision_asked (coding_run_id, decision_id)
  WHERE send_id IS NULL;
CREATE INDEX decision_asked_run ON decision_asked (coding_run_id);
CREATE INDEX decision_asked_decision ON decision_asked (decision_id);

CREATE TRIGGER decision_asked_is_fixed BEFORE UPDATE ON decision_asked
BEGIN SELECT RAISE(ABORT, 'what a run was given never changes'); END;
CREATE TRIGGER decision_asked_in_one_project BEFORE INSERT ON decision_asked
WHEN NOT EXISTS (SELECT 1 FROM coding_run AS r JOIN decision AS d ON d.project_id = r.project_id
  WHERE r.id = NEW.coding_run_id AND d.id = NEW.decision_id)
BEGIN SELECT RAISE(ABORT, 'a run is given decisions of its project'); END;
CREATE TRIGGER decision_asked_goes_with_its_send BEFORE INSERT ON decision_asked
WHEN NEW.send_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM task_kickoff
  WHERE send_id = NEW.send_id AND coding_run_id = NEW.coding_run_id)
BEGIN SELECT RAISE(ABORT, 'a plan is sent to the run that gets it'); END;
