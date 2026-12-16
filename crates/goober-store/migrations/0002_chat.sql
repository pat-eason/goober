-- What the chat service keeps beyond the core schema.

-- How a reply ended, unless the model was simply done: 'max_tokens', 'stopped',
-- 'rate_limited' and so on. A name of Goober's own, never a provider's words.
ALTER TABLE message ADD COLUMN end_code TEXT
  CHECK (end_code <> '' AND end_code NOT GLOB '*[^a-z_]*');
-- The HTTP status that came with it.
ALTER TABLE message ADD COLUMN end_status INTEGER;
-- When the provider will take another request, in milliseconds since 1970.
ALTER TABLE message ADD COLUMN retry_at INTEGER;
-- About how long the conversation was that the agent was shown, and how long it
-- can be. The second is NULL for a model nobody knows.
ALTER TABLE message ADD COLUMN context_tokens INTEGER;
ALTER TABLE message ADD COLUMN context_window INTEGER;
-- What a message from the app is about. The body of a 'profile' note is the
-- profile's own text and not a copy of it, so it is not deleted with the
-- message.
ALTER TABLE message ADD COLUMN note TEXT CHECK (note IN ('profile', 'halted'));

-- Who a message is for, when that was chosen and not written into it. A message
-- without a row here goes to whoever it mentions.
CREATE TABLE message_recipient (
  message_id TEXT NOT NULL REFERENCES message (id),
  agent_id TEXT NOT NULL REFERENCES agent (id),
  position INTEGER NOT NULL,
  PRIMARY KEY (message_id, agent_id)
) STRICT;

-- What a burst in the state 'waiting' waits for. `question_seq` is the event
-- that asked and serves as the question's id, so that an answer to an earlier
-- one is recognised. Amounts are in millionths of a US dollar.
ALTER TABLE burst ADD COLUMN question_seq INTEGER;
ALTER TABLE burst ADD COLUMN question_code TEXT
  CHECK (question_code <> '' AND question_code NOT GLOB '*[^a-z_]*');
ALTER TABLE burst ADD COLUMN question_reason TEXT
  CHECK (question_reason IN ('limit', 'overrun', 'unpriced'));
ALTER TABLE burst ADD COLUMN question_agent_id TEXT REFERENCES agent (id);
ALTER TABLE burst ADD COLUMN question_reserve INTEGER;
ALTER TABLE burst ADD COLUMN question_spent INTEGER;
ALTER TABLE burst ADD COLUMN question_limit INTEGER;

-- Prices the user entered, in millionths of a US dollar per million tokens.
CREATE TABLE model_price (
  provider TEXT NOT NULL,
  model TEXT NOT NULL,
  input INTEGER NOT NULL,
  cache_read INTEGER NOT NULL,
  cache_write INTEGER NOT NULL,
  output INTEGER NOT NULL,
  updated_seq INTEGER NOT NULL,
  PRIMARY KEY (provider, model)
) STRICT;

-- The days that the daily limit counts in. What was spent on a day is the cost
-- of every call after its `start_seq` and before that of the next one. So a day
-- begins once, and neither a clock that is set back nor another time zone can
-- take anything out of it.
CREATE TABLE spend_day (
  start_seq INTEGER PRIMARY KEY,
  -- The calendar day where the user was, counted from 1 January 1970.
  day INTEGER NOT NULL
) STRICT;

CREATE INDEX usage_event_message ON usage_event (message_id);
CREATE INDEX usage_event_seq ON usage_event (seq);
