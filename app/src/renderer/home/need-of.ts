// The same question as for a new session, for an agent who is in one already: what
// is missing before it can answer.

import { useToday } from "../chat/data/talk.ts";
import { type AgentEntry, useLimits } from "../nav/data/workspace.ts";
import { here } from "../nav/places.ts";
import { type Need, needOfThose } from "./needs.ts";
import { useTroubles } from "./troubles.ts";

/** Undefined when nothing is missing, as far as anybody knows, or without an agent. */
export function useNeedOf(agent: AgentEntry | undefined): Need | undefined {
  const asked = agent === undefined ? [] : [agent];
  const [limits, today] = [useLimits(), useToday()];
  const troubles = useTroubles(asked);
  if (agent === undefined) return undefined;
  return needOfThose({ limits, today, asked, troubles, from: here() });
}
