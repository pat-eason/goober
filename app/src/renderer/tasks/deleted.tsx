// What becomes of the tasks that came from something that is about to be deleted
// for good. The engine counts them, and where there are none nothing is said. For
// a thread that ends the words are in data/ended.ts.

import type { CountTasks, TaskCounts } from "@goober/protocol";
import { type ReactNode, useCallback, useEffect, useRef } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { useOne } from "../nav/data/workspace.ts";
import { call } from "../shell/engine.ts";
import { useTasks } from "./data/lists.ts";
import { DELETED } from "./words.ts";

/**
 * How many there are, also when that changes while somebody looks at it.
 * `isAsking` until it is known or can't be, and nothing should be confirmed
 * before.
 */
export function useTaskCounts(
  of: CountTasks["of"],
  id: string,
  /** The session that it is in. */
  session: string,
) {
  const ask = useCallback(
    async (): Promise<TaskCounts> =>
      (await call("tasks.counts", { of, id })).value,
    [of, id],
  );
  const { answer, again } = useAnswer(ask);
  const list = useTasks(useOne("sessions", session)?.project_id ?? "");
  const seen = useRef(list);
  useEffect(() => {
    if (seen.current !== list) again();
    seen.current = list;
  }, [list, again]);
  return {
    isAsking: answer.state === "asking",
    counts: answer.state === "answered" ? answer.value : undefined,
    problem: answer.state === "failed" ? answer.problem : undefined,
  };
}

export function OfMessage({ counts }: { counts: TaskCounts }): ReactNode {
  const { accepted, waiting } = counts;
  if (accepted + waiting === 0) return null;
  return (
    <p>
      {accepted > 0 && DELETED.stay(accepted)}{" "}
      {waiting > 0 && DELETED.go(waiting)}
    </p>
  );
}

export function OfSession({ counts }: { counts: TaskCounts }): ReactNode {
  const { in_plan, waiting } = counts;
  if (in_plan + waiting === 0) return null;
  return (
    <p>
      {in_plan > 0 && DELETED.inPlan(in_plan)}{" "}
      {waiting > 0 && DELETED.waiting(waiting)}
    </p>
  );
}
