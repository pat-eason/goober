// What becomes of the tasks that came from something that is about to be deleted
// for good. The engine counts them, and where there are none nothing is said.

import type { CountTasks, TaskCounts } from "@goober/protocol";
import { type ReactNode, useCallback } from "react";
import { useAnswer } from "../nav/data/answer.ts";
import { call } from "../shell/engine.ts";
import { DELETED } from "./words.ts";

/**
 * How many there are. `isAsking` until that is known or can't be, and nothing
 * should be confirmed before.
 */
export function useTaskCounts(of: "message" | "session", id: string) {
  const ask = useCallback(async (): Promise<TaskCounts> => {
    const params: CountTasks = { of, id };
    return (await call("tasks.counts", params)).value;
  }, [of, id]);
  const { answer } = useAnswer(ask);
  return {
    isAsking: answer.state === "asking",
    counts: answer.state === "answered" ? answer.value : undefined,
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
