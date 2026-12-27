-- Documents that the user and the agents write while they plan. Goober keeps
-- them; none of them is a file in a project.

-- One document. What it says is in `plan_document_version`, and who made it is
-- who wrote version 1.
--
-- 'archived' is out of the way, and can come back. 'purged' has no text any more.
CREATE TABLE plan_document (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES project (id),
  -- In whose plan it is listed. The user can move it. NULL for no plan.
  plan_session_id TEXT REFERENCES session (id),
  state TEXT NOT NULL CHECK (state IN ('active', 'archived', 'purged')),
  current_version INTEGER NOT NULL,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  FOREIGN KEY (id, current_version) REFERENCES plan_document_version (document_id, version)
    DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX plan_document_project ON plan_document (project_id, state);
CREATE INDEX plan_document_plan ON plan_document (plan_session_id, state);

-- What it said at some time, counted from 1. Never changed: whatever changes the
-- text or the title makes a new version, and so does taking a change back. Each
-- is based on the one before it. Two versions can point at the same text or
-- title, because one of the two often stays as it was.
CREATE TABLE plan_document_version (
  id TEXT PRIMARY KEY NOT NULL,
  document_id TEXT NOT NULL REFERENCES plan_document (id),
  version INTEGER NOT NULL CHECK (version > 0),
  title_content_id TEXT NOT NULL,
  body_content_id TEXT NOT NULL,
  -- Who changed something in it. Everything else in it is from those before, and
  -- `plan_document_run` says which line is from which.
  written_by TEXT NOT NULL CHECK (written_by IN ('user', 'agent', 'assistant', 'outside')),
  agent_id TEXT REFERENCES agent (id),
  -- The connected tool. NULL for one that has no pairing.
  pairing_id TEXT REFERENCES mcp_pairing (id),
  -- Where the agent was when it wrote this, so that whoever deletes a message
  -- can be told what was made with it.
  source_message_id TEXT REFERENCES message (id),
  burst_id TEXT REFERENCES burst (id),
  -- What its writer had seen before that. Only what is true of this version, so
  -- it never changes. What still holds for the document is worked out from these
  -- and from what the user has read.
  mark_read_files INTEGER NOT NULL DEFAULT 0 CHECK (mark_read_files IN (0, 1)),
  mark_read_web INTEGER NOT NULL DEFAULT 0 CHECK (mark_read_web IN (0, 1)),
  mark_outside INTEGER NOT NULL DEFAULT 0 CHECK (mark_outside IN (0, 1)),
  -- The older version that the user went back to.
  restored_from INTEGER,
  -- The proposal that the user took. Its lines have the name of whoever wrote
  -- them, and are as safe as those of the user.
  proposal_id TEXT,
  created_seq INTEGER NOT NULL,
  UNIQUE (document_id, version),
  FOREIGN KEY (document_id, restored_from)
    REFERENCES plan_document_version (document_id, version),
  FOREIGN KEY (document_id, proposal_id) REFERENCES plan_document_proposal (document_id, id),
  CHECK ((written_by = 'agent') = (agent_id IS NOT NULL)),
  CHECK (written_by = 'outside' OR pairing_id IS NULL),
  CHECK (written_by <> 'agent' OR source_message_id IS NOT NULL OR burst_id IS NOT NULL),
  CHECK (written_by IN ('agent', 'assistant') OR (source_message_id IS NULL AND burst_id IS NULL)),
  -- Goober does not know what such a tool has seen.
  CHECK (written_by <> 'outside' OR mark_outside = 1),
  -- It can begin a document. Every change of one waits for the user.
  CHECK (written_by <> 'outside' OR version = 1 OR proposal_id IS NOT NULL),
  CHECK (restored_from IS NULL OR (restored_from < version AND written_by = 'user')),
  CHECK (proposal_id IS NULL OR (version > 1 AND written_by <> 'user'))
) STRICT;
CREATE UNIQUE INDEX plan_document_version_proposal ON plan_document_version (proposal_id)
  WHERE proposal_id IS NOT NULL;
CREATE INDEX plan_document_version_message ON plan_document_version (source_message_id);
CREATE INDEX plan_document_version_burst ON plan_document_version (burst_id);

-- Which lines of a version were written in which version, from its first line to
-- its last. Whoever wrote that version wrote the line. This is noted when a line
-- is written, and never found by comparing two texts.
CREATE TABLE plan_document_run (
  document_id TEXT NOT NULL,
  version INTEGER NOT NULL,
  from_line INTEGER NOT NULL CHECK (from_line > 0),
  lines INTEGER NOT NULL CHECK (lines > 0),
  written_in INTEGER NOT NULL,
  PRIMARY KEY (document_id, version, from_line),
  FOREIGN KEY (document_id, version) REFERENCES plan_document_version (document_id, version),
  FOREIGN KEY (document_id, written_in) REFERENCES plan_document_version (document_id, version),
  CHECK (written_in <= version)
) STRICT, WITHOUT ROWID;

-- A change that waits for the user, because it touches what is theirs. It is no
-- version, so it has no number.
CREATE TABLE plan_document_proposal (
  id TEXT PRIMARY KEY NOT NULL,
  document_id TEXT NOT NULL REFERENCES plan_document (id),
  -- What its writer had read.
  base_version INTEGER NOT NULL,
  -- What to replace and with what, and what to add.
  edits_content_id TEXT NOT NULL,
  written_by TEXT NOT NULL CHECK (written_by IN ('agent', 'assistant', 'outside')),
  agent_id TEXT REFERENCES agent (id),
  pairing_id TEXT REFERENCES mcp_pairing (id),
  source_message_id TEXT REFERENCES message (id),
  burst_id TEXT REFERENCES burst (id),
  mark_read_files INTEGER NOT NULL DEFAULT 0 CHECK (mark_read_files IN (0, 1)),
  mark_read_web INTEGER NOT NULL DEFAULT 0 CHECK (mark_read_web IN (0, 1)),
  mark_outside INTEGER NOT NULL DEFAULT 0 CHECK (mark_outside IN (0, 1)),
  -- 'stale' did not fit the text any more when the user wanted to take it. 'left'
  -- is everything else that ended without a version.
  state TEXT NOT NULL CHECK (state IN ('waiting', 'taken', 'left', 'stale')),
  -- The version that it became.
  taken_as INTEGER,
  created_seq INTEGER NOT NULL,
  ended_seq INTEGER,
  UNIQUE (document_id, id),
  FOREIGN KEY (document_id, base_version)
    REFERENCES plan_document_version (document_id, version),
  FOREIGN KEY (document_id, taken_as) REFERENCES plan_document_version (document_id, version)
    DEFERRABLE INITIALLY DEFERRED,
  CHECK ((written_by = 'agent') = (agent_id IS NOT NULL)),
  CHECK (written_by = 'outside' OR pairing_id IS NULL),
  CHECK (written_by <> 'agent' OR source_message_id IS NOT NULL OR burst_id IS NOT NULL),
  CHECK (written_by <> 'outside' OR (source_message_id IS NULL AND burst_id IS NULL)),
  CHECK (written_by <> 'outside' OR mark_outside = 1),
  CHECK ((state = 'taken') = (taken_as IS NOT NULL)),
  CHECK ((state = 'waiting') = (ended_seq IS NULL))
) STRICT;
-- One of each writer waits at a time.
CREATE UNIQUE INDEX plan_document_proposal_waits
  ON plan_document_proposal (document_id, written_by, coalesce(agent_id, pairing_id, ''))
  WHERE state = 'waiting';
CREATE INDEX plan_document_proposal_message ON plan_document_proposal (source_message_id);
CREATE INDEX plan_document_proposal_burst ON plan_document_proposal (burst_id);

-- How far the user has come. Seen is what was on the screen, and read is what
-- they said that they have read.
CREATE TABLE plan_document_seen (
  document_id TEXT PRIMARY KEY NOT NULL REFERENCES plan_document (id),
  seen_version INTEGER NOT NULL,
  read_version INTEGER,
  FOREIGN KEY (document_id, seen_version)
    REFERENCES plan_document_version (document_id, version),
  FOREIGN KEY (document_id, read_version)
    REFERENCES plan_document_version (document_id, version),
  CHECK (read_version <= seen_version)
) STRICT;

CREATE TRIGGER plan_document_starts_in_a_plan_of_its_project BEFORE INSERT ON plan_document
WHEN NEW.plan_session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
  WHERE id = NEW.plan_session_id AND project_id = NEW.project_id)
BEGIN SELECT RAISE(ABORT, 'a document is in a plan of its project'); END;
CREATE TRIGGER plan_document_moves_to_a_plan_of_its_project
BEFORE UPDATE OF plan_session_id ON plan_document
WHEN NEW.plan_session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
  WHERE id = NEW.plan_session_id AND project_id = NEW.project_id)
BEGIN SELECT RAISE(ABORT, 'a document is in a plan of its project'); END;
CREATE TRIGGER plan_document_is_fixed
BEFORE UPDATE OF id, project_id, created_seq ON plan_document
WHEN OLD.id IS NOT NEW.id
  OR OLD.project_id IS NOT NEW.project_id
  OR OLD.created_seq IS NOT NEW.created_seq
BEGIN SELECT RAISE(ABORT, 'where a document came from never changes'); END;
CREATE TRIGGER plan_document_only_goes_on BEFORE UPDATE OF current_version ON plan_document
WHEN NEW.current_version < OLD.current_version
BEGIN SELECT RAISE(ABORT, 'a document never goes back to an older version'); END;
CREATE TRIGGER plan_document_stays_purged BEFORE UPDATE OF state ON plan_document
WHEN OLD.state = 'purged' AND NEW.state <> 'purged'
BEGIN SELECT RAISE(ABORT, 'a deleted document does not come back'); END;

CREATE TRIGGER plan_document_version_is_fixed BEFORE UPDATE ON plan_document_version
BEGIN SELECT RAISE(ABORT, 'a version of a document is never changed'); END;
CREATE TRIGGER plan_document_version_in_order BEFORE INSERT ON plan_document_version
WHEN NEW.version > 1 AND NOT EXISTS (SELECT 1 FROM plan_document_version
  WHERE document_id = NEW.document_id AND version = NEW.version - 1)
BEGIN SELECT RAISE(ABORT, 'versions are counted without a gap'); END;

CREATE TRIGGER plan_document_run_is_fixed BEFORE UPDATE ON plan_document_run
BEGIN SELECT RAISE(ABORT, 'who wrote a line never changes'); END;
CREATE TRIGGER plan_document_run_in_order BEFORE INSERT ON plan_document_run
WHEN NEW.from_line <> coalesce((SELECT from_line + lines FROM plan_document_run
  WHERE document_id = NEW.document_id AND version = NEW.version
  ORDER BY from_line DESC LIMIT 1), 1)
BEGIN SELECT RAISE(ABORT, 'each line has one writer'); END;

CREATE TRIGGER plan_document_proposal_is_fixed
BEFORE UPDATE OF id, document_id, base_version, edits_content_id, written_by, agent_id,
  pairing_id, source_message_id, burst_id, mark_read_files, mark_read_web, mark_outside,
  created_seq ON plan_document_proposal
BEGIN SELECT RAISE(ABORT, 'a proposal is never changed'); END;
CREATE TRIGGER plan_document_proposal_ends_once
BEFORE UPDATE OF state, taken_as, ended_seq ON plan_document_proposal
WHEN OLD.state <> 'waiting'
BEGIN SELECT RAISE(ABORT, 'a proposal ends once'); END;
