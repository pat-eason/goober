// What the engine knows about agents that read files: who would get it, and which
// of them can.

import type {
  AgentFiles,
  ProjectReading,
  ReadingPlace,
} from "@goober/protocol";
import { useMemo, useSyncExternalStore } from "react";
import type { Delivery } from "../../preload/api.ts";
import { Asked } from "../nav/data/asked.ts";
import { useAll, useOne, useSetting } from "../nav/data/workspace.ts";
import { isPlan, LITELLM } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";

const TOGETHER_MS = 300;

/** Who is in a project, what they answer with, and where that is. */
const canChange = (message: Delivery): boolean =>
  message.push === "event" &&
  (/^(channel|model|project|setting|settings)\./.test(message.kind) ||
    (message.kind.startsWith("agent.") && message.kind !== "agent.read"));

const NOTHING = { watch: () => () => {}, now: () => undefined };

/** Undefined until it is known, and for no project. */
export function useProjectReading(
  id: string | undefined,
): ProjectReading | undefined {
  const { watch, now } = useMemo(
    () =>
      id === undefined
        ? NOTHING
        : new Asked(
            async () => (await call("project.agent_reading", { id })).value,
            canChange,
            TOGETHER_MS,
          ),
    [id],
  );
  return useSyncExternalStore(watch, now);
}

/**
 * Where the agents of a new project would send what they read: those of its channel,
 * or everybody where the channel is new as well. On a plan nobody reads yet.
 */
export function useOffered(channel: string | undefined): ReadingPlace[] {
  const agents = useAll("agents");
  const its = useOne("channels", channel ?? "")?.agents;
  const address = useSetting("litellm.address") ?? null;
  const places = new Map<string, ReadingPlace>();
  for (const id of its ?? agents.keys()) {
    const agent = agents.get(id);
    if (!agent || agent.archived || isPlan(agent.provider)) continue;
    const { provider } = agent;
    places.set(provider, {
      provider,
      address: provider === LITELLM ? address : null,
    });
  }
  return [...places.values()];
}

/** Those of them whose model takes nothing to read with, once it has refused. */
export function useRefusing(project: string | undefined): ReadonlySet<string> {
  const reading = useProjectReading(project);
  return useMemo(
    () =>
      new Set(
        reading?.agent_reading === "on"
          ? reading.agents
              .filter(({ why_not }) => why_not === "refused")
              .map(({ agent_id }) => agent_id)
          : [],
      ),
    [reading],
  );
}

/** Whether its model takes what is needed for that. */
export function useFileAccess(id: string): AgentFiles | undefined {
  const { watch, now } = useMemo(
    () =>
      new Asked(
        async () => (await call("agent.file_access", { id })).value,
        canChange,
        TOGETHER_MS,
      ),
    [id],
  );
  return useSyncExternalStore(watch, now);
}
