-- A coding tool that takes no session id from Goober is bound to the first one
-- that it reports. 1 when another one was reported later, so that nobody can
-- be sure which is the run's: no text is sent to it then. Null for every run
-- before this, which is right: none of them was bound in this way.
ALTER TABLE coding_run ADD COLUMN tool_session_changed INTEGER CHECK (tool_session_changed = 1);
