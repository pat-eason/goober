// What has to be there before an agent can answer for the first time, and what of
// it is. It knows ids and states only. What things are called is looked up where
// they are shown.

import { areChosen, type Limits, unitsOf } from "../nav/data/limits.ts";
import type { PlaceId } from "../providers/places.ts";

/**
 * In this order. Which limits there are depends on where the models come from,
 * and an agent joins the channel of the project.
 */
export const STEPS = ["model", "limits", "project", "agent"] as const;
export type StepId = (typeof STEPS)[number];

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
  limits: Limits | undefined;
  /** The id of the project that a session would start in. */
  project: string | undefined;
  /** Where models can come from, and the user has chosen them. */
  places: readonly PlaceId[];
  /** The ids of the agents that can answer. */
  agents: readonly string[];
}

export function stepsOf({ limits, project, places, agents }: There): Step[] {
  const done: Record<StepId, boolean> = {
    model: places.length > 0,
    // Somebody can have chosen what a key may cost before there is one.
    limits: areChosen(
      limits,
      places.length > 0 ? unitsOf(places) : ["dollars"],
    ),
    project: project !== undefined,
    agent: agents.length > 0,
  };
  const next = STEPS.find((id) => !done[id]);
  return STEPS.map((id) => ({
    id,
    state: done[id] ? "done" : id === next ? "next" : "later",
  }));
}

export const countDone = (steps: readonly Step[]): number =>
  steps.filter(({ state }) => state === "done").length;

/** The step that has this address, if it is one. */
export function stepAt([screen, kind]: readonly string[]): StepId | undefined {
  switch (`${screen}/${kind}`) {
    case "home/models":
      return "model";
    case "home/limits":
      return "limits";
    case "projects/new-project":
      return "project";
    case "agents/new":
      return "agent";
    default:
      return undefined;
  }
}

/** "2 of 4". */
export const sayWhere = (id: StepId): string =>
  `${STEPS.indexOf(id) + 1} of ${STEPS.length}`;
