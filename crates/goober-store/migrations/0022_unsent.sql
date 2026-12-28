-- What the user is still writing and has given to nobody yet: a message, a task, a
-- plan, the text of a handoff. It is here so that it is there again after Goober was
-- quit or has crashed.
--
-- It changes with every pause in typing, so no event tells of it and `content` has
-- none of it. This table is no projection: a rebuild leaves it alone, and
-- src/unsent.rs writes it.
CREATE TABLE unsent (
  -- What it is and what it is about, in the words of the app: a kind, and ids.
  name TEXT PRIMARY KEY NOT NULL
    CHECK (length(name) BETWEEN 1 AND 200 AND name NOT GLOB '*[^-A-Za-z0-9./]*'),
  text TEXT NOT NULL,
  -- So many bytes it has in an answer.
  size INTEGER NOT NULL CHECK (size > 0)
) STRICT;

-- It can be about something whose text is deleted for good, or have been begun with a
-- part of that. Then it goes in the same transaction. The app names both by their id,
-- in the name or in the text.
CREATE TRIGGER unsent_goes_with_a_purge AFTER INSERT ON events
WHEN NEW.kind LIKE '%.purged' AND length(NEW.entity_id) = 26
BEGIN
  DELETE FROM unsent
    WHERE instr(name, NEW.entity_id) > 0 OR instr(text, NEW.entity_id) > 0;
END;
