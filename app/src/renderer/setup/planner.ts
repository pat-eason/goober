// Somebody without an agent gets one offered: the first of settings/first-agent.ts,
// with the model that is usual for where their models come from. Nothing is made while
// it is only shown. It is made when the user presses Start, and there is never a
// second one: whoever is there by then is asked.

import type { Agent } from "@goober/protocol";
import type { Participant } from "../chat/composer.tsx";
import { written } from "../identifiers/names.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import { hasCode, Refusal } from "../nav/data/problems.ts";
import {
  type AgentEntry,
  createAgent,
  readAll,
  setChannelAgents,
  useAll,
} from "../nav/data/workspace.ts";
import { NEW } from "../nav/places.ts";
import { type Chosen, useOffer, useUsual } from "../providers/offer.ts";
import { useFacts } from "../providers/place-facts.ts";
import { inUse, isSettled } from "../providers/places.ts";
import { FIRST_AGENT } from "../settings/first-agent.ts";
import { BEHIND, providerName, yourPlan } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";

/** What there is for somebody who has no agent. */
export type Offered =
  /** It isn't known yet. */
  | "asking"
  /** They have chosen nowhere that models come from. */
  | "no_models"
  /** Goober can't tell which of them is right. */
  | "no_model"
  | Participant;

const PLAN = "chatgpt";

/** It has the address of the form that makes one, until there is one. */
const asAgent = ({ provider, model }: Chosen): Participant => ({
  id: NEW,
  handle: FIRST_AGENT.handle,
  agent: {
    id: NEW,
    handle: { text: FIRST_AGENT.handle },
    name: { text: FIRST_AGENT.name },
    provider,
    model,
    archived: false,
    plan_documents: true,
  },
  place: 0,
});

/** Undefined for whoever has an agent, also one in the archive. */
export function usePlanner(): Offered | undefined {
  const hasAny = useAll("agents").size > 0;
  const facts = useFacts({ look: false });
  // OpenAI isn't asked for its list by a page that is only looked at.
  const usual = useUsual(useOffer(false));
  if (hasAny) return undefined;
  if (!isSettled(facts)) return "asking";
  if (inUse(facts).length === 0) return "no_models";
  if (usual === undefined) return "asking";
  return usual.model === "" && usual.provider !== PLAN
    ? "no_model"
    : asAgent(usual);
}

/** The model that it gets. Only a plan of OpenAI's has to be asked for one. */
async function modelFor({ provider, model }: Agent): Promise<string> {
  if (model !== "" || provider !== PLAN) return model;
  // The user has pressed Start, and the message goes to OpenAI right after this.
  const { models } = await call("models.list", { provider, ask: true });
  const [first] = models;
  if (first === undefined)
    throw new Refusal(
      `${providerName(BEHIND[PLAN])} didn't say which models ${yourPlan(PLAN)} has. Try again, or choose one with "Change".`,
    );
  return first.id;
}

/** Whoever is there by now, as the engine has it. The app can be behind. */
async function whoIsThere(): Promise<AgentEntry | undefined> {
  const { items } = await call("agent.list", {});
  if (items.length === 0) return undefined;
  const one = items.find(({ archived }) => !archived);
  if (one) return one;
  throw new Refusal(
    "Every agent is archived. Bring one back, or make a new one.",
  );
}

async function make(
  { agent }: Participant,
  channel: string,
): Promise<AgentEntry> {
  const there = await whoIsThere();
  if (there) return there;
  const { provider } = agent;
  const model = await modelFor(agent);
  let id: string;
  try {
    id = await createAgent({ ...FIRST_AGENT, provider, model });
  } catch (error) {
    // Another window was faster, or the answer to the first click was lost.
    const other = hasCode(error, "handle_taken") && (await whoIsThere());
    if (other) return other;
    throw error;
  }
  const { agents = [], lead = null } = readAll("channels").get(channel) ?? {};
  await setChannelAgents(channel, ...withAgent(agents, lead, id, true));
  return readAll("agents").get(id) ?? { ...agent, id, model };
}

let making: Promise<AgentEntry> | undefined;

/**
 * Makes the agent that was offered, and lets it take part in this channel. However
 * often it is called, it makes one, and it takes whoever is there already.
 */
export async function makePlanner(
  offered: Participant,
  channel: string,
): Promise<Participant> {
  making ??= make(offered, channel).finally(() => {
    making = undefined;
  });
  const agent = await making;
  const place = [...readAll("agents").keys()].indexOf(agent.id);
  return {
    id: agent.id,
    handle: written(agent.handle),
    agent,
    place: Math.max(0, place),
  };
}
