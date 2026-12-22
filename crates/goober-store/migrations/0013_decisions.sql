-- goober: rebuild projections
-- Questions with a few answers that come up while people and agents plan, and
-- what the user chose. In everything that somebody reads one is "Decision 3".

-- Whether the agents of a project are asked to bring such questions.
ALTER TABLE project ADD COLUMN decisions_suggest INTEGER NOT NULL DEFAULT 1
  CHECK (decisions_suggest IN (0, 1));

-- One question. What it says is in `decision_version`.
--
-- 'open' waits for the user. 'decided' has the answer that they chose.
-- 'dropped' needs none any more.
CREATE TABLE decision (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES project (id),
  -- What people call it. Given once and to no other decision of the project.
  -- Tasks have numbers of their own.
  number INTEGER NOT NULL CHECK (number > 0),
  -- Where it was asked. NULL when the user added it outside of a conversation.
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  -- In whose plan it is listed. The user can move it. NULL for no plan.
  plan_session_id TEXT REFERENCES session (id),
  state TEXT NOT NULL CHECK (state IN ('open', 'decided', 'dropped')),
  raised_by TEXT NOT NULL CHECK (raised_by IN ('user', 'agent', 'assistant', 'outside')),
  agent_id TEXT REFERENCES agent (id),
  -- The connected tool. NULL for one that has no pairing.
  pairing_id TEXT REFERENCES mcp_pairing (id),
  -- The message that asked.
  source_message_id TEXT REFERENCES message (id),
  current_revision INTEGER NOT NULL,
  -- The answer that the user chose, in the current revision.
  decided_position INTEGER,
  decided_seq INTEGER,
  -- Set while the thread that it was asked in is let go. No build is given a
  -- decision then, and one that was open is dropped as long.
  set_aside_seq INTEGER,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  UNIQUE (project_id, number),
  FOREIGN KEY (id, current_revision) REFERENCES decision_version (decision_id, revision)
    DEFERRABLE INITIALLY DEFERRED,
  FOREIGN KEY (id, current_revision, decided_position)
    REFERENCES decision_option (decision_id, revision, position)
    DEFERRABLE INITIALLY DEFERRED,
  CHECK (thread_id IS NULL OR session_id IS NOT NULL),
  CHECK ((raised_by = 'agent') = (agent_id IS NOT NULL)),
  CHECK ((raised_by = 'agent') = (source_message_id IS NOT NULL)),
  CHECK (raised_by = 'outside' OR pairing_id IS NULL),
  CHECK (source_message_id IS NULL OR session_id IS NOT NULL),
  CHECK ((decided_position IS NULL) = (decided_seq IS NULL)),
  CHECK (CASE state WHEN 'open' THEN decided_seq IS NULL AND set_aside_seq IS NULL
    WHEN 'decided' THEN decided_seq IS NOT NULL ELSE 1 END)
) STRICT;
CREATE INDEX decision_plan ON decision (plan_session_id, state);
CREATE INDEX decision_session ON decision (session_id, thread_id, state);
CREATE INDEX decision_message ON decision (source_message_id);

-- What it said at some time. Never changed: whatever changes a text makes a new
-- revision with new texts. So what an answer was given to, and what a build was
-- given, can always be read again.
CREATE TABLE decision_version (
  id TEXT PRIMARY KEY NOT NULL,
  decision_id TEXT NOT NULL REFERENCES decision (id),
  revision INTEGER NOT NULL CHECK (revision > 0),
  question_content_id TEXT NOT NULL,
  -- Which answer the writer would take, and why.
  recommended_position INTEGER,
  why_content_id TEXT,
  -- Who wrote the question.
  written_by TEXT NOT NULL CHECK (written_by IN ('user', 'agent', 'assistant', 'outside')),
  agent_id TEXT REFERENCES agent (id),
  pairing_id TEXT REFERENCES mcp_pairing (id),
  -- The message that these words are from.
  source_message_id TEXT REFERENCES message (id),
  created_seq INTEGER NOT NULL,
  -- There are two answers at least. This is for the key below.
  second_position INTEGER NOT NULL DEFAULT 2 CHECK (second_position = 2),
  UNIQUE (decision_id, revision),
  FOREIGN KEY (decision_id, revision, second_position)
    REFERENCES decision_option (decision_id, revision, position)
    DEFERRABLE INITIALLY DEFERRED,
  FOREIGN KEY (decision_id, revision, recommended_position)
    REFERENCES decision_option (decision_id, revision, position)
    DEFERRABLE INITIALLY DEFERRED,
  CHECK ((written_by = 'agent') = (agent_id IS NOT NULL)),
  CHECK (written_by = 'outside' OR pairing_id IS NULL),
  CHECK (why_content_id IS NULL OR recommended_position IS NOT NULL)
) STRICT;
CREATE INDEX decision_version_message ON decision_version (source_message_id);

-- The answers of one revision, two to four of them.
CREATE TABLE decision_option (
  id TEXT PRIMARY KEY NOT NULL,
  decision_id TEXT NOT NULL REFERENCES decision (id),
  revision INTEGER NOT NULL,
  position INTEGER NOT NULL CHECK (position BETWEEN 1 AND 4),
  text_content_id TEXT NOT NULL,
  -- Who wrote it: always the writer of the message.
  written_by TEXT NOT NULL CHECK (written_by IN ('user', 'agent', 'assistant', 'outside')),
  agent_id TEXT REFERENCES agent (id),
  pairing_id TEXT REFERENCES mcp_pairing (id),
  -- Whose idea the writer says that it is. Only the writer says so.
  named_agent_id TEXT REFERENCES agent (id),
  source_message_id TEXT REFERENCES message (id),
  created_seq INTEGER NOT NULL,
  UNIQUE (decision_id, revision, position),
  FOREIGN KEY (decision_id, revision) REFERENCES decision_version (decision_id, revision),
  CHECK ((written_by = 'agent') = (agent_id IS NOT NULL)),
  CHECK (written_by = 'outside' OR pairing_id IS NULL),
  CHECK (named_agent_id IS NULL OR (written_by = 'agent' AND named_agent_id IS NOT agent_id))
) STRICT;
CREATE INDEX decision_option_message ON decision_option (source_message_id);

-- A message of an agent that asked something at its end, and what became of it.
CREATE TABLE decision_block (
  message_id TEXT PRIMARY KEY NOT NULL REFERENCES message (id),
  outcome TEXT NOT NULL CHECK (outcome IN (
    'raised',
    -- Not in the form that is read.
    'unreadable',
    -- It has a list of tasks too.
    'two_kinds',
    -- The project had this question already.
    'repeated',
    -- As many as there can be: open in the project, open of this agent, and of
    -- this agent since the user last wrote something.
    'project_full', 'agent_full', 'agent_waits')),
  -- The one that was raised, or that was there already.
  decision_id TEXT REFERENCES decision (id),
  created_seq INTEGER NOT NULL,
  CHECK ((outcome IN ('raised', 'repeated')) = (decision_id IS NOT NULL))
) STRICT;

-- What a message of the kind 'decision' tells the agents. The words come from
-- a template and the rows above each time that somebody reads it, so no other
-- place has a copy of them.
CREATE TABLE decision_told (
  message_id TEXT PRIMARY KEY NOT NULL REFERENCES message (id),
  decision_id TEXT NOT NULL REFERENCES decision (id),
  revision INTEGER NOT NULL,
  said TEXT NOT NULL CHECK (said IN ('decided', 'changed', 'reopened', 'dropped')),
  -- The answer that it names.
  position INTEGER,
  template INTEGER NOT NULL CHECK (template > 0),
  created_seq INTEGER NOT NULL,
  FOREIGN KEY (decision_id, revision) REFERENCES decision_version (decision_id, revision),
  FOREIGN KEY (decision_id, revision, position)
    REFERENCES decision_option (decision_id, revision, position),
  CHECK ((said IN ('decided', 'changed')) = (position IS NOT NULL))
) STRICT;
CREATE INDEX decision_told_decision ON decision_told (decision_id);

-- What a coding run was given, and how it was at that moment.
CREATE TABLE decision_asked (
  coding_run_id TEXT NOT NULL REFERENCES coding_run (id),
  decision_id TEXT NOT NULL REFERENCES decision (id),
  revision INTEGER NOT NULL,
  state_then TEXT NOT NULL CHECK (state_then IN ('open', 'decided')),
  position INTEGER,
  created_seq INTEGER NOT NULL,
  PRIMARY KEY (coding_run_id, decision_id),
  FOREIGN KEY (decision_id, revision) REFERENCES decision_version (decision_id, revision),
  FOREIGN KEY (decision_id, revision, position)
    REFERENCES decision_option (decision_id, revision, position),
  CHECK ((state_then = 'decided') = (position IS NOT NULL))
) STRICT;
CREATE INDEX decision_asked_decision ON decision_asked (decision_id);

CREATE TRIGGER decision_belongs_to_its_project BEFORE INSERT ON decision
BEGIN
  SELECT RAISE(ABORT, 'a decision comes from a session of its project')
    WHERE NEW.session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
      WHERE id = NEW.session_id AND project_id = NEW.project_id);
  SELECT RAISE(ABORT, 'a decision comes from a thread of its session')
    WHERE NEW.thread_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM thread
      WHERE id = NEW.thread_id AND session_id = NEW.session_id);
  SELECT RAISE(ABORT, 'a decision is in a plan of its project')
    WHERE NEW.plan_session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
      WHERE id = NEW.plan_session_id AND project_id = NEW.project_id);
END;
CREATE TRIGGER decision_moves_to_a_plan_of_its_project
BEFORE UPDATE OF plan_session_id ON decision
WHEN NEW.plan_session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
  WHERE id = NEW.plan_session_id AND project_id = NEW.project_id)
BEGIN SELECT RAISE(ABORT, 'a decision is in a plan of its project'); END;
CREATE TRIGGER decision_is_fixed
BEFORE UPDATE OF id, project_id, number, session_id, thread_id, raised_by, agent_id,
  pairing_id, source_message_id, created_seq ON decision
WHEN OLD.id IS NOT NEW.id
  OR OLD.project_id IS NOT NEW.project_id
  OR OLD.number IS NOT NEW.number
  OR OLD.session_id IS NOT NEW.session_id
  OR OLD.thread_id IS NOT NEW.thread_id
  OR OLD.raised_by IS NOT NEW.raised_by
  OR OLD.agent_id IS NOT NEW.agent_id
  OR OLD.pairing_id IS NOT NEW.pairing_id
  OR OLD.source_message_id IS NOT NEW.source_message_id
  OR OLD.created_seq IS NOT NEW.created_seq
BEGIN SELECT RAISE(ABORT, 'where a decision came from never changes'); END;
CREATE TRIGGER decision_version_is_fixed BEFORE UPDATE ON decision_version
BEGIN SELECT RAISE(ABORT, 'a version of a decision is never changed'); END;
CREATE TRIGGER decision_option_is_fixed BEFORE UPDATE ON decision_option
BEGIN SELECT RAISE(ABORT, 'an answer is never changed'); END;
CREATE TRIGGER decision_option_in_order BEFORE INSERT ON decision_option
WHEN NEW.position > 1 AND NOT EXISTS (SELECT 1 FROM decision_option
  WHERE decision_id = NEW.decision_id AND revision = NEW.revision
    AND position = NEW.position - 1)
BEGIN SELECT RAISE(ABORT, 'answers are counted without a gap'); END;
CREATE TRIGGER decision_block_is_fixed BEFORE UPDATE ON decision_block
BEGIN SELECT RAISE(ABORT, 'a message is read once'); END;
CREATE TRIGGER decision_told_is_fixed BEFORE UPDATE ON decision_told
BEGIN SELECT RAISE(ABORT, 'what the agents were told never changes'); END;
CREATE TRIGGER decision_told_in_its_message BEFORE INSERT ON decision_told
WHEN NOT EXISTS (SELECT 1 FROM message WHERE id = NEW.message_id AND kind = 'decision')
BEGIN SELECT RAISE(ABORT, 'only a message of the kind decision tells of one'); END;
CREATE TRIGGER decision_asked_is_fixed BEFORE UPDATE ON decision_asked
BEGIN SELECT RAISE(ABORT, 'what a run was given never changes'); END;
CREATE TRIGGER decision_asked_in_one_project BEFORE INSERT ON decision_asked
WHEN NOT EXISTS (SELECT 1 FROM coding_run AS r JOIN decision AS d ON d.project_id = r.project_id
  WHERE r.id = NEW.coding_run_id AND d.id = NEW.decision_id)
BEGIN SELECT RAISE(ABORT, 'a run is given decisions of its project'); END;

-- The kind 'decision' is new, and its author is always Goober. All else is as it
-- was, in the same order of columns.
DROP TABLE message;
CREATE TABLE message (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  burst_id TEXT REFERENCES burst (id),
  kind TEXT NOT NULL CHECK (kind IN ('chat', 'merge', 'recap', 'handoff', 'review',
    'system', 'assistant_tool', 'assistant_card', 'decision')),
  author TEXT NOT NULL CHECK (author IN ('user', 'agent', 'assistant', 'system')),
  agent_id TEXT REFERENCES agent (id),
  -- NULL while the message is still streaming.
  body_content_id TEXT,
  state TEXT NOT NULL CHECK (state IN ('queued', 'streaming', 'complete', 'interrupted')),
  -- Set when the assistant wrote it and the user approved it.
  via TEXT CHECK (via IN ('assistant')),
  -- For a message that came out of a thread: which one. Purging a message in
  -- that thread has to offer to purge this copy too.
  source_thread_id TEXT REFERENCES thread (id),
  purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1)),
  created_seq INTEGER NOT NULL,
  -- Where it stands in the conversation, which is not always when it was
  -- written: a message typed during a burst waits, and takes its place after
  -- the replies it waited for. Set once.
  --
  -- A conversation is read with ORDER BY placed_seq, created_seq. A queued
  -- message that has no place yet is not part of it: no agent is shown it, and
  -- the app lists it after everything else, by created_seq, as waiting. Leave
  -- it out with placed_seq IS NOT NULL, because SQLite sorts NULL first.
  placed_seq INTEGER,
  -- How a reply ended, unless the model was simply done: 'max_tokens', 'stopped',
  -- 'rate_limited' and so on. A name of Goober's own, never a provider's words.
  end_code TEXT CHECK (end_code <> '' AND end_code NOT GLOB '*[^a-z_]*'),
  -- The HTTP status that came with it.
  end_status INTEGER,
  -- When the provider will take another request, in milliseconds since 1970.
  retry_at INTEGER,
  -- About how long the conversation was that the agent was shown, and how long
  -- it can be. The second is NULL for a model nobody knows.
  context_tokens INTEGER,
  context_window INTEGER,
  -- What a message from the app is about. The body of a 'profile' note is the
  -- profile's own text and not a copy of it, so it is not deleted with the
  -- message.
  note TEXT CHECK (note IN ('profile', 'halted')),
  -- An id that the app gives a message before it sends it. See 0006.
  client_id TEXT
    CHECK (client_id IS NULL OR (length(client_id) BETWEEN 1 AND 64
      AND client_id NOT GLOB '*[^-A-Za-z0-9]*')),
  CHECK (state = 'queued' OR placed_seq IS NOT NULL),
  CHECK ((author = 'agent') = (agent_id IS NOT NULL)),
  CHECK (kind <> 'decision' OR author = 'system')
) STRICT;
CREATE INDEX message_order ON message (session_id, thread_id, placed_seq);
CREATE INDEX message_body ON message (body_content_id);
CREATE INDEX message_source_thread ON message (source_thread_id);
CREATE UNIQUE INDEX message_client ON message (session_id, client_id)
  WHERE client_id IS NOT NULL;

-- The body may be set once, when streaming ends, and the place once, when a
-- queued message gets its turn.
CREATE TRIGGER message_is_fixed
BEFORE UPDATE OF id, session_id, thread_id, kind, author, agent_id, body_content_id,
  created_seq, placed_seq ON message
WHEN OLD.id IS NOT NEW.id
  OR OLD.session_id IS NOT NEW.session_id
  OR OLD.thread_id IS NOT NEW.thread_id
  OR OLD.kind IS NOT NEW.kind
  OR OLD.author IS NOT NEW.author
  OR OLD.agent_id IS NOT NEW.agent_id
  OR (OLD.body_content_id IS NOT NULL AND OLD.body_content_id IS NOT NEW.body_content_id)
  OR OLD.created_seq IS NOT NEW.created_seq
  OR (OLD.placed_seq IS NOT NULL AND OLD.placed_seq IS NOT NEW.placed_seq)
BEGIN SELECT RAISE(ABORT, 'messages are never changed'); END;
