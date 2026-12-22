-- Every session has its own plan, and a build gets the plan of one session.

-- In whose plan the task is. The user can move it, so this is not where it came
-- from: that is `session_id`, and it never changes. NULL when it is in no
-- session's plan.
ALTER TABLE task ADD COLUMN plan_session_id TEXT REFERENCES session (id);
CREATE INDEX task_plan ON task (plan_session_id, state, position);

-- Whose plan was confirmed. NULL only for one from before there were such
-- plans, and none of those can start anything any more.
ALTER TABLE task_confirmation ADD COLUMN session_id TEXT REFERENCES session (id);

-- A task that came up in a session is in the plan of that session. Not when
-- what was said there was deleted since: such a task is in no plan.
UPDATE task SET plan_session_id = session_id
WHERE session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM events AS e
  WHERE e.entity_type = 'session' AND e.entity_id = task.session_id
    AND e.kind = 'session.purged' AND e.seq > task.created_seq);

-- The log has to say the same, or the next rebuild would lose it. The id is as
-- long as any other and uses the same letters, but there is no time in it.
INSERT INTO events (id, ts, actor, kind, entity_type, entity_id, payload, v)
SELECT '0' || substr(hex(randomblob(13)), 2), CAST(unixepoch('subsec') * 1000 AS INTEGER),
  'system', 'task.moved', 'task', id,
  json_object(
    'data', json_object('project_id', project_id, 'from_session', NULL,
      'to_session', plan_session_id),
    'rows', json_array(json_object('op', 'update', 'table', 'task',
      'key', json_object('id', id), 'set', json_object('plan_session_id', plan_session_id)))),
  1
FROM task WHERE plan_session_id IS NOT NULL ORDER BY created_seq, number;

CREATE TRIGGER task_starts_in_a_plan_of_its_project BEFORE INSERT ON task
WHEN NEW.plan_session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
  WHERE id = NEW.plan_session_id AND project_id = NEW.project_id)
BEGIN SELECT RAISE(ABORT, 'a task is in a plan of its project'); END;
CREATE TRIGGER task_moves_to_a_plan_of_its_project BEFORE UPDATE OF plan_session_id ON task
WHEN NEW.plan_session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
  WHERE id = NEW.plan_session_id AND project_id = NEW.project_id)
BEGIN SELECT RAISE(ABORT, 'a task is in a plan of its project'); END;

CREATE TRIGGER task_confirmation_of_its_project BEFORE INSERT ON task_confirmation
WHEN NEW.session_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM session
  WHERE id = NEW.session_id AND project_id = NEW.project_id)
BEGIN SELECT RAISE(ABORT, 'a confirmation is of a session of its project'); END;
CREATE TRIGGER task_confirmation_stays_with_its_session
BEFORE UPDATE OF session_id ON task_confirmation
WHEN OLD.session_id IS NOT NEW.session_id
BEGIN SELECT RAISE(ABORT, 'a confirmation is of one session'); END;

-- What was confirmed was in that plan at that moment. A task can be moved later,
-- and then the engine does not start anything with the confirmation. These look
-- away from a confirmation without a session, because a rebuild makes those of
-- before again.
CREATE TRIGGER task_confirmation_item_in_its_plan BEFORE INSERT ON task_confirmation_item
WHEN EXISTS (SELECT 1 FROM task_confirmation AS c JOIN task AS t ON t.id = NEW.task_id
  WHERE c.id = NEW.confirmation_id AND c.session_id IS NOT NULL
    AND t.plan_session_id IS NOT c.session_id)
BEGIN SELECT RAISE(ABORT, 'a confirmation has tasks of one plan'); END;
CREATE TRIGGER task_confirmation_left_out_in_its_plan BEFORE INSERT ON task_confirmation_left_out
WHEN EXISTS (SELECT 1 FROM task_confirmation AS c JOIN task AS t ON t.id = NEW.task_id
  WHERE c.id = NEW.confirmation_id AND c.session_id IS NOT NULL
    AND t.plan_session_id IS NOT c.session_id)
BEGIN SELECT RAISE(ABORT, 'a confirmation has tasks of one plan'); END;
CREATE TRIGGER task_kickoff_in_its_session BEFORE INSERT ON task_kickoff
WHEN EXISTS (SELECT 1 FROM task_confirmation AS c JOIN coding_run AS r
    ON r.id = NEW.coding_run_id
  WHERE c.id = NEW.confirmation_id AND c.session_id IS NOT NULL
    AND r.session_id IS NOT c.session_id)
BEGIN SELECT RAISE(ABORT, 'a run starts with a confirmation of its session'); END;
