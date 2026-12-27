-- goober: rebuild projections
-- Requests that a monthly plan of the user's pays for. Nobody can say what one
-- of them costs, so they are counted and never have an amount.

-- The same table as before, but for what goes with an empty cost.
DROP TABLE usage_event;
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
  -- NULL when unknown or paid by a plan, never 0.
  cost_micro_usd INTEGER,
  cost_basis TEXT NOT NULL
    CHECK (cost_basis IN
      ('measured', 'estimated', 'subscription_equivalent', 'unknown', 'plan')),
  seq INTEGER NOT NULL,
  CHECK ((cost_basis IN ('unknown', 'plan')) = (cost_micro_usd IS NULL))
) STRICT;
CREATE INDEX usage_event_ts ON usage_event (ts);
CREATE INDEX usage_event_session ON usage_event (session_id);
CREATE INDEX usage_event_burst ON usage_event (burst_id);
CREATE INDEX usage_event_coding_run ON usage_event (coding_run_id);
CREATE INDEX usage_event_message ON usage_event (message_id);
CREATE INDEX usage_event_seq ON usage_event (seq);

-- A question about a plan counts requests: how many were sent, for this message
-- or today, how many there can be, and how many more a yes allows. It has no
-- amount of money.
ALTER TABLE burst ADD COLUMN question_requests INTEGER
  CHECK (question_requests IS NULL
    OR (question_reserve IS NULL AND question_spent IS NULL AND question_limit IS NULL));
ALTER TABLE burst ADD COLUMN question_requests_limit INTEGER;
ALTER TABLE burst ADD COLUMN question_requests_more INTEGER;
-- When the plan can be used again, in milliseconds since 1970. NULL when the
-- provider has not said so.
ALTER TABLE burst ADD COLUMN question_resets_at INTEGER;
