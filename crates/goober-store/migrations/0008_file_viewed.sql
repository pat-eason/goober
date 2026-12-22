-- The files of a workspace that the user has marked as viewed. A mark is for
-- the contents that were seen. When the file has others, it does not count.
--
-- No path and no content is in here, only digests that src/viewed.rs makes of
-- them. No event tells of a mark, so this is no projection: a rebuild leaves it
-- alone, and whoever loses it has to look at the files again.
CREATE TABLE file_viewed (
  -- Of a workspace or a build worktree.
  workspace_id TEXT NOT NULL,
  path_digest TEXT NOT NULL
    CHECK (length(path_digest) = 64 AND path_digest NOT GLOB '*[^0-9a-f]*'),
  content_digest TEXT NOT NULL
    CHECK (length(content_digest) = 64 AND content_digest NOT GLOB '*[^0-9a-f]*'),
  -- The newest event when it was marked.
  seq INTEGER NOT NULL,
  PRIMARY KEY (workspace_id, path_digest)
) STRICT;

-- The marks go with the folder. One in the Trash can come back, and so can its
-- marks. A forgotten one never does. Purging a project forgets its folders.
CREATE TRIGGER workspace_viewed_goes AFTER UPDATE OF state ON workspace
WHEN NEW.state = 'forgotten'
BEGIN
  DELETE FROM file_viewed WHERE workspace_id = NEW.id;
END;
CREATE TRIGGER build_worktree_viewed_goes AFTER UPDATE OF state ON build_worktree
WHEN NEW.state = 'forgotten'
BEGIN
  DELETE FROM file_viewed WHERE workspace_id = NEW.id;
END;
