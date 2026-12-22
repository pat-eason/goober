// Says when the user has a coding run in front of them. One that is finished,
// failed or broke off is on the list of what waits until they have looked at it,
// however they got there. Nothing is said to the run itself.
//
// It has to be there for a moment. A session begins with the tab that was in
// front the last time and goes on to the one that was asked for, and in between
// nobody has seen anything.

import { useCallback, useEffect, useSyncExternalStore } from "react";
import { call } from "../../shell/engine.ts";
import { readRuns, watchRuns } from "./runs.ts";

const A_MOMENT_MS = 500;

/** `isShown` while its terminal is on the screen. */
export function useSeen(id: string | null, isShown: boolean): void {
  const read = useCallback(() => readRuns().get(id ?? "")?.state, [id]);
  const state = useSyncExternalStore(watchRuns, read, read);
  // biome-ignore lint/correctness/useExhaustiveDependencies: what it ended with is seen as well.
  useEffect(() => {
    if (id === null || !isShown) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        // In a window behind others nobody sees it.
        if (!document.hasFocus()) return;
        // It is still on the list then, and the next look says it again.
        call("coding_run.seen", { id }).catch(() => {});
      }, A_MOMENT_MS);
    };
    look();
    window.addEventListener("focus", look);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("focus", look);
    };
  }, [id, isShown, state]);
}
