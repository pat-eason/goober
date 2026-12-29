// At the top of a plan: the coding tools that were handed it and are still there. What
// each one does is read from where its tab and "Your work" have it, so the three never
// say different things.

import { useMemo, useState } from "react";
import { useNow } from "../drawer/pull-request/glance.ts";
import { useChanged } from "../inbox/after-run.tsx";
import { doing } from "../running/words.ts";
import { useMarks } from "../workarea/data/marks.ts";
import { thingOf } from "../workarea/layout/tree.ts";
import type { HandoffStep } from "../workarea/plan/parts.ts";
import { type Build, useAtWork } from "./data/asked.ts";
import { showRun } from "./start.ts";
import { WaitsHere } from "./waiting.tsx";
import { atWork, show } from "./words.ts";

export const AtWork: NonNullable<HandoffStep["AtWork"]> = ({ session }) => {
  const all = useAtWork(session.id) ?? [];
  return (
    <ul className="handoff-at-work">
      <WaitsHere session={session} />
      {all.map((build) => (
        <One key={build.run.id} {...build} />
      ))}
    </ul>
  );
};

/** Whoever comes back to the plan later has seen it before. */
const NEW_MS = 5_000;

function One({ run, text, at }: Build) {
  const { id, tool, state, project_id, session_id } = run;
  const now = useNow();
  const [isNew] = useState(() => Date.now() - at < NEW_MS);
  const project = project_id ?? undefined;
  const thing = thingOf({ kind: "coding_run", ref: id });
  const place = useMemo(
    () => (session_id === null ? null : { session: session_id }),
    [session_id],
  );
  const here = useMarks(place, project);
  // Its tab can be closed, and what waits then is in no place.
  const nowhere = useMarks(null, project);
  const does = doing(state, here.get(thing) ?? nowhere.get(thing));
  const changed = useChanged({
    about: { run_id: id },
    project_id,
    since: run.changed_at,
  });
  const { tasks, document } = text.kickoff;
  return (
    <li data-does={does} data-new={isNew || undefined}>
      {atWork({
        tool,
        does,
        tasks: tasks.length,
        hasDocument: document !== null,
        since: at,
        now,
        changed,
      })}{" "}
      <button
        type="button"
        className="plan-link"
        onClick={() => void showRun(run)}
      >
        {show(tool)}
      </button>
    </li>
  );
}
