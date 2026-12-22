// What went wrong with a task. Some of it only this screen can say well, such as
// that the project is full, and how to go on from there.

import type { Project } from "@goober/protocol";
import { useEffect, useRef, useState } from "react";
import { plainName } from "../identifiers/names.tsx";
import { explainUndone, hasCode } from "../nav/data/problems.ts";
import { toast } from "../settings/parts/messages.ts";
import { Problem } from "../settings/parts/parts.tsx";
import { showView } from "../workarea/plan/view.ts";
import { listOf } from "./data/lists.ts";
import { REFUSED } from "./words.ts";

/** `undone` says what has not happened, such as "Not saved.". */
interface Failed {
  undone: string;
  error: unknown;
}

const textOf = ({ undone, error }: Failed, project: Project): string => {
  if (hasCode(error, "task_limit")) {
    const all = listOf(project.id).now()?.value.tasks.length ?? 0;
    return REFUSED.limit(undone, plainName(project.name), all).trim();
  }
  if (hasCode(error, "session_not_open"))
    return `${undone} ${REFUSED.closed}`.trim();
  return explainUndone(undone, error);
};

/**
 * Carry something out, one at a time, and keep what went wrong. If the user has
 * gone elsewhere by then, it goes after them.
 */
export function useDoing(project: Project) {
  const [failed, setFailed] = useState<Failed>();
  const [busy, setBusy] = useState(false);
  const isThere = useRef(false);
  const isRunning = useRef(false);
  useEffect(() => {
    isThere.current = true;
    return () => {
      isThere.current = false;
    };
  }, []);
  return {
    failed,
    busy,
    forget: () => setFailed(undefined),
    /** True when it was done. */
    async run(job: () => Promise<unknown>, undone = ""): Promise<boolean> {
      if (isRunning.current) return false;
      isRunning.current = true;
      setBusy(true);
      setFailed(undefined);
      try {
        await job();
        return true;
      } catch (error) {
        const failed = { undone, error };
        if (isThere.current) setFailed(failed);
        else toast({ text: textOf(failed, project) });
        return false;
      } finally {
        isRunning.current = false;
        setBusy(false);
      }
    },
  };
}

export type Doing = ReturnType<typeof useDoing>;

export function Trouble({
  of: failed,
  project,
  session,
}: {
  of: Failed | undefined;
  project: Project;
  /** In whose tab it is. Undefined where everything is on the page already. */
  session: string | undefined;
}) {
  if (failed === undefined) return null;
  return (
    <div className="task-trouble">
      <Problem>{textOf(failed, project)}</Problem>
      {session !== undefined && hasCode(failed.error, "task_limit") && (
        <button
          type="button"
          className="plan-link"
          onClick={() => showView(session, "everything")}
        >
          {REFUSED.everything}
        </button>
      )}
    </div>
  );
}
