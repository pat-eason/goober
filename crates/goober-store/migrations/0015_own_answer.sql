-- goober: rebuild projections
-- An answer that the user writes to a question.

-- Whoever asks brings two to four answers. One that the user writes instead has
-- a fifth place, so that it takes nothing away from what was offered. All else is
-- as it was.
DROP TABLE decision_option;
CREATE TABLE decision_option (
  id TEXT PRIMARY KEY NOT NULL,
  decision_id TEXT NOT NULL REFERENCES decision (id),
  revision INTEGER NOT NULL,
  position INTEGER NOT NULL CHECK (position BETWEEN 1 AND 5),
  text_content_id TEXT NOT NULL,
  -- Who wrote it. A later revision has the same one for a text that it kept.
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

CREATE TRIGGER decision_option_is_fixed BEFORE UPDATE ON decision_option
BEGIN SELECT RAISE(ABORT, 'an answer is never changed'); END;
CREATE TRIGGER decision_option_in_order BEFORE INSERT ON decision_option
WHEN NEW.position > 1 AND NOT EXISTS (SELECT 1 FROM decision_option
  WHERE decision_id = NEW.decision_id AND revision = NEW.revision
    AND position = NEW.position - 1)
BEGIN SELECT RAISE(ABORT, 'answers are counted without a gap'); END;
