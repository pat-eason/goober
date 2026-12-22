// What has to be there before an agent can answer for the first time, and what of
// it is. It knows ids and states only. What things are called is looked up where
// they are shown.

import type { SpendLimits } from "@goober/protocol";
import { bothChosen } from "../settings/limits-first.ts";
import type { Provider } from "../settings/providers.ts";

export type StepId = "limits" | "project" | "model" | "agent";

/**
 * - `done`: it is there.
 * - `next`: the one thing to do now. At most one is.
 * - `later`: it comes after that.
 */
export type StepState = "done" | "next" | "later";

export interface Step {
  id: StepId;
  state: StepState;
}

/** What the engine has. */
export interface There {
  limits: SpendLimits | undefined;
  /** The id of the project that a session would start in. */
  project: string | undefined;
  /** Who can be asked: there is a key, or a LiteLLM with a model. */
  providers: readonly Provider[];
  /** The ids of the agents that can answer. */
  agents: readonly string[];
}

/** An agent joins the channel of the project, so the project comes before it. */
export function stepsOf(there: There): Step[] {
  const done: Record<StepId, boolean> = {
    limits: bothChosen(there.limits),
    project: there.project !== undefined,
    model: there.providers.length > 0,
    agent: there.agents.length > 0,
  };
  const all = Object.keys(done) as StepId[];
  const next = all.find((id) => !done[id]);
  return all.map((id) => ({
    id,
    state: done[id] ? "done" : id === next ? "next" : "later",
  }));
}

export const countDone = (steps: readonly Step[]): number =>
  steps.filter(({ state }) => state === "done").length;
