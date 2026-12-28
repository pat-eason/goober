-- Agents that read and write plan documents while they reply.

-- Whether an agent has the tools for that. Only the user turns it on, and it is
-- off for every agent until they do.
ALTER TABLE agent ADD COLUMN plan_documents INTEGER NOT NULL DEFAULT 0
  CHECK (plan_documents IN (0, 1));

-- That an agent was given the text of a document which has a mark: its writer had
-- read files or web pages before, or it is from a connected tool. Whoever reads it
-- has seen the same, and so has everybody who goes on from that reply. One row for
-- each reply and version, written before the request that takes the text along.
--
-- There is no text and no title in it. The row stays when the message or the
-- document is purged, because what was said after that is still there.
CREATE TABLE message_read_document (
  message_id TEXT NOT NULL REFERENCES message (id),
  document_id TEXT NOT NULL,
  version INTEGER NOT NULL,
  burst_id TEXT NOT NULL REFERENCES burst (id),
  -- What stood for the document at that time.
  mark_read_files INTEGER NOT NULL CHECK (mark_read_files IN (0, 1)),
  mark_read_web INTEGER NOT NULL CHECK (mark_read_web IN (0, 1)),
  mark_outside INTEGER NOT NULL CHECK (mark_outside IN (0, 1)),
  created_seq INTEGER NOT NULL,
  PRIMARY KEY (message_id, document_id, version),
  FOREIGN KEY (document_id, version) REFERENCES plan_document_version (document_id, version),
  CHECK (mark_read_files + mark_read_web + mark_outside > 0)
) STRICT;
CREATE INDEX message_read_document_burst ON message_read_document (burst_id, created_seq);
