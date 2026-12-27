// What each step before the first answer says, before and after it is done, and
// where it is done.

import { plainName } from "../identifiers/names.tsx";
import { type Limits, pairOf, type Unit, unitsOf } from "../nav/data/limits.ts";
import { useAll } from "../nav/data/workspace.ts";
import { HOME, placeOf } from "../nav/places.ts";
import { modelName } from "../providers/model-names.ts";
import { useKnownModels } from "../providers/offer.ts";
import { sayPlaces } from "../providers/place-words.ts";
import { COUNTED } from "../settings/limit-units.ts";
import { PROVIDERS } from "../settings/providers.ts";
import { addressOf } from "../shell/routes.ts";
import { PLAN_NAMES } from "../tools/names.ts";
import type { Setup } from "./data.ts";
import type { StepId } from "./steps.ts";

export type Open = Extract<Setup, { state: "open" }>;

const list = new Intl.ListFormat("en");
const BACK = [HOME];

export const STEP_NAMES: Record<StepId, string> = {
  model: "Models",
  limits: "Limits",
  project: "A project",
  agent: "An agent",
};

/** "Ask at $2, stop at $10 a day." */
function sayPair(limits: Limits, unit: Unit): string {
  const [asks, stops] = pairOf(limits, unit).map((limit) =>
    limit === null || limit === "off" ? undefined : COUNTED[unit].show(limit),
  );
  if (unit === "requests") {
    if (asks && stops)
      return `Ask after ${asks} requests for one message, stop after ${stops} a day.`;
    if (asks)
      return `Ask after ${asks} requests for one message. Nothing stops the day.`;
    if (stops)
      return `Stop after ${stops} requests a day. Goober doesn't ask before that.`;
    return COUNTED.requests.nothingStops;
  }
  if (asks && stops) return `Ask at ${asks}, stop at ${stops} a day.`;
  if (asks) return `Ask at ${asks}. Nothing stops the day.`;
  if (stops) return `Stop at ${stops} a day. Goober doesn't ask before that.`;
  return "Both are off, so nothing stops spending.";
}

export const sayLimits = (
  limits: Limits | undefined,
  units: readonly Unit[],
): string =>
  limits ? units.map((unit) => sayPair(limits, unit)).join(" ") : "";

export interface Said {
  /** What it is, when it is done. */
  done: string;
  /** Where it can be changed. */
  change: string;
  /** Why it is needed, before that. */
  why: string;
  /** What to do. */
  action: string;
  href: string;
}

/** The words for each step. The names in them come from the mirror. */
export function useWords({ there, facts }: Open): Record<StepId, Said> {
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const agents = useAll("agents");
  const known = useKnownModels();
  const project = projects.get(there.project ?? "");
  const open = [...channels.values()].filter(({ archived }) => !archived);
  const [first] = there.agents;
  const agent = agents.get(first ?? "");
  // Something is there, and nothing can start in it.
  const hidden = projects.size > 0;
  const gone = agents.size > 0;
  return {
    model: {
      done: `${sayPlaces(facts, there.places)}.`,
      change: placeOf.addKey(undefined, BACK),
      why: `A plan that you have, for ${PLAN_NAMES.claude_plan} or ${PLAN_NAMES.chatgpt}, an API key, or a ${PROVIDERS.litellm} of your own.`,
      action: "Choose models",
      href: placeOf.firstModels(),
    },
    limits: {
      done: sayLimits(
        there.limits,
        there.places.length > 0 ? unitsOf(there.places) : ["dollars"],
      ),
      change: addressOf("settings", "limits"),
      why: "When Goober asks you first, and when it stops for the day.",
      action: "Choose limits",
      href: placeOf.firstLimits(),
    },
    project: {
      done: project
        ? `${plainName(project.name)}, ${
            project.workspace.kind === "worktree"
              ? "with its own copy of the code on a new branch."
              : "in the folder that you chose."
          }`
        : "",
      change: placeOf.projectSettings(project?.id ?? ""),
      why: hidden
        ? "None of your projects is open. Open one again, or make a new one."
        : "What you want to talk about: a folder on this Mac, or a git repository.",
      action: hidden ? "All projects" : "New project",
      href: hidden
        ? placeOf.everything
        : placeOf.newProjectFor(
            open.length === 1 ? open[0]?.id : undefined,
            BACK,
          ),
    },
    agent: {
      done:
        agent === undefined
          ? ""
          : there.agents.length === 1
            ? `${plainName(agent.name)}, with ${modelName(known, agent.provider, agent.model)}.`
            : `${list.format(there.agents.slice(0, 3).map((id) => plainName(agents.get(id)?.name)))}.`,
      change: placeOf.agent(first ?? ""),
      why: gone
        ? "Every agent is archived. Bring one back, or make a new one."
        : "Someone to answer you, with a name and a model.",
      action: gone ? "All agents" : "New agent",
      href: gone ? addressOf("agents") : placeOf.newAgentFor(BACK),
    },
  };
}
