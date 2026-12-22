// Says when the user has a coding run in front of them. One that is finished,
// failed or broke off is on the list of what waits until they have looked at it,
// however they got there. Nothing is said to the run itself.

import { useCallback, useEffect, useSyncExternalStore } from "react";
import { call } from "../../shell/engine.ts";
import { readRuns, watchRuns } from "./runs.ts";

/** `isShown` while its terminal is on the screen. */
export function useSeen(id: string | null, isShown: boolean): void {
  const read = useCallback(() => readRuns().get(id ?? "")?.state, [id]);
  const state = useSyncExternalStore(watchRuns, read, read);
  // biome-ignore lint/correctness/useExhaustiveDependencies: what it ended with is seen as well.
  useEffect(() => {
    if (id === null || !isShown) return;
    const tell = () => {
      // In a window behind others nobody sees it.
      if (!document.hasFocus()) return;
      // It is still on the list then, and the next look says it again.
      call("coding_run.seen", { id }).catch(() => {});
    };
    tell();
    window.addEventListener("focus", tell);
    return () => window.removeEventListener("focus", tell);
  }, [id, isShown, state]);
}
