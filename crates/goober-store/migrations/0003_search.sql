-- Words without a document could not be found again by a purge, because a purge
-- goes by the document. So they go with it, whoever deletes it. The store takes
-- the words out first, and then there is nothing left to do here.
CREATE TRIGGER search_doc_takes_its_words AFTER DELETE ON search_doc
WHEN EXISTS (SELECT 1 FROM search_fts_docsize WHERE id = OLD.id)
BEGIN DELETE FROM search_fts WHERE rowid = OLD.id; END;

-- A part of the index is written again when this much of it, in per cent, has
-- been deleted. With the usual 10 it would be ten times over while the whole
-- index is made again, and each time everybody waits. It makes no difference to
-- a purge, which writes all of it again in any case.
INSERT INTO search_fts (search_fts, rank) VALUES ('deletemerge', 50);
