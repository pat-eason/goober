// Whether agents can answer with the user's Claude plan. The coding tool of its
// makers has the sign-in, and only the engine asks the tool about it. The app
// hears whether it is there and how it pays, and nothing about whose plan it is.

import type { ClaudePlanState } from "@goober/protocol";
import { useEffect, useState, useSyncExternalStore } from "react";
import { create } from "zustand";
import { hasCode } from "../nav/data/problems.ts";
import { call, useEngineStatus } from "../shell/engine.ts";

interface Look {
  /**
   * What was found last. It stays until there is another answer. `absent` is an
   * engine that can't ask the tool.
   */
  found?: ClaudePlanState | "failed" | "absent";
  /** When that was asked. The user can sign in before the answer is there. */
  at: number;
}

const useLook = create<Look>()(() => ({ at: 0 }));

/** Coming back to the window twice at once is one question. */
const SOON = 1_000;
let askedAt = 0;
let looking = 0;

/** Ask the tool. Resolves with what is known then. */
export async function lookForPlan(): Promise<Look["found"]> {
  const at = Date.now();
  askedAt = at;
  looking += 1;
  const found = await call("claude_plan.state", {})
    .catch((error) => (hasCode(error, "unknown_method") ? "absent" : "failed"))
    .finally(() => {
      looking -= 1;
    });
  // The tool takes a moment, and a later question can be answered first.
  if (at >= useLook.getState().at) useLook.setState({ found, at });
  return useLook.getState().found;
}

/**
 * What the tool says, on a screen that shows it. It is asked when the screen
 * opens and when the user comes back to the window: they may have signed in
 * somewhere else. Not at all before it is `needed`, because it starts a program.
 * What was found before `since` is too old in any case.
 */
export function useClaudePlan(needed: boolean, since = 0): Look["found"] {
  const connected = useEngineStatus().state === "connected";
  useEffect(() => {
    if (!connected || !needed) return;
    const lookIf = (needsIt: boolean) => {
      if (askedAt < since || needsIt) void lookForPlan();
    };
    const again = () => lookIf(Date.now() - askedAt > SOON);
    // Several parts of a screen open at once. An answer that is there already can
    // be from before a reply that used up the plan, however short ago that was.
    lookIf(looking === 0);
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [connected, needed, since]);
  return useLook().found;
}

/** The same without asking. */
export const useClaudePlanFound = (): Look["found"] => useLook().found;
/** With when that was. */
export const useClaudePlanLook = (): Look => useLook();

const isVisible = (): boolean => document.visibilityState === "visible";
function watchVisible(changed: () => void): () => void {
  document.addEventListener("visibilitychange", changed);
  return () => document.removeEventListener("visibilitychange", changed);
}

/**
 * A line can come while the window is hidden, and nobody is asked before the user
 * sees it. Without a window, as in a test, nobody does.
 */
export const useIsSeen = (): boolean =>
  useSyncExternalStore(watchVisible, isVisible, () => false);

/**
 * The same, and only what was found since this is on the screen. What was there
 * earlier says nothing about a reply that couldn't be written after that.
 */
export function useClaudePlanNow(needed: boolean): Look["found"] {
  const [since] = useState(Date.now);
  const isSeen = useIsSeen();
  const found = useClaudePlan(needed && isSeen, since);
  const { at } = useLook();
  return needed && at >= since ? found : undefined;
}
