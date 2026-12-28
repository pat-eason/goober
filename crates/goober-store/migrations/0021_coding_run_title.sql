-- What a coding tool said last that it works on, for when its terminal is gone.
--
-- It is text from the tool, so it is content. There is one for each run: the one
-- before it is purged when another one comes. NULL for a tool that never said
-- anything of use.
ALTER TABLE coding_run ADD COLUMN title_content_id TEXT;
