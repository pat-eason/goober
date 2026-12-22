-- What the user has put off in the decision inbox.
--
-- What waits is stored nowhere: the engine makes the list from the other tables
-- each time. Here is only which item is not wanted before when. That is ids,
-- numbers and times, and no text at all. No event tells of it, so these two
-- tables are no projections, a rebuild leaves them alone, and src/inbox.rs
-- writes them.

CREATE TABLE inbox_later (
  -- A word that is written in the engine's source.
  kind TEXT NOT NULL CHECK (length(kind) BETWEEN 1 AND 32 AND kind NOT GLOB '*[^a-z_]*'),
  -- What it is about. Empty for all of Goober.
  about TEXT NOT NULL
    CHECK (about = '' OR (length(about) = 26 AND about NOT GLOB '*[^0-9A-Z]*')),
  -- What the user has seen when they put it off: ids and numbers with dots in
  -- between. Another version of the same item is not put off.
  version TEXT NOT NULL
    CHECK (length(version) BETWEEN 1 AND 128 AND version NOT GLOB '*[^0-9A-Z.]*'),
  -- Milliseconds since 1970, UTC.
  put_off_ts INTEGER NOT NULL,
  -- NULL for one that comes back when it changes.
  until_ts INTEGER CHECK (until_ts > put_off_ts),
  PRIMARY KEY (kind, about)
) STRICT;

-- Runs that were over before there was an inbox are not news to anybody. This is
-- the last event before it, or zero.
CREATE TABLE inbox_start (
  only INTEGER PRIMARY KEY NOT NULL CHECK (only = 1),
  seq INTEGER NOT NULL
) STRICT;
INSERT INTO inbox_start SELECT 1, coalesce(max(seq), 0) FROM events;
