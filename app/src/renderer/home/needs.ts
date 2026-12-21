// What is missing before an agent can answer, and where to go for it. One thing
// at a time: the first that everything else needs.

import type { SpendLimits, UsageToday } from "@goober/protocol";
import { plainName } from "../identifiers/names.tsx";
import type { AgentEntry } from "../nav/data/workspace.ts";
import { AGENTS, placeOf } from "../nav/places.ts";
import { bothChosen } from "../settings/limits-first.ts";
import { showDollars } from "../settings/money.ts";
import { LITELLM, providerName } from "../settings/providers.ts";
import { addressOf } from "../shell/routes.ts";

/** Why the engine would ask this agent nothing. The names are the engine's. */
export type Trouble =
  "no_address" | "no_key" | "model_not_chosen" | "price_unknown";

export interface Need {
  code: string;
  title: string;
  text: string;
  /** What to do about it. */
  label: string;
  /** Where that is. The limits have a way back of their own. */
  href: string | "limits";
}

export interface Known {
  /** How many there are at all, and how many of them can be used. */
  channels: { all: number; open: readonly string[] };
  projects: { all: number; open: number };
  agents: { all: number; open: number };
  limits: SpendLimits | undefined;
  today: UsageToday | undefined;
  /** Whoever would answer what is written now, in this order. */
  asked: readonly AgentEntry[];
  troubles: ReadonlyMap<string, Trouble>;
}

function ofTheWorkspace({
  channels,
  projects,
  agents,
}: Known): Need | undefined {
  if (projects.open === 0 && channels.open.length === 0)
    return channels.all === 0
      ? {
          code: "no_channel",
          title: "Start with a channel.",
          text: "It holds projects that belong together. A project and an agent to talk to come next.",
          label: "New channel",
          href: placeOf.newChannel,
        }
      : {
          code: "channels_archived",
          title: "Every channel is archived.",
          text: "Bring one back, or make a new one for your next project.",
          label: "All projects",
          href: placeOf.everything,
        };
  if (projects.all === 0)
    return {
      code: "no_project",
      title: "There is no project yet.",
      text: "A session is about a project: a folder on this Mac, or a repository.",
      label: "New project",
      href: placeOf.newProject(
        channels.open.length === 1 ? channels.open[0] : undefined,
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
  if (agents.all === 0)
    return {
      code: "no_agent",
      title: "There is no agent yet.",
      text: "An agent is who answers you. It has a name and a model.",
      label: "New agent",
      href: placeOf.newAgent,
    };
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

function ofTheLimits({ limits, today }: Known): Need | undefined {
  if (limits === undefined) return undefined;
  if (!bothChosen(limits))
    return {
      code: "limits_not_set",
      title: "Choose your spending limits first.",
      text: "They say when Goober asks you and when it stops. Either can be off.",
      label: "Choose limits",
      href: "limits",
    };
  const { daily_stop: stop } = limits;
  if (stop === null || stop === "off" || today === undefined) return undefined;
  // What a reply will cost is not known here. If that is too much for what is
  // left of today, the session says so and has the way out.
  if (today.spent_micro_usd < stop.micro_usd) return undefined;
  return {
    code: "daily_stop",
    title: "Your limit for today is reached.",
    text: `Today has cost ${showDollars(today.spent_micro_usd)} of ${showDollars(stop.micro_usd)}. Nothing is sent until you raise the limit or the next day begins.`,
    label: "Spending limits",
    href: addressOf("settings", "limits", "limits.daily_stop"),
  };
}

function ofAnAgent(agent: AgentEntry, trouble: Trouble): Need {
  const name = plainName(agent.name);
  const isLiteLlm = agent.provider === LITELLM;
  switch (trouble) {
    case "no_address":
      return {
        code: trouble,
        title: `${name} has nowhere to ask.`,
        text: "Its model comes from LiteLLM, and there is no address for that.",
        label: "Open LiteLLM",
        href: placeOf.litellm,
      };
    case "no_key":
      return {
        code: trouble,
        title: `${name} has no key to answer with.`,
        text: isLiteLlm
          ? "Enter the one for your LiteLLM, or say that it needs none."
          : `Add one for ${providerName(agent.provider)}. What you write here is kept.`,
        label: isLiteLlm ? "Open LiteLLM" : "Add a key",
        href: isLiteLlm
          ? placeOf.litellm
          : addressOf("settings", "keys", `keys.${agent.provider}`),
      };
    case "model_not_chosen":
      return {
        code: trouble,
        title: `${name} can't use its model.`,
        text: "It isn't one of the models you use from LiteLLM. Choose it there, or give this agent another one.",
        label: "Open LiteLLM",
        href: placeOf.litellm,
      };
    case "price_unknown":
      return {
        code: trouble,
        title: `Goober doesn't know what ${name} costs.`,
        text: `So it can't keep to your limits. Enter ${isLiteLlm ? "what you pay for the model" : "the price from the provider's website"}, or turn both limits off.`,
        label: "Enter the price",
        href: isLiteLlm ? placeOf.litellm : placeOf.agent(agent.id),
      };
  }
}

/** Undefined when nothing is missing, as far as anybody knows. */
export function needOf(known: Known): Need | undefined {
  const first = ofTheWorkspace(known) ?? ofTheLimits(known);
  if (first) return first;
  for (const agent of known.asked) {
    const trouble = known.troubles.get(agent.id);
    if (trouble) return ofAnAgent(agent, trouble);
  }
  return undefined;
}
