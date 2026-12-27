// Whether agents can answer with the user's Claude plan. The coding tool of its
// makers has the sign-in, and only the engine asks the tool about it. The app
// hears whether it is there and how it pays, and nothing about whose plan it is.

import type { ClaudePlanState } from "@goober/protocol";
import { useEffect, useState, useSyncExternalStore } from "react";
import { create } from "zustand";
import type { KnownMethod } from "../../preload/calls.ts";
import { hasCode } from "../nav/data/problems.ts";
import { call, useEngineStatus } from "../shell/engine.ts";

const ask = async (): Promise<ClaudePlanState> =>
  (await call(
    "claude_plan.state" as KnownMethod,
    {},
  )) as unknown as ClaudePlanState;

/** Whether agents may use it. Only a click of the user's changes that. */
export const allowClaudePlan = (enabled: boolean): Promise<unknown> =>
  call("claude_plan.set_enabled" as KnownMethod, { enabled } as never);

interface Look {
  /**
   * What was found last. It stays until there is another answer. `absent` is an
   * engine that can't ask the tool.
   */
  found?: ClaudePlanState | "failed" | "absent";
  /** When that was. */
  at: number;
}

const useLook = create<Look>()(() => ({ at: 0 }));

/** Coming back to the window twice at once is one question. */
const SOON = 1_000;
let round = 0;
let isAsking = false;

/** Said by the engine, and by the app itself for what isn't in its own list. */
const hasNoSuchMethod = (error: unknown): boolean =>
  hasCode(error, "unknown_method") || hasCode(error, "bad_request");

/** Ask the tool. Resolves with what is known then. */
export async function lookForPlan(): Promise<Look["found"]> {
  const mine = ++round;
  isAsking = true;
  const found = await ask().catch((error) =>
    hasNoSuchMethod(error) ? "absent" : "failed",
  );
  if (mine !== round) return useLook.getState().found;
  isAsking = false;
  useLook.setState({ found, at: Date.now() });
  return found;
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
    const again = () => {
      const { at } = useLook.getState();
      const isOld = at < since || Date.now() - at > SOON;
      if (isOld && !isAsking) void lookForPlan();
    };
    again();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [connected, needed, since]);
  return useLook().found;
}

/** The same without asking. */
export const useClaudePlanFound = (): Look["found"] => useLook().found;

const isVisible = (): boolean => document.visibilityState === "visible";
function watchVisible(changed: () => void): () => void {
  document.addEventListener("visibilitychange", changed);
  return () => document.removeEventListener("visibilitychange", changed);
}

/**
 * The same, and only what was found since this is on the screen. What was there
 * earlier says nothing about a reply that couldn't be written after that. A line
 * can come while the window is hidden. Nobody is asked before the user sees it.
 */
export function useClaudePlanNow(needed: boolean): Look["found"] {
  const [since] = useState(Date.now);
  // Without a window, as in a test, nobody sees it.
  const isSeen = useSyncExternalStore(watchVisible, isVisible, () => false);
  const found = useClaudePlan(needed && isSeen, since);
  const { at } = useLook();
  return needed && at >= since ? found : undefined;
}
