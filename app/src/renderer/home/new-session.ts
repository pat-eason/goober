// What a new session begins with: the project and the agents that the user has
// chosen, or else the usual ones, and what they have written so far. All of it
// is in memory only, and it is still there after the user went to get a key, an
// agent or their limits first.

import type { Project } from "@goober/protocol";
import { useMemo, useState } from "react";
import type { Participant } from "../chat/composer.tsx";
import { outbox } from "../chat/data/talk.ts";
import { written } from "../identifiers/names.tsx";
import {
  createSession,
  useAll,
  useLimits,
  useOne,
} from "../nav/data/workspace.ts";
import { goTo, PROJECTS, placeOf } from "../nav/places.ts";
import { bothChosen } from "../settings/limits-first.ts";
import { announce } from "../settings/parts/messages.ts";
import { useAction } from "../settings/parts/parts.tsx";
import {
  leadOf,
  offeredAgents,
  offeredProjects,
  usualAgents,
  usualProject,
} from "./choices.ts";

/** Where the draft is kept. No session has this id. */
export const NEW = { session: "new-session" };

/** What the user has chosen. The rest follows from what they did last. */
interface Choice {
  project?: string | undefined;
  agents?: readonly string[] | undefined;
}

/** Kept like the draft. */
let kept: Choice = {};

/** `wanted` is the project in the address. */
export function useNewSession(wanted: string | undefined) {
  const [channels, projects] = [useAll("channels"), useAll("projects")];
  const [agents, sessions] = [useAll("agents"), useAll("sessions")];
  const [choice, setChoice] = useState(() => {
    if (wanted !== undefined && wanted !== kept.project)
      kept = { project: wanted };
    return kept;
  });
  const choose = (change: Choice) => {
    kept = { ...choice, ...change };
    setChoice(kept);
  };

  const offered = offeredProjects(projects, channels, wanted);
  const project =
    offered.find(({ id }) => id === choice.project) ??
    usualProject(offered, sessions);
  const channel = channels.get(project?.channel_id ?? "");
  const all = offeredAgents(agents, channel, project);
  const usual = usualAgents(all, sessions, channel, project);
  const chosen = choice.agents ?? usual;
  const places = useMemo(() => [...agents.keys()], [agents]);
  const participants = all.flatMap((agent): Participant[] => {
    const { id, handle } = agent;
    // Nobody can answer before there is a project to talk about.
    if (project === undefined || !chosen.includes(id)) return [];
    return [{ id, handle: written(handle), agent, place: places.indexOf(id) }];
  });
  const leader = leadOf(
    participants.map(({ id }) => id),
    channel,
  );
  return {
    offered,
    project,
    channel,
    all,
    usual,
    chosen,
    /** All agents, for the colours. */
    places,
    participants,
    lead: participants.find(({ id }) => id === leader),
    choose,
  };
}

/** Makes the session, sends what was written if there is any, and goes there. */
export async function begin(
  project: string,
  participants: readonly Participant[],
  lead: Participant | undefined,
  text: string,
): Promise<void> {
  const id = await createSession({
    project_id: project,
    agents: participants.map(({ id }) => id),
    ...(lead ? { lead: lead.id } : {}),
  });
  outbox.setDraft(NEW, "");
  kept = {};
  if (text.trim() !== "") {
    void outbox.send({ session: id }, text);
    announce("Sent.");
  }
  goTo(placeOf.session(id));
}

/**
 * The project's own way to a conversation, with everybody who takes part in the
 * project and nothing in between. No agent is asked anything by that. When
 * something has to be chosen first, it leads to where that is.
 */
export function useOwnSession({ id, channel_id, agents: own }: Project) {
  const channel = useOne("channels", channel_id);
  const agents = useAll("agents");
  const limits = useLimits();
  const { run, busy, problem } = useAction("Not started.");
  return {
    busy,
    problem,
    open() {
      const somebody = [...(channel?.agents ?? []), ...own].some(
        (id) => agents.get(id)?.archived === false,
      );
      if (!somebody) return goTo(placeOf.newSession(id));
      if (limits !== undefined && !bothChosen(limits))
        return goTo(placeOf.firstLimits([PROJECTS, "new-session", id]));
      // Without a list the engine takes those of the channel and the project.
      void run(async () =>
        goTo(placeOf.session(await createSession({ project_id: id }))),
      );
    },
  };
}
