// Whether agents can answer with the user's Claude plan. The coding tool of its
// makers has the sign-in, and only the engine asks the tool about it. The app
// hears whether it is there and how it pays, and nothing about whose plan it is.

import { useEffect } from "react";
import { create } from "zustand";
import type { KnownMethod } from "../../preload/calls.ts";
import { call, useEngineStatus } from "../shell/engine.ts";

/** The answer of `claude_plan.state`. */
export interface ClaudePlanState {
  /**
   * - `refused`: it isn't what its makers have made, or isn't safe to start.
   * - `silent`: it didn't answer in time.
   */
  tool: "ready" | "missing" | "too_old" | "refused" | "silent";
  version: string | null;
  oldest: string | null;
  /** Null unless the tool is `ready`. */
  sign_in: "plan" | "none" | "key" | "other" | "unknown" | null;
  /** Null when it is a plan that the engine doesn't know by name. */
  plan: "pro" | "max" | "ultra" | "team" | "enterprise" | null;
}

const ASK = "claude_plan.state" as KnownMethod;

const ask = async (): Promise<ClaudePlanState> =>
  (await call(ASK, {})) as unknown as ClaudePlanState;

interface Look {
  /** What was found last. It stays until there is another answer. */
  found?: ClaudePlanState | "failed";
}

const useLook = create<Look>()(() => ({}));

/** Coming back to the window twice at once is one question. */
const SOON = 1_000;
let round = 0;
let isAsking = false;
let answered = 0;

/** Ask the tool. Resolves with what is known then. */
export async function lookForPlan(): Promise<Look["found"]> {
  const mine = ++round;
  isAsking = true;
  const found = await ask().catch(() => "failed" as const);
  if (mine !== round) return useLook.getState().found;
  isAsking = false;
  answered = Date.now();
  useLook.setState({ found });
  return found;
}

/**
 * What the tool says, on a screen that shows it. It is asked when the screen
 * opens and when the user comes back to the window: they may have signed in
 * somewhere else. Not at all before it is `needed`, because it starts a program.
 */
export function useClaudePlan(needed: boolean): Look["found"] {
  const connected = useEngineStatus().state === "connected";
  useEffect(() => {
    if (!connected || !needed) return;
    const again = () => {
      if (!isAsking && Date.now() - answered > SOON) void lookForPlan();
    };
    again();
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [connected, needed]);
  return useLook().found;
}
