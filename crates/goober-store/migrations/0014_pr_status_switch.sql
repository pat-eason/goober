-- Whether Goober asks GitHub about the pull requests of a project.

-- Off until the user turns it on. That is also right for every project from
-- before there was such a switch, so the log has nothing to say about them.
ALTER TABLE project ADD COLUMN pr_status INTEGER NOT NULL DEFAULT 0
  CHECK (pr_status IN (0, 1));
