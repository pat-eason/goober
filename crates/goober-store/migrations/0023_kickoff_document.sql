-- What stood in the text that a coding tool was started with, so that all of it can be
-- put together again to the letter.

-- The plan document that was its brief, and in which version. A version never changes,
-- so there is no copy of its text: whoever deletes the document has deleted it here as
-- well. NULL for a brief that is a text of its own, and for none.
ALTER TABLE task_kickoff ADD COLUMN document_id TEXT REFERENCES plan_document (id);
ALTER TABLE task_kickoff ADD COLUMN document_version INTEGER
  CHECK ((document_version IS NULL) = (document_id IS NULL));
CREATE INDEX task_kickoff_document ON task_kickoff (document_id, document_version)
  WHERE document_id IS NOT NULL;

-- Where it stood among the decisions, counted from 1. NULL for a run from before this.
ALTER TABLE decision_asked ADD COLUMN place INTEGER CHECK (place > 0);

CREATE TRIGGER task_kickoff_has_a_document_of_its_project BEFORE INSERT ON task_kickoff
WHEN NEW.document_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM plan_document AS d
    JOIN coding_run AS r ON r.project_id = d.project_id
    JOIN plan_document_version AS v ON v.document_id = d.id
  WHERE d.id = NEW.document_id AND r.id = NEW.coding_run_id
    AND v.version = NEW.document_version)
BEGIN SELECT RAISE(ABORT, 'a run is given a version of a document of its project'); END;
CREATE TRIGGER task_kickoff_keeps_its_document
BEFORE UPDATE OF document_id, document_version ON task_kickoff
WHEN OLD.document_id IS NOT NEW.document_id
  OR OLD.document_version IS NOT NEW.document_version
BEGIN SELECT RAISE(ABORT, 'what a run was given never changes'); END;
