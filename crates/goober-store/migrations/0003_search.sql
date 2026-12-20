-- Purging one message should not make everybody wait until the whole index has
-- been written again. So the words of a document are taken out of the pages they
-- are in, which needs the text they were made from. That text is kept here,
-- beside the index.

-- Nothing has filled the index before this version. Whatever is in it all the
-- same comes back when the index is made again.
DROP TABLE search_fts;
DELETE FROM search_doc;

-- One row about the index as a whole.
CREATE TABLE search_state (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  -- A purge waits for the merges that SQLite has begun by itself.
  merging INTEGER NOT NULL CHECK (merging IN (0, 1)),
  -- The index is damaged. Nothing is written to it or taken out of it any more
  -- until it has been emptied.
  damaged INTEGER NOT NULL CHECK (damaged IN (0, 1))
) STRICT;
INSERT INTO search_state VALUES (1, 0, 0);

-- Which words are in which document. The text itself is not in it.
CREATE VIRTUAL TABLE search_fts USING fts5 (
  title, body,
  tokenize = 'unicode61 remove_diacritics 2',
  prefix = '2 3 4',
  content = ''
);
-- Taking out a document removes its words. Without this it would only add a mark
-- with the same words in it, and merging does not always remove those marks, not
-- even the command 'optimize'. This must never be turned off.
INSERT INTO search_fts (search_fts, rank) VALUES ('secure-delete', 1);
-- The command 'merge' goes on until there is nothing left to merge. With the
-- usual 4 it would stop while a merge is half done.
INSERT INTO search_fts (search_fts, rank) VALUES ('usermerge', 2);

-- What was indexed, to the letter, by the number of its document. It is shorter
-- than the text in `content`, or spelled in another way, and which way can change
-- with the version. Taking out other words than those that were put in would
-- leave some of them behind for good, so they are never worked out again.
-- Not in content_copy, because it goes with its words.
CREATE TABLE search_text (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  body TEXT NOT NULL
) STRICT;

-- The numbers of documents that are gone, and whose words are still to be taken
-- out. Nothing finds them any more.
CREATE TABLE search_gone (id INTEGER PRIMARY KEY) STRICT;

-- As long as there are words in the index, the text they were made from is there
-- too, and either belongs to a document or is listed as gone. Otherwise nobody
-- could say any more which words to look for, and a purge would be called
-- finished while they are there. These triggers hold whoever writes to the
-- tables. They do not move words themselves, because then SQLite would write the
-- index again for every single document. For the same reason they say FAIL and
-- not ABORT: a command that gets an error is undone as a whole in any case.
CREATE TRIGGER search_text_goes_after_its_words BEFORE DELETE ON search_text
WHEN EXISTS (SELECT 1 FROM search_fts_docsize WHERE id = OLD.id)
BEGIN SELECT RAISE(FAIL, 'the words go before the indexed text'); END;
CREATE TRIGGER search_text_stays_as_it_is BEFORE UPDATE ON search_text
BEGIN SELECT RAISE(FAIL, 'indexed text is replaced, not changed'); END;

CREATE TRIGGER search_doc_leaves_its_text AFTER DELETE ON search_doc
WHEN EXISTS (SELECT 1 FROM search_text WHERE id = OLD.id)
BEGIN INSERT INTO search_gone (id) VALUES (OLD.id); END;
CREATE TRIGGER search_doc_keeps_its_number BEFORE UPDATE OF id ON search_doc
BEGIN SELECT RAISE(FAIL, 'a search document keeps its number'); END;

CREATE TRIGGER search_gone_goes_last BEFORE DELETE ON search_gone
WHEN EXISTS (SELECT 1 FROM search_text WHERE id = OLD.id)
BEGIN SELECT RAISE(FAIL, 'the indexed text goes before its number'); END;

-- Of a damaged index nothing is kept, so there it is no matter.
CREATE TRIGGER content_goes_after_its_document BEFORE DELETE ON content
WHEN (SELECT damaged FROM search_state) = 0 AND (
  EXISTS (SELECT 1 FROM search_doc WHERE title_content_id = OLD.id)
  OR EXISTS (SELECT 1 FROM search_doc WHERE body_content_id = OLD.id))
BEGIN SELECT RAISE(FAIL, 'a text leaves the search index before it is deleted'); END;
