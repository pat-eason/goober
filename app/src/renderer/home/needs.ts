// What is missing before an agent can answer, and where to go for it. One thing
// at a time: the first that everything else needs.

import type { UsageToday } from "@goober/protocol";
import { plainName } from "../identifiers/names.tsx";
import {
  areChosen,
  type Limits,
  pairOf,
  type Unit,
  unitsOf,
  usedToday,
} from "../nav/data/limits.ts";
import type { AgentEntry } from "../nav/data/workspace.ts";
import { AGENTS, placeOf } from "../nav/places.ts";
import type { PlanAway } from "../providers/place-words.ts";
import { FIRST_AGENT } from "../settings/first-agent.ts";
import { COUNTED } from "../settings/limit-units.ts";
import { isPlan, LITELLM, providerName } from "../settings/providers.ts";
import { addressOf } from "../shell/routes.ts";

/** Why the engine would ask this agent nothing. The names are the engine's. */
export type Trouble =
  "no_address" | "no_key" | "model_not_chosen" | "price_unknown" | PlanAway;

export interface Need {
  code: string;
  title: string;
  text: string;
  /** What to do about it. */
  label: string;
  /** Where that is. */
  href: string;
  /** Who has no key. A plan of the user's can do instead of one. */
  keyless?: AgentEntry;
}

export interface Known {
  /** How many there are at all, and how many of them can be used. */
  channels: { all: number; open: readonly string[] };
  projects: { all: number; open: number };
  agents: { all: number; open: number };
  /**
   * Where Goober offers an agent to somebody who has none: whether it does, or what
   * it can't do that for. See setup/planner.ts.
   */
  offers?: boolean | "no_models" | "no_model";
  limits: Limits | undefined;
  today: UsageToday | undefined;
  /** Whoever would answer what is written now, in this order. */
  asked: readonly AgentEntry[];
  troubles: ReadonlyMap<string, Trouble>;
  /** The address of this screen, for the way back. */
  from: readonly string[];
}

/** Of somebody who has no agent. */
function ofNoAgent({ offers = false, from }: Known): Need | undefined {
  switch (offers) {
    case true:
      return undefined;
    case false:
      return {
        code: "no_agent",
        title: "There is no agent yet.",
        text: "An agent is who answers you. It has a name and a model.",
        label: "New agent",
        href: placeOf.newAgentFor(from),
      };
    case "no_models":
      return {
        code: offers,
        title: "No agent can answer yet.",
        text: "Choose where your agents get their models. What you write here is kept.",
        label: "Choose models",
        href: placeOf.firstModels(from),
      };
    case "no_model":
      return {
        code: offers,
        title: `Choose a model for ${FIRST_AGENT.name}.`,
        text: "There is more than one, and Goober doesn't know which is right. What you write here is kept.",
        label: "Choose a model",
        href: placeOf.newAgentFor(from),
      };
  }
}

function ofTheWorkspace(known: Known): Need | undefined {
  const { channels, projects, agents, from } = known;
  if (projects.open === 0 && channels.all > 0 && channels.open.length === 0)
    return {
      code: "channels_archived",
      title: "Every channel is archived.",
      text: "Bring one back, or make a new one for your next project.",
      label: "All projects",
      href: placeOf.everything,
    };
  // The form for a project makes the first channel as well.
  if (projects.all === 0)
    return {
      code: "no_project",
      title: "There is no project yet.",
      text: "A session is about a project: a folder on this Mac, or a repository.",
      label: "New project",
      href: placeOf.newProjectFor(
        channels.open.length === 1 ? channels.open[0] : undefined,
        from,
      ),
    };
  if (projects.open === 0)
    return {
      code: "projects_closed",
      title: "No project is open.",
      text: "Open one again, or make a new one.",
      label: "All projects",
      href: placeOf.everything,
    };
  if (agents.all === 0) return ofNoAgent(known);
  if (agents.open === 0)
    return {
      code: "agents_archived",
      title: "Every agent is archived.",
      text: "Bring one back, or make a new one.",
      label: "All agents",
      href: addressOf(AGENTS),
    };
  return undefined;
}

const LEFT: Readonly<Record<Unit, (limit: string) => string>> = {
  dollars: (limit) => `You set it to ${limit}.`,
  requests: (limit) => `You set it to ${limit} requests to your plans.`,
};

const OTHER = { dollars: "requests", requests: "dollars" } as const;
const WHOSE = { dollars: "key", requests: "plan" } as const;

type Limited = Pick<Known, "limits" | "today" | "asked" | "from">;

function ofTheLimits({
  limits,
  today,
  asked,
  from,
}: Limited): Need | undefined {
  if (limits === undefined) return undefined;
  const units = unitsOf(asked.map(({ provider }) => provider));
  const [missing] = units.filter((unit) => !areChosen(limits, [unit]));
  if (missing !== undefined)
    return {
      code: "limits_not_set",
      title: areChosen(limits, [OTHER[missing]])
        ? `You haven't chosen limits for your ${WHOSE[missing]} yet.`
        : "You haven't chosen your limits yet.",
      text: "They say when Goober asks you and when it stops. It is one step, and what you write here is kept.",
      label: "Choose limits",
      href: placeOf.firstLimits(from),
    };
  if (today === undefined) return undefined;
  for (const unit of units) {
    const [, stop] = pairOf(limits, unit);
    if (stop === null || stop === "off") continue;
    const most = "micro_usd" in stop ? stop.micro_usd : stop.requests;
    // What a reply will cost is not known here. If that is too much for what is
    // left of today, the session says so and has the way out.
    if (usedToday(today, unit) < most) continue;
    const { show, cards } = COUNTED[unit];
    return {
      code: "daily_stop",
      title: "Your limit for today is reached.",
      text: `${LEFT[unit](show(stop))} Nothing is sent until you raise it or the next day begins.`,
      label: "Change the limit",
      href: addressOf("settings", "limits", cards[1].id),
    };
  }
  return undefined;
}

function ofAnAgent(
  agent: AgentEntry,
  trouble: Trouble,
  from: readonly string[],
): Need {
  const name = plainName(agent.name);
  const isLiteLlm = agent.provider === LITELLM;
  const litellm = placeOf.litellmFor(from);
  if (typeof trouble === "object")
    return {
      code: trouble.code,
      title: `${name} can't answer right now.`,
      text: `Its model comes from ${providerName(agent.provider)}. ${trouble.text}`,
      label: trouble.label ?? "Models and keys",
      href: isPlan(agent.provider)
        ? placeOf.aPlan(agent.provider, from)
        : placeOf.addKey(undefined, from),
    };
  switch (trouble) {
    case "no_address":
      return {
        code: trouble,
        title: `${name} has nowhere to ask.`,
        text: "Its model comes from LiteLLM, and there is no address for that.",
        label: "Open LiteLLM",
        href: litellm,
      };
    case "no_key":
      return {
        code: trouble,
        title: `${name} has no key to answer with.`,
        text: isLiteLlm
          ? "Enter the one for your LiteLLM, or say that it needs none."
          : `Add one for ${providerName(agent.provider)}. What you write here is kept.`,
        label: isLiteLlm ? "Open LiteLLM" : "Add a key",
        href: isLiteLlm ? litellm : placeOf.addKey(agent.provider, from),
        keyless: agent,
      };
    case "model_not_chosen":
      return {
        code: trouble,
        title: `${name} can't use its model.`,
        text: "It isn't one of the models you use from LiteLLM. Choose it there, or give this agent another one.",
        label: "Open LiteLLM",
        href: litellm,
      };
    case "price_unknown":
      return {
        code: trouble,
        title: `Goober doesn't know what ${name} costs.`,
        text: `So it can't keep to your limits. Enter ${isLiteLlm ? "what you pay for the model" : "the price from the provider's website"}, or turn both limits off.`,
        label: "Enter the price",
        href: isLiteLlm ? litellm : placeOf.agent(agent.id),
      };
  }
}

/** Undefined when nothing is missing, as far as anybody knows. */
export function needOf(known: Known): Need | undefined {
  return ofTheWorkspace(known) ?? needOfThose(known);
}

/** The same for agents who are there already, in a session that is open. */
export function needOfThose(
  known: Limited & Pick<Known, "troubles">,
): Need | undefined {
  const first = ofTheLimits(known);
  if (first) return first;
  for (const agent of known.asked) {
    const trouble = known.troubles.get(agent.id);
    if (trouble) return ofAnAgent(agent, trouble, known.from);
  }
  return undefined;
}
