-- The number of a terminal, by which it goes until the user gives it a name.

-- The engine chooses it once, when the terminal starts, and it never changes.
-- NULL for that of a coding run, and for one from before there were numbers that
-- nobody sees any more.
ALTER TABLE terminal ADD COLUMN number INTEGER
  CHECK (number IS NULL OR (number > 0 AND owner = 'shell'));

-- Before, the app counted the terminals of a project in the order in which they
-- were started. One that still has a tab keeps what stood there, so that no name
-- changes by itself, and no new terminal is called the same.
UPDATE terminal SET number = counted.number
FROM (SELECT t.id, row_number() OVER (PARTITION BY t.project_id ORDER BY e.ts, t.id) AS number
  FROM terminal AS t JOIN events AS e ON e.seq = t.created_seq
  WHERE t.owner = 'shell') AS counted
WHERE counted.id = terminal.id
  AND EXISTS (SELECT 1 FROM work_layout_ref WHERE kind = 'terminal' AND ref = terminal.id);

-- The log has to say the same, or the next rebuild would lose it. The id is as
-- long as any other and uses the same letters, but there is no time in it.
INSERT INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
SELECT '0' || substr(hex(randomblob(13)), 2), CAST(unixepoch('subsec') * 1000 AS INTEGER),
  'system', 'terminal.numbered', 'terminal', id,
  json_object(
    'data', json_object('number', number),
    'rows', json_array(json_object('op', 'update', 'table', 'terminal',
      'key', json_object('id', id), 'set', json_object('number', number)))),
  1
FROM terminal WHERE number IS NOT NULL ORDER BY created_seq;

-- Two terminals that run never have the same number, whatever the code does. The
-- others that keep theirs, those with a tab, are not known here.
CREATE UNIQUE INDEX terminal_number ON terminal (coalesce(project_id, ''), number)
WHERE state = 'running' AND number IS NOT NULL;
CREATE TRIGGER terminal_number_stays BEFORE UPDATE OF number ON terminal
WHEN OLD.number IS NOT NULL AND OLD.number IS NOT NEW.number
BEGIN SELECT RAISE(ABORT, 'the number of a terminal never changes'); END;
