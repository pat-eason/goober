-- The whole core schema. Never edited after it ships: changes are new
-- numbered files beside this one. Read README.md here before adding one.
--
-- Three kinds of table:
--   * `events` is the append-only log and the source of truth. It holds ids
--     and metadata, never text a person or an agent wrote and no hash of it.
--   * `content` holds that text. Rows are never changed; only a purge deletes
--     them.
--   * Projections are the tables the app reads. Every row is written by
--     applying an event, so all of them can be rebuilt from the log.
--
-- Rules for projections, checked by tests:
--   * A column that points at text ends in `_content_id`. It has no foreign
--     key, because it keeps its value after the text is purged. That is how a
--     reader tells "purged" (id set, no content row) from "never had one".
--   * A column that holds a copy of text (for a unique constraint, or because
--     git needs the value) is listed in `content_copy`. The store fills it
--     when the id is set and clears it when the text is purged; nothing else
--     may write it. A copy without its id could never be cleared, so either
--     the id is NOT NULL or a CHECK ties the two.
--   * `*_seq` columns hold the sequence number of the event that set them.

-- The log ---------------------------------------------------------------------

CREATE TABLE events (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  id TEXT NOT NULL UNIQUE,
  -- Milliseconds since 1970, UTC.
  ts INTEGER NOT NULL,
  actor TEXT NOT NULL
    CHECK (actor IN ('user', 'assistant', 'mcp', 'agent', 'hook', 'system')),
  kind TEXT NOT NULL,
  entity_type TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  payload TEXT NOT NULL CHECK (json_valid(payload)),
  -- Version of the payload format.
  v INTEGER NOT NULL
) STRICT;
CREATE INDEX events_entity ON events (entity_type, entity_id, seq);

CREATE TRIGGER events_no_update BEFORE UPDATE ON events
BEGIN SELECT RAISE(ABORT, 'events are append only'); END;
CREATE TRIGGER events_no_delete BEFORE DELETE ON events
BEGIN SELECT RAISE(ABORT, 'events are append only'); END;
-- INSERT OR REPLACE deletes the old row without firing a delete trigger, so
-- replacing is refused here. NEW.seq is -1 when SQLite picks the number.
CREATE TRIGGER events_no_replace BEFORE INSERT ON events
WHEN EXISTS (SELECT 1 FROM events WHERE id = NEW.id)
  OR (NEW.seq <> -1 AND NEW.seq <= (SELECT max(seq) FROM events))
BEGIN SELECT RAISE(ABORT, 'events are append only'); END;

-- Text ------------------------------------------------------------------------

CREATE TABLE content (
  id TEXT PRIMARY KEY NOT NULL,
  -- No CHECK: this table cannot be rebuilt from the log, so a later kind must
  -- not need the table to be recreated.
  kind TEXT NOT NULL,
  body TEXT NOT NULL,
  created_seq INTEGER NOT NULL REFERENCES events (seq)
) STRICT;
-- From an event to its text. Replaced text has no projection pointing at it
-- any more, so this is how a purge of everything about one thing finds it.
CREATE INDEX content_created ON content (created_seq);

CREATE TRIGGER content_no_update BEFORE UPDATE ON content
BEGIN SELECT RAISE(ABORT, 'content is never changed'); END;
-- goober_may_purge is defined only on the store's own writing connection and
-- is true only for the ids a purge is deleting at that moment. On any other
-- connection the function does not exist, so the delete fails.
CREATE TRIGGER content_only_purge_deletes BEFORE DELETE ON content
WHEN NOT goober_may_purge(OLD.id)
BEGIN SELECT RAISE(ABORT, 'content is deleted only by a purge'); END;
CREATE TRIGGER content_no_replace BEFORE INSERT ON content
WHEN EXISTS (SELECT 1 FROM content WHERE id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'content is never changed'); END;

-- Purges whose rows are gone but whose bytes may still be in a file. Written
-- in the same transaction that deletes the text, removed once the files have
-- been cleaned.
CREATE TABLE purge_pending (
  seq INTEGER PRIMARY KEY REFERENCES events (seq)
) STRICT;

-- Which columns are derived from a content row. form says how:
--   text    a copy of the text, NULL once purged
--   sha256  its digest in hex, NULL once purged
--   purged  0, or 1 once purged
-- A later migration that adds such a column adds a row here, and purge and
-- rebuild then cover it.
CREATE TABLE content_copy (
  table_name TEXT NOT NULL,
  column_name TEXT NOT NULL,
  content_column TEXT NOT NULL,
  form TEXT NOT NULL CHECK (form IN ('text', 'sha256', 'purged')),
  PRIMARY KEY (table_name, column_name)
) STRICT;

-- People, agents and channels -------------------------------------------------

CREATE TABLE profile (
  id TEXT PRIMARY KEY NOT NULL,
  name_content_id TEXT,
  -- What agents call the user.
  call_me_content_id TEXT,
  about_content_id TEXT,
  updated_seq INTEGER NOT NULL
) STRICT;

CREATE TABLE agent (
  id TEXT PRIMARY KEY NOT NULL,
  handle_content_id TEXT NOT NULL,
  handle TEXT,
  name_content_id TEXT NOT NULL,
  persona_content_id TEXT,
  provider TEXT NOT NULL,
  model TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX agent_handle ON agent (handle COLLATE NOCASE);

-- Colours and icons are stored by name. Which names exist is the engine's
-- business, so adding one is code and not a migration.
CREATE TABLE channel (
  id TEXT PRIMARY KEY NOT NULL,
  name_content_id TEXT NOT NULL,
  purpose_content_id TEXT,
  color TEXT NOT NULL CHECK (color <> '' AND color NOT GLOB '*[^a-z0-9_-]*'),
  icon TEXT NOT NULL CHECK (icon <> '' AND icon NOT GLOB '*[^a-z0-9_-]*'),
  lead_agent_id TEXT REFERENCES agent (id),
  archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL
) STRICT;

CREATE TABLE channel_member (
  channel_id TEXT NOT NULL REFERENCES channel (id),
  agent_id TEXT NOT NULL REFERENCES agent (id),
  position INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (channel_id, agent_id)
) STRICT;

-- Projects, repositories and workspaces ---------------------------------------

-- A project has no directory of its own: its workspace has.
CREATE TABLE project (
  id TEXT PRIMARY KEY NOT NULL,
  channel_id TEXT NOT NULL REFERENCES channel (id),
  name_content_id TEXT NOT NULL,
  name TEXT,
  purpose_content_id TEXT,
  color TEXT NOT NULL CHECK (color <> '' AND color NOT GLOB '*[^a-z0-9_-]*'),
  icon TEXT NOT NULL CHECK (icon <> '' AND icon NOT GLOB '*[^a-z0-9_-]*'),
  coding_tool TEXT,
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'closed')),
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL
) STRICT;
CREATE INDEX project_channel ON project (channel_id);

CREATE TABLE project_agent (
  project_id TEXT NOT NULL REFERENCES project (id),
  agent_id TEXT NOT NULL REFERENCES agent (id),
  PRIMARY KEY (project_id, agent_id)
) STRICT;

CREATE TABLE repository (
  id TEXT PRIMARY KEY NOT NULL,
  git_common_dir_content_id TEXT NOT NULL,
  -- Canonical, so one repository cannot be added twice.
  git_common_dir TEXT UNIQUE,
  main_path_content_id TEXT NOT NULL,
  main_path TEXT,
  default_base_ref_content_id TEXT,
  default_base_ref TEXT,
  name_content_id TEXT NOT NULL,
  setup_content_id TEXT,
  copy_content_id TEXT,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  -- Set when the user removed it. The row stays, because the workspaces that
  -- came from it still refer to it. The command that sets this also purges the
  -- row's text, which clears git_common_dir: adding the same repository again
  -- is then a new row with a new id.
  removed_seq INTEGER,
  CHECK (default_base_ref IS NULL OR default_base_ref_content_id IS NOT NULL)
) STRICT;

-- Whether a workspace is isolated follows from its kind and is not stored.
CREATE TABLE workspace (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL UNIQUE REFERENCES project (id),
  kind TEXT NOT NULL CHECK (kind IN ('worktree', 'folder')),
  repository_id TEXT REFERENCES repository (id),
  base_ref_content_id TEXT,
  base_ref TEXT,
  base_commit TEXT,
  created_by_goober INTEGER NOT NULL CHECK (created_by_goober IN (0, 1)),
  state TEXT NOT NULL CHECK (state IN ('creating', 'setup_running', 'ready',
    'setup_failed', 'missing', 'removing', 'trashed', 'forgotten')),
  trash_content_id TEXT,
  name_content_id TEXT NOT NULL,
  path_content_id TEXT NOT NULL,
  path TEXT,
  branch_content_id TEXT,
  branch TEXT,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  CHECK (
    CASE kind
      WHEN 'worktree' THEN repository_id IS NOT NULL AND base_ref_content_id IS NOT NULL
        AND base_commit IS NOT NULL AND branch_content_id IS NOT NULL
      ELSE repository_id IS NULL AND base_ref_content_id IS NULL
        AND base_commit IS NULL AND branch_content_id IS NULL
    END
  ),
  CHECK (base_ref IS NULL OR base_ref_content_id IS NOT NULL),
  CHECK (branch IS NULL OR branch_content_id IS NOT NULL)
) STRICT;
CREATE INDEX workspace_repository ON workspace (repository_id);

-- A separate worktree for a second simultaneous build in one project. Always
-- a worktree, so it has no kind.
CREATE TABLE build_worktree (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES project (id),
  -- NULL until a run has started in it.
  coding_run_id TEXT REFERENCES coding_run (id),
  repository_id TEXT NOT NULL REFERENCES repository (id),
  base_ref_content_id TEXT NOT NULL,
  base_ref TEXT,
  base_commit TEXT NOT NULL,
  created_by_goober INTEGER NOT NULL CHECK (created_by_goober IN (0, 1)),
  state TEXT NOT NULL CHECK (state IN ('creating', 'setup_running', 'ready',
    'setup_failed', 'missing', 'removing', 'trashed', 'forgotten')),
  trash_content_id TEXT,
  name_content_id TEXT NOT NULL,
  path_content_id TEXT NOT NULL,
  path TEXT,
  branch_content_id TEXT NOT NULL,
  branch TEXT,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL
) STRICT;
CREATE INDEX build_worktree_project ON build_worktree (project_id);

-- One owner per path across both tables above. Kept by the triggers below and
-- by nothing else. A forgotten folder can be added again, so it has no claim.
CREATE TABLE path_claim (
  path TEXT PRIMARY KEY NOT NULL,
  owner_kind TEXT NOT NULL CHECK (owner_kind IN ('workspace', 'build_worktree')),
  owner_id TEXT NOT NULL,
  UNIQUE (owner_kind, owner_id)
) STRICT;

-- Each insert is checked first, because ON CONFLICT REPLACE on the outer
-- statement would otherwise take another owner's claim away silently.
CREATE TRIGGER workspace_claim_insert AFTER INSERT ON workspace
WHEN NEW.path IS NOT NULL AND NEW.state <> 'forgotten'
BEGIN
  SELECT RAISE(ABORT, 'path already claimed')
    WHERE EXISTS (SELECT 1 FROM path_claim WHERE path = NEW.path);
  INSERT INTO path_claim VALUES (NEW.path, 'workspace', NEW.id);
END;
CREATE TRIGGER workspace_claim_update AFTER UPDATE OF path, state ON workspace
BEGIN
  DELETE FROM path_claim WHERE owner_kind = 'workspace' AND owner_id = NEW.id;
  SELECT RAISE(ABORT, 'path already claimed')
    WHERE NEW.state <> 'forgotten'
      AND EXISTS (SELECT 1 FROM path_claim WHERE path = NEW.path);
  INSERT INTO path_claim SELECT NEW.path, 'workspace', NEW.id
    WHERE NEW.path IS NOT NULL AND NEW.state <> 'forgotten';
END;
CREATE TRIGGER workspace_claim_delete AFTER DELETE ON workspace
BEGIN
  DELETE FROM path_claim WHERE owner_kind = 'workspace' AND owner_id = OLD.id;
END;
CREATE TRIGGER build_worktree_claim_insert AFTER INSERT ON build_worktree
WHEN NEW.path IS NOT NULL AND NEW.state <> 'forgotten'
BEGIN
  SELECT RAISE(ABORT, 'path already claimed')
    WHERE EXISTS (SELECT 1 FROM path_claim WHERE path = NEW.path);
  INSERT INTO path_claim VALUES (NEW.path, 'build_worktree', NEW.id);
END;
CREATE TRIGGER build_worktree_claim_update AFTER UPDATE OF path, state ON build_worktree
BEGIN
  DELETE FROM path_claim WHERE owner_kind = 'build_worktree' AND owner_id = NEW.id;
  SELECT RAISE(ABORT, 'path already claimed')
    WHERE NEW.state <> 'forgotten'
      AND EXISTS (SELECT 1 FROM path_claim WHERE path = NEW.path);
  INSERT INTO path_claim SELECT NEW.path, 'build_worktree', NEW.id
    WHERE NEW.path IS NOT NULL AND NEW.state <> 'forgotten';
END;
CREATE TRIGGER build_worktree_claim_delete AFTER DELETE ON build_worktree
BEGIN
  DELETE FROM path_claim WHERE owner_kind = 'build_worktree' AND owner_id = OLD.id;
END;

-- Conversations ---------------------------------------------------------------

CREATE TABLE session (
  id TEXT PRIMARY KEY NOT NULL,
  -- NULL only for the assistant's own conversation.
  project_id TEXT REFERENCES project (id),
  kind TEXT NOT NULL CHECK (kind IN ('chat', 'assistant')),
  title_content_id TEXT,
  lead_agent_id TEXT REFERENCES agent (id),
  -- The profile text as it was when the session started.
  profile_content_id TEXT,
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'closed', 'archived')),
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  closed_seq INTEGER,
  CHECK (kind = 'assistant' OR project_id IS NOT NULL)
) STRICT;
CREATE INDEX session_project ON session (project_id);

CREATE TABLE session_agent (
  session_id TEXT NOT NULL REFERENCES session (id),
  agent_id TEXT NOT NULL REFERENCES agent (id),
  position INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (session_id, agent_id)
) STRICT;

CREATE TABLE thread (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES session (id),
  -- NULL when it branches from the session's main line.
  parent_thread_id TEXT REFERENCES thread (id),
  fork_message_id TEXT REFERENCES message (id),
  title_content_id TEXT,
  status TEXT NOT NULL
    CHECK (status IN ('open', 'parked', 'merged', 'discarded', 'handed_off')),
  merge_mode TEXT CHECK (merge_mode IN ('recap', 'full', 'handoff')),
  origin TEXT CHECK (origin IN ('review')),
  stack_pos INTEGER NOT NULL DEFAULT 0,
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL
) STRICT;
CREATE INDEX thread_session ON thread (session_id, status);
CREATE INDEX thread_parent ON thread (parent_thread_id);

-- With the next two triggers a thread cannot become its own ancestor.
CREATE TRIGGER thread_parent_is_older BEFORE INSERT ON thread
WHEN NEW.parent_thread_id IS NOT NULL
BEGIN
  SELECT RAISE(ABORT, 'a thread must be newer than its parent and in its session')
    WHERE NOT EXISTS (SELECT 1 FROM thread WHERE id = NEW.parent_thread_id
      AND session_id = NEW.session_id AND created_seq < NEW.created_seq);
END;
CREATE TRIGGER thread_branch_point_is_fixed
BEFORE UPDATE OF id, session_id, parent_thread_id, fork_message_id, created_seq ON thread
WHEN OLD.id IS NOT NEW.id
  OR OLD.session_id IS NOT NEW.session_id
  OR OLD.parent_thread_id IS NOT NEW.parent_thread_id
  OR OLD.fork_message_id IS NOT NEW.fork_message_id
  OR OLD.created_seq IS NOT NEW.created_seq
BEGIN SELECT RAISE(ABORT, 'where a thread branched never changes'); END;

CREATE TABLE burst (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  -- The human message that started it.
  message_id TEXT REFERENCES message (id),
  state TEXT NOT NULL
    CHECK (state IN ('running', 'waiting', 'finished', 'stopped', 'interrupted')),
  hops INTEGER NOT NULL DEFAULT 0,
  created_seq INTEGER NOT NULL,
  ended_seq INTEGER
) STRICT;
CREATE INDEX burst_session ON burst (session_id, state);

CREATE TABLE message (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  burst_id TEXT REFERENCES burst (id),
  kind TEXT NOT NULL CHECK (kind IN ('chat', 'merge', 'recap', 'handoff', 'review',
    'system', 'assistant_tool', 'assistant_card')),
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
  CHECK (state = 'queued' OR placed_seq IS NOT NULL),
  CHECK ((author = 'agent') = (agent_id IS NOT NULL))
) STRICT;
CREATE INDEX message_order ON message (session_id, thread_id, placed_seq);
CREATE INDEX message_body ON message (body_content_id);
CREATE INDEX message_source_thread ON message (source_thread_id);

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

-- Coding runs and terminals ---------------------------------------------------

CREATE TABLE coding_run (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES project (id),
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  -- Which adapter runs it.
  tool TEXT NOT NULL,
  -- The id the coding tool gave its own session; needed to resume it.
  tool_session_id TEXT,
  cwd_content_id TEXT NOT NULL,
  cwd TEXT,
  brief_content_id TEXT,
  state TEXT NOT NULL CHECK (state IN ('starting', 'idle', 'working', 'needs_you', 'done',
    'working_background', 'errored', 'parked', 'ended', 'lost', 'unknown')),
  created_seq INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL
) STRICT;
CREATE INDEX coding_run_project ON coding_run (project_id, state);

CREATE TABLE terminal (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT REFERENCES project (id),
  coding_run_id TEXT REFERENCES coding_run (id),
  owner TEXT NOT NULL CHECK (owner IN ('shell', 'coding_run')),
  cwd_content_id TEXT NOT NULL,
  cwd TEXT,
  state TEXT NOT NULL CHECK (state IN ('running', 'exited', 'lost')),
  exit_code INTEGER,
  created_seq INTEGER NOT NULL,
  ended_seq INTEGER,
  CHECK ((owner = 'coding_run') = (coding_run_id IS NOT NULL))
) STRICT;
CREATE INDEX terminal_state ON terminal (state);
CREATE INDEX terminal_coding_run ON terminal (coding_run_id);

-- What needs the user. `kind` says why, the entity says what.
CREATE TABLE attention (
  id TEXT PRIMARY KEY NOT NULL,
  kind TEXT NOT NULL,
  entity_type TEXT NOT NULL,
  entity_id TEXT NOT NULL,
  priority INTEGER NOT NULL,
  created_seq INTEGER NOT NULL,
  -- The user dismissed it.
  acked_seq INTEGER,
  -- The reason went away by itself.
  resolved_seq INTEGER
) STRICT;
CREATE INDEX attention_entity ON attention (entity_type, entity_id);

-- The ledger ------------------------------------------------------------------

CREATE TABLE usage_event (
  id TEXT PRIMARY KEY NOT NULL,
  ts INTEGER NOT NULL,
  source TEXT NOT NULL CHECK (source IN ('chat', 'coding')),
  kind TEXT NOT NULL CHECK (kind IN ('response', 'limit_snapshot')),
  -- What the call was for: a reply, a recap, a key test and so on.
  purpose TEXT,
  session_id TEXT REFERENCES session (id),
  burst_id TEXT REFERENCES burst (id),
  -- The message the call produced. An agent can speak twice in one burst, so
  -- the burst and the agent do not say which.
  message_id TEXT REFERENCES message (id),
  coding_run_id TEXT REFERENCES coding_run (id),
  tool_session_id TEXT,
  agent_id TEXT REFERENCES agent (id),
  provider TEXT,
  model TEXT,
  input_tokens INTEGER,
  output_tokens INTEGER,
  cache_read_tokens INTEGER,
  cache_write_tokens INTEGER,
  -- NULL when unknown, never 0.
  cost_micro_usd INTEGER,
  cost_basis TEXT NOT NULL
    CHECK (cost_basis IN ('measured', 'estimated', 'subscription_equivalent', 'unknown')),
  seq INTEGER NOT NULL,
  CHECK ((cost_basis = 'unknown') = (cost_micro_usd IS NULL))
) STRICT;
CREATE INDEX usage_event_ts ON usage_event (ts);
CREATE INDEX usage_event_session ON usage_event (session_id);
CREATE INDEX usage_event_burst ON usage_event (burst_id);
CREATE INDEX usage_event_coding_run ON usage_event (coding_run_id);

-- Settings --------------------------------------------------------------------

-- `value` is a number or a name from the engine's registry. Free text (the
-- folder that holds workspaces, for example) goes through value_content_id.
CREATE TABLE setting (
  key TEXT PRIMARY KEY NOT NULL,
  value ANY,
  value_content_id TEXT,
  updated_seq INTEGER NOT NULL,
  CHECK (value IS NULL OR value_content_id IS NULL)
) STRICT;

CREATE TABLE setting_change (
  id TEXT PRIMARY KEY NOT NULL,
  key TEXT NOT NULL,
  old_value ANY,
  old_content_id TEXT,
  new_value ANY,
  new_content_id TEXT,
  actor TEXT NOT NULL
    CHECK (actor IN ('user', 'assistant', 'mcp', 'agent', 'hook', 'system')),
  seq INTEGER NOT NULL,
  undone_seq INTEGER,
  CHECK (old_value IS NULL OR old_content_id IS NULL),
  CHECK (new_value IS NULL OR new_content_id IS NULL)
) STRICT;
CREATE INDEX setting_change_key ON setting_change (key, seq);

-- Review comments -------------------------------------------------------------

CREATE TABLE review_comment (
  id TEXT PRIMARY KEY NOT NULL,
  workspace_id TEXT REFERENCES workspace (id),
  build_worktree_id TEXT REFERENCES build_worktree (id),
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  run_id TEXT REFERENCES coding_run (id),
  state TEXT NOT NULL CHECK (state IN ('draft', 'queued', 'sent', 'answered', 'done')),
  anchor_status TEXT NOT NULL CHECK (anchor_status IN ('current', 'changed', 'file_missing')),
  -- JSON with a version number: path, side, start and end line, the file's
  -- blob id and the head commit.
  anchor_content_id TEXT NOT NULL,
  quote_content_id TEXT NOT NULL,
  body_content_id TEXT NOT NULL,
  created_seq INTEGER NOT NULL,
  CHECK ((workspace_id IS NULL) <> (build_worktree_id IS NULL))
) STRICT;
CREATE INDEX review_comment_workspace ON review_comment (workspace_id);
CREATE INDEX review_comment_build_worktree ON review_comment (build_worktree_id);

CREATE TABLE review_send (
  id TEXT PRIMARY KEY NOT NULL,
  source TEXT NOT NULL DEFAULT 'comments' CHECK (source IN ('comments', 'note')),
  target_kind TEXT NOT NULL CHECK (target_kind IN ('chat', 'coding')),
  sent_via TEXT NOT NULL CHECK (sent_via IN ('argv', 'chat', 'copied')),
  session_id TEXT REFERENCES session (id),
  thread_id TEXT REFERENCES thread (id),
  run_id TEXT REFERENCES coding_run (id),
  state TEXT NOT NULL CHECK (state IN ('queued', 'sent', 'cancelled', 'returned_to_draft')),
  rendered_content_id TEXT NOT NULL,
  message_content_id TEXT,
  brief_content_id TEXT,
  created_seq INTEGER NOT NULL,
  sent_seq INTEGER,
  CHECK (state <> 'sent' OR sent_seq IS NOT NULL)
) STRICT;

CREATE TABLE review_send_comment (
  send_id TEXT NOT NULL REFERENCES review_send (id),
  comment_id TEXT NOT NULL REFERENCES review_comment (id),
  PRIMARY KEY (send_id, comment_id)
) STRICT;
CREATE INDEX review_send_comment_comment ON review_send_comment (comment_id);

-- The assistant and connected tools -------------------------------------------

-- Only programs signed by a known developer are remembered.
CREATE TABLE mcp_pairing (
  id TEXT PRIMARY KEY NOT NULL,
  team_id TEXT NOT NULL CHECK (team_id <> ''),
  signing_identifier TEXT NOT NULL CHECK (signing_identifier <> ''),
  name_content_id TEXT NOT NULL,
  tier TEXT NOT NULL CHECK (tier IN ('look', 'change')),
  project_scope TEXT NOT NULL CHECK (project_scope IN ('all', 'some')),
  state TEXT NOT NULL CHECK (state IN ('active', 'removed')),
  created_seq INTEGER NOT NULL,
  last_seen_seq INTEGER,
  removed_seq INTEGER,
  UNIQUE (team_id, signing_identifier),
  CHECK ((state = 'removed') = (removed_seq IS NOT NULL))
) STRICT;

CREATE TABLE mcp_pairing_project (
  pairing_id TEXT NOT NULL REFERENCES mcp_pairing (id),
  project_id TEXT NOT NULL REFERENCES project (id),
  PRIMARY KEY (pairing_id, project_id)
) STRICT;

CREATE TABLE mcp_attempt (
  id TEXT PRIMARY KEY NOT NULL,
  seq INTEGER NOT NULL,
  name_content_id TEXT NOT NULL,
  reason TEXT NOT NULL
    CHECK (reason IN ('no_connect_window', 'descendant', 'refused', 'expired', 'off'))
) STRICT;

CREATE TABLE assistant_action (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT REFERENCES session (id),
  principal TEXT NOT NULL CHECK (principal IN ('assistant', 'mcp')),
  pairing_id TEXT REFERENCES mcp_pairing (id),
  -- What a tool without a pairing called itself.
  connection_label_content_id TEXT,
  -- Random; an outside caller asks after its request with it.
  handle TEXT UNIQUE,
  -- Names from Goober's own list of tools, never what a caller sent.
  tool TEXT NOT NULL CHECK (tool <> '' AND tool NOT GLOB '*[^a-z_]*'),
  group_id TEXT NOT NULL CHECK (group_id <> '' AND group_id NOT GLOB '*[^a-z_]*'),
  tier TEXT NOT NULL CHECK (tier IN ('read', 'setting', 'card')),
  args_content_id TEXT NOT NULL,
  args_digest TEXT,
  state TEXT NOT NULL CHECK (state IN ('proposed', 'approved', 'executed', 'undone',
    'declined', 'expired', 'failed')),
  setting_change_id TEXT REFERENCES setting_change (id),
  result_content_id TEXT,
  result_count INTEGER,
  created_seq INTEGER NOT NULL,
  resolved_seq INTEGER,
  CHECK (principal <> 'mcp' OR pairing_id IS NOT NULL
    OR connection_label_content_id IS NOT NULL),
  -- What a read returned is never kept, only ids and a count.
  CHECK (tier <> 'read' OR result_content_id IS NULL)
) STRICT;
CREATE INDEX assistant_action_session ON assistant_action (session_id);
CREATE INDEX assistant_action_pairing ON assistant_action (pairing_id);

-- Bound to the arguments and to the card as it was drawn.
CREATE TABLE assistant_approval (
  id TEXT PRIMARY KEY NOT NULL,
  action_id TEXT NOT NULL UNIQUE REFERENCES assistant_action (id),
  args_content_id TEXT NOT NULL,
  args_digest TEXT,
  card_content_id TEXT NOT NULL,
  card_digest TEXT,
  state TEXT NOT NULL CHECK (state IN ('open', 'used', 'expired')),
  expires_at INTEGER NOT NULL,
  used_seq INTEGER,
  CHECK ((state = 'used') = (used_seq IS NOT NULL))
) STRICT;

-- Ids of what an action returned. The shape of an id is checked so that text
-- cannot be stored here.
CREATE TABLE assistant_action_ref (
  action_id TEXT NOT NULL REFERENCES assistant_action (id),
  kind TEXT NOT NULL CHECK (kind <> '' AND kind NOT GLOB '*[^a-z_]*'),
  ref_id TEXT NOT NULL CHECK (length(ref_id) = 26 AND ref_id NOT GLOB '*[^0-9A-Z]*'),
  PRIMARY KEY (action_id, kind, ref_id)
) STRICT;

-- Search ----------------------------------------------------------------------

-- An index over some of the text above. Not a projection: it is filled
-- beside the events, and can be rebuilt from the projections. A purge removes
-- every row whose title or body came from the purged text.
CREATE TABLE search_doc (
  -- Also the rowid in search_fts.
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,
  ref_id TEXT NOT NULL,
  scope_id TEXT,
  title_content_id TEXT,
  body_content_id TEXT,
  updated_seq INTEGER NOT NULL,
  UNIQUE (kind, ref_id),
  -- A file's path has no content row; it goes when its workspace goes.
  CHECK (title_content_id IS NOT NULL OR body_content_id IS NOT NULL OR kind = 'file'),
  -- A file's ref_id is its workspace's id, a slash and its path, so that the
  -- same path in two workspaces is two documents.
  CHECK (kind <> 'file' OR (scope_id IS NOT NULL
    AND substr(ref_id, 1, length(scope_id) + 1) = scope_id || '/'))
) STRICT;
CREATE INDEX search_doc_scope ON search_doc (scope_id);
CREATE INDEX search_doc_title ON search_doc (title_content_id);
CREATE INDEX search_doc_body ON search_doc (body_content_id);

-- Keeps no copy of the text, only which words are in which document.
CREATE VIRTUAL TABLE search_fts USING fts5 (
  title, body,
  tokenize = 'unicode61 remove_diacritics 2',
  prefix = '2 3 4',
  content = '',
  contentless_delete = 1
);

INSERT INTO content_copy (table_name, column_name, content_column, form) VALUES
  ('agent', 'handle', 'handle_content_id', 'text'),
  ('project', 'name', 'name_content_id', 'text'),
  ('repository', 'git_common_dir', 'git_common_dir_content_id', 'text'),
  ('repository', 'main_path', 'main_path_content_id', 'text'),
  ('repository', 'default_base_ref', 'default_base_ref_content_id', 'text'),
  ('workspace', 'base_ref', 'base_ref_content_id', 'text'),
  ('workspace', 'path', 'path_content_id', 'text'),
  ('workspace', 'branch', 'branch_content_id', 'text'),
  ('build_worktree', 'base_ref', 'base_ref_content_id', 'text'),
  ('build_worktree', 'path', 'path_content_id', 'text'),
  ('build_worktree', 'branch', 'branch_content_id', 'text'),
  ('coding_run', 'cwd', 'cwd_content_id', 'text'),
  ('terminal', 'cwd', 'cwd_content_id', 'text'),
  ('message', 'purged', 'body_content_id', 'purged'),
  ('assistant_action', 'args_digest', 'args_content_id', 'sha256'),
  ('assistant_approval', 'args_digest', 'args_content_id', 'sha256'),
  ('assistant_approval', 'card_digest', 'card_content_id', 'sha256');
