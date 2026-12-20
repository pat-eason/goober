-- The id that the app gave a message of the user's when it sent it. A message
-- that is sent again with the same id in the same session is not stored again,
-- so one whose answer was lost can be sent once more without a second copy.
-- It is an id and never text: ASCII letters, digits and '-'.
ALTER TABLE message ADD COLUMN client_id TEXT
  CHECK (client_id IS NULL OR (length(client_id) BETWEEN 1 AND 64
    AND client_id NOT GLOB '*[^-A-Za-z0-9]*'));

-- One message for each id in a session. The engine looks first, in the same
-- transaction; this is the last word if it ever did not.
CREATE UNIQUE INDEX message_client ON message (session_id, client_id)
  WHERE client_id IS NOT NULL;
