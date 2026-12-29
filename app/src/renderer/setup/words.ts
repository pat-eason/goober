// What each step before the first answer is called, what it is once it is done, and
// where it is done and changed.

import { plainName } from "../identifiers/names.tsx";
import { type Limits, pairOf, type Unit, unitsOf } from "../nav/data/limits.ts";
import { readAll, useOne } from "../nav/data/workspace.ts";
import { HOME, placeOf } from "../nav/places.ts";
import { sayPlaces } from "../providers/place-words.ts";
import { COUNTED } from "../settings/limit-units.ts";
import { addressOf } from "../shell/routes.ts";
import type { Setup } from "./data.ts";
import type { StepId } from "./steps.ts";

export type Open = Extract<Setup, { state: "open" }>;

const BACK = [HOME];

export const STEP_NAMES: Record<StepId, string> = {
  project: "Your code",
  model: "Models",
  limits: "Limits",
};

/** "Ask after $2 for one message, stop after $10 a day." */
function sayPair(limits: Limits, unit: Unit): string {
  const [asks, stops] = pairOf(limits, unit).map((limit) =>
    limit === null || limit === "off" ? undefined : COUNTED[unit].show(limit),
  );
  // An amount in dollars says by itself what it is.
  const what = unit === "requests" ? " requests" : "";
  if (asks && stops)
    return `Ask after ${asks}${what} for one message, stop after ${stops} a day.`;
  if (asks)
    return `Ask after ${asks}${what} for one message. Nothing stops the day.`;
  if (stops)
    return `Stop after ${stops}${what} a day. Goober doesn't ask before that.`;
  return COUNTED[unit].nothingStops;
}

const sayLimits = (
  limits: Limits | undefined,
  units: readonly Unit[],
): string =>
  limits ? units.map((unit) => sayPair(limits, unit)).join(" ") : "";

export interface Said {
  /** What it is, when it is done. */
  done: string;
  /** Where it can be changed. */
  change: string;
}

/** Where a step is done, with what is there at the moment. */
export function wayTo(step: StepId): string {
  if (step === "model") return placeOf.firstModels();
  if (step === "limits") return placeOf.firstLimits();
  // Something is there, and nothing can start in it.
  if (readAll("projects").size > 0) return placeOf.everything;
  const channels = [...readAll("channels").values()];
  const open = channels.filter(({ archived }) => !archived);
  return placeOf.newProjectFor(
    open.length === 1 ? open[0]?.id : undefined,
    BACK,
  );
}

/** What each step has come to. The names in it come from the mirror. */
export function useWords({ there, facts }: Open): Record<StepId, Said> {
  const project = useOne("projects", there.project ?? "");
  return {
    project: {
      done: project
        ? `${plainName(project.name)}, ${
            project.workspace.kind === "worktree"
              ? "with its own copy of the code on a new branch."
              : "in the folder that you chose."
          }`
        : "",
      change: placeOf.projectSettings(project?.id ?? ""),
    },
    model: {
      done: `${sayPlaces(facts, there.places)}.`,
      change: placeOf.addKey(undefined, BACK),
    },
    limits: {
      done: sayLimits(
        there.limits,
        there.places.length > 0 ? unitsOf(there.places) : ["dollars"],
      ),
      change: addressOf("settings", "limits"),
    },
  };
}
