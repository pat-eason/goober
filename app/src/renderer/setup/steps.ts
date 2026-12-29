// What has to be there before an agent can answer for the first time, and what of
// it is. It knows ids and states only. What things are called is looked up where
// they are shown.

import { areChosen, type Limits, unitsOf } from "../nav/data/limits.ts";
import type { PlaceId } from "../providers/places.ts";

/**
 * In this order. It begins with what the work is about, and which limits there are
 * depends on where the models come from. The first agent is no step: Goober offers
 * one, and the user's first message makes it. See planner.ts.
 */
export const STEPS = ["project", "model", "limits"] as const;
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
}

export function stepsOf({ limits, project, places }: There): Step[] {
  const done: Record<StepId, boolean> = {
    project: project !== undefined,
    model: places.length > 0,
    // Somebody can have chosen what a key may cost before there is one.
    limits: areChosen(
      limits,
      places.length > 0 ? unitsOf(places) : ["dollars"],
    ),
  };
  const next = STEPS.find((id) => !done[id]);
  return STEPS.map((id) => ({
    id,
    state: done[id] ? "done" : id === next ? "next" : "later",
  }));
}

export const countDone = (steps: readonly Step[]): number =>
  steps.filter(({ state }) => state === "done").length;

/** How many there are of a kind, and how many of them can be used. */
export interface Count {
  all: number;
  open: number;
}

/**
 * Whether Goober is new to this user. It isn't once something has begun, and it
 * isn't for somebody who has put away all that they had: they know what they want
 * back, and the screen says where it is.
 */
export const isNew = (
  sessions: number,
  ...kinds: readonly Readonly<Count>[]
): boolean =>
  sessions === 0 && kinds.every(({ all, open }) => all === 0 || open > 0);

/** The step that has this address, if it is one. */
export function stepAt([screen, kind]: readonly string[]): StepId | undefined {
  switch (`${screen}/${kind}`) {
    case "projects/new-project":
      return "project";
    case "home/models":
      return "model";
    case "home/limits":
      return "limits";
    default:
      return undefined;
  }
}

/** "2 of 3". */
export const sayWhere = (id: StepId): string =>
  `${STEPS.indexOf(id) + 1} of ${STEPS.length}`;
