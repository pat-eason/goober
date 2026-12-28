-- Comments on the lines of a file, and how they get to a coding tool or an agent.
-- The tables are from the start. No build before this one wrote to them.

-- The id that the app gave a comment when it stored it. One whose answer was lost
-- can be stored once more without a second copy. It is an id and never text.
ALTER TABLE review_comment ADD COLUMN client_id TEXT
  CHECK (client_id IS NULL OR (length(client_id) BETWEEN 1 AND 64
    AND client_id NOT GLOB '*[^-A-Za-z0-9]*'));
CREATE UNIQUE INDEX review_comment_client ON review_comment (client_id)
  WHERE client_id IS NOT NULL;

-- The last event that changed the comment. Whoever changes its text says which one
-- they have seen, so nobody writes over what another window has written.
ALTER TABLE review_comment ADD COLUMN updated_seq INTEGER NOT NULL DEFAULT 0;

-- What it was before the user said that it is done, so that they can take it back.
ALTER TABLE review_comment ADD COLUMN before_done TEXT
  CHECK (before_done IS NULL OR before_done IN ('draft', 'sent', 'answered'));

-- `anchor_status` is what was so when the comment was stored or sent. A file
-- changes without an event, so whoever shows a comment looks at the file.

-- The folder that a send is about. A note of the user's has no comment that would
-- say which one.
ALTER TABLE review_send ADD COLUMN workspace_id TEXT REFERENCES workspace (id);
ALTER TABLE review_send ADD COLUMN build_worktree_id TEXT REFERENCES build_worktree (id);
CREATE INDEX review_send_workspace ON review_send (workspace_id);
CREATE INDEX review_send_build_worktree ON review_send (build_worktree_id);
CREATE INDEX review_send_run ON review_send (run_id, state);

-- Why it still waits, or why it was not sent. One of the engine's own words.
ALTER TABLE review_send ADD COLUMN reason TEXT
  CHECK (reason IS NULL OR (length(reason) BETWEEN 1 AND 64
    AND reason NOT GLOB '*[^_a-z]*'));
ALTER TABLE review_send ADD COLUMN updated_seq INTEGER NOT NULL DEFAULT 0;
