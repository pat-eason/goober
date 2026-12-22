// The session of a project that somebody goes on with. Everything that leads
// into a project without naming a session asks here, so that all of it leads to
// the same one.

import { newestFirst } from "../nav/data/arrange.ts";
import { readAll } from "../nav/data/workspace.ts";
import { call } from "../shell/engine.ts";

/** The open one that was used last. Undefined when none is open. */
export async function lastSessionOf(
  project: string,
): Promise<string | undefined> {
  const { session_id: last } = await call("work_layout.last", {
    project_id: project,
  }).catch(() => ({ session_id: null }));
  // Without an answer, or when none was ever shown, it is the newest one.
  const open = newestFirst(readAll("sessions").values()).filter(
    (each) => each.project_id === project && each.state === "open",
  );
  return (open.find(({ id }) => id === last) ?? open[0])?.id;
}
