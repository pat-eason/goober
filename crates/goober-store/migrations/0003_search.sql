-- Purging one message should not make everybody wait until the whole index has
-- been written again. So the words of a document are taken out of the pages they
-- are in, which needs the text they were made from. That text is kept here,
-- beside the index, and nothing but the triggers below moves words in and out.

-- Nothing has filled the index before this version. Whatever is in it all the
-- same comes back when the index is made again.
DROP TABLE search_fts;
DELETE FROM search_doc;

-- One row: what is left to do in the index.
CREATE TABLE search_state (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  -- Documents were removed by only marking them, so the index still has their
  -- words. The next purge takes them out.
  leftovers INTEGER NOT NULL CHECK (leftovers IN (0, 1)),
  -- How far a purge is. It is finished when there is nothing left to do.
  --   begin: all of the index has to be written again
  --   merge: that, or what SQLite began by itself, has to come to its end
  cleaning TEXT NOT NULL CHECK (cleaning IN ('no', 'begin', 'merge')),
  -- The index is damaged. Nothing is written to it or taken out of it any more
  -- until it has been emptied.
  damaged INTEGER NOT NULL CHECK (damaged IN (0, 1))
) STRICT;
INSERT INTO search_state VALUES (1, 0, 'no', 0);

-- Which words are in which document. The text itself is not in it.
CREATE VIRTUAL TABLE search_fts USING fts5 (
  title, body,
  tokenize = 'unicode61 remove_diacritics 2',
  prefix = '2 3 4',
  content = ''
);
-- Taking out a document removes its words instead of adding a mark.
INSERT INTO search_fts (search_fts, rank) VALUES ('secure-delete', 1);
-- The command 'merge' goes on until there is nothing left to merge. With the
-- usual 4 it would stop while a merge is half done.
INSERT INTO search_fts (search_fts, rank) VALUES ('usermerge', 2);

-- What was indexed, to the letter, for each row of search_doc. It is shorter
-- than the text in `content`, or spelled in another way, and which way can change
-- with the version. Taking out other words than those that were put in would
-- leave some of them behind for good, so they are never worked out again.
-- Not in content_copy, because it goes with its document.
CREATE TABLE search_text (
  id INTEGER PRIMARY KEY,
  title TEXT NOT NULL,
  body TEXT NOT NULL
) STRICT;

CREATE TRIGGER search_text_adds_its_words AFTER INSERT ON search_text
BEGIN
  INSERT INTO search_fts (rowid, title, body) VALUES (NEW.id, NEW.title, NEW.body);
END;
CREATE TRIGGER search_text_takes_its_words AFTER DELETE ON search_text
WHEN (SELECT damaged FROM search_state) = 0
BEGIN
  INSERT INTO search_fts (search_fts, rowid, title, body)
  VALUES ('delete', OLD.id, OLD.title, OLD.body);
END;
CREATE TRIGGER search_text_stays_as_it_is BEFORE UPDATE ON search_text
BEGIN SELECT RAISE(ABORT, 'indexed text is replaced, not changed'); END;

CREATE TRIGGER search_doc_takes_its_text AFTER DELETE ON search_doc
BEGIN DELETE FROM search_text WHERE id = OLD.id; END;
CREATE TRIGGER search_doc_keeps_its_number BEFORE UPDATE OF id ON search_doc
BEGIN SELECT RAISE(ABORT, 'a search document keeps its number'); END;

-- A purge that forgot the index would say it is finished while the words are
-- still there. Of a damaged index nothing is kept, so there it is no matter.
CREATE TRIGGER content_leaves_the_index_first BEFORE DELETE ON content
WHEN (SELECT damaged FROM search_state) = 0 AND (
  EXISTS (SELECT 1 FROM search_doc WHERE title_content_id = OLD.id)
  OR EXISTS (SELECT 1 FROM search_doc WHERE body_content_id = OLD.id))
BEGIN SELECT RAISE(ABORT, 'a text leaves the search index before it is deleted'); END;
