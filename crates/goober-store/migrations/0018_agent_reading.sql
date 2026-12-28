-- Agents that read the files of a project.

-- Whether the agents of a project may read its files. What they read goes to
-- their providers, so nobody reads anything before the user was told of it.
-- That is also how it is for every project from before there was such a
-- question: the log has nothing to say about them.
ALTER TABLE project ADD COLUMN agent_reading TEXT NOT NULL DEFAULT 'not_told'
  CHECK (agent_reading IN ('not_told', 'on', 'off'));

-- Whether a model can use tools, as its last reply showed. Nobody knows of one
-- that is not in here.
CREATE TABLE model_tools (
  -- The provider. For a proxy of the user's it is the id of the text that has its
  -- address: another address is another place, and nothing here tells which.
  place TEXT NOT NULL,
  model TEXT NOT NULL,
  takes INTEGER NOT NULL CHECK (takes IN (0, 1)),
  updated_seq INTEGER NOT NULL,
  PRIMARY KEY (place, model)
) STRICT;

-- What an agent was given of the project's files for a reply, one row for each
-- request that had something new of them. No text of a file is ever stored. The
-- row stays when the message is purged, and only what `what_content_id` names
-- goes: which files and which lines.
CREATE TABLE message_read (
  message_id TEXT NOT NULL REFERENCES message (id),
  created_seq INTEGER NOT NULL,
  burst_id TEXT NOT NULL REFERENCES burst (id),
  -- How many different files and folders this reply has seen by now.
  files INTEGER NOT NULL CHECK (files >= 0),
  folders INTEGER NOT NULL CHECK (folders >= 0),
  what_content_id TEXT NOT NULL,
  PRIMARY KEY (message_id, created_seq),
  CHECK (files + folders > 0)
) STRICT;
CREATE INDEX message_read_burst ON message_read (burst_id, created_seq);

-- Whether private text was read before it was written, in the same burst.
ALTER TABLE task ADD COLUMN after_reading INTEGER NOT NULL DEFAULT 0
  CHECK (after_reading IN (0, 1));
ALTER TABLE decision ADD COLUMN after_reading INTEGER NOT NULL DEFAULT 0
  CHECK (after_reading IN (0, 1));

-- For a question in a reply that can take several requests: which reply, how many
-- files its agent has looked at, and the most that it costs to have the answer
-- now, with what the agent has. `question_reserve` is the most for all the rest
-- of the reply then.
ALTER TABLE burst ADD COLUMN question_message_id TEXT REFERENCES message (id);
ALTER TABLE burst ADD COLUMN question_files INTEGER;
ALTER TABLE burst ADD COLUMN question_answer INTEGER;
