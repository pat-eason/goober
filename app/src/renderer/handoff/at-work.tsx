// At the top of a plan: the coding tools that were handed it and are still there. What
// each one does is read from where its tab and "Your work" have it, so the three never
// say different things.

import type { CodingRun } from "@goober/protocol";
import { useMemo } from "react";
import { useNow } from "../drawer/pull-request/glance.ts";
import { useChanged } from "../inbox/after-run.tsx";
import { doing } from "../running/words.ts";
import { useMarks } from "../workarea/data/marks.ts";
import { thingOf } from "../workarea/layout/tree.ts";
import type { HandoffStep } from "../workarea/plan/parts.ts";
import { type AskedFor, useAtWork } from "./data/asked.ts";
import { showRun } from "./start.ts";
import { atWork, show } from "./words.ts";

export const AtWork: NonNullable<HandoffStep["AtWork"]> = ({
  session: { id },
}) => {
  const all = useAtWork(id);
  if (all === undefined || all.length === 0) return null;
  return (
    <ul className="handoff-at-work">
      {all.map(({ run, asked }) => (
        <One key={run.id} run={run} asked={asked} />
      ))}
    </ul>
  );
};

function One({ run, asked }: { run: CodingRun; asked: AskedFor }) {
  const { id, tool, state, project_id, session_id, created_at } = run;
  const now = useNow();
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
  const { tasks, document } = asked.kickoff;
  return (
    <li data-does={does}>
      {atWork({
        tool,
        does,
        tasks: tasks.length,
        hasDocument: document !== null,
        since: created_at,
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
