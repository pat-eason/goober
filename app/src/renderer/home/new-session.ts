// What a new session begins with: the project and the agents that the user has
// chosen, or else the usual ones, and what they have written so far. All of it
// is in memory only, and it is still there after the user went to get a key, an
// agent or their limits first.

import type { Session, SkillRef } from "@goober/protocol";
import { useMemo, useState } from "react";
import type { Participant } from "../chat/composer.tsx";
import { outbox } from "../chat/data/talk.ts";
import { isNamesake, written } from "../identifiers/names.tsx";
import { createSession, readAll, useAll } from "../nav/data/workspace.ts";
import { goTo, placeOf } from "../nav/places.ts";
import { joinAll } from "../session/begin.ts";
import { announce } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";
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

/**
 * The session that the project began with, while nothing was said in it. A project
 * that was begun with a coding tool has one, and nobody takes part in that. The first
 * question about that work belongs beside the tool. In a session of its own, the
 * project would have two, and one of them would be called like the project and have
 * nothing in it that anybody said.
 */
async function emptyOf(
  project: string,
  participants: readonly Participant[],
): Promise<Session | undefined> {
  const its = [...readAll("sessions").values()].filter(
    ({ project_id, state }) => project_id === project && state !== "archived",
  );
  const [only] = its;
  if (only === undefined || its.length > 1 || only.state !== "open") return;
  if (!isNamesake(only, readAll("projects").get(project))) return;
  // Whoever was chosen here is who takes part.
  const isAll =
    only.agents.length === participants.length &&
    participants.every(({ id }) => only.agents.includes(id));
  if (only.agents.length > 0 && !isAll) return;
  try {
    const { messages, waiting } = await call("message.list", {
      session_id: only.id,
      limit: 1,
    });
    return messages.length + waiting.length === 0 ? only : undefined;
  } catch {
    // Then it says why when the new one is made.
    return;
  }
}

/** Makes the session, sends what was written if there is any, and goes there. */
export async function begin(
  project: string,
  participants: readonly Participant[],
  lead: Participant | undefined,
  text: string,
  skill?: SkillRef,
): Promise<void> {
  const there = await emptyOf(project, participants);
  if (there?.agents.length === 0)
    await joinAll(there.id, { all: participants, lead });
  const id =
    there?.id ??
    (await createSession({
      project_id: project,
      agents: participants.map(({ id }) => id),
      ...(lead ? { lead: lead.id } : {}),
    }));
  outbox.setDraft(NEW, "");
  kept = {};
  if (text.trim() !== "") {
    void outbox.send({ session: id }, text, [], skill);
    announce("Sent.");
  }
  // The conversation, also where a coding tool was looked at last.
  goTo(there ? placeOf.thread(id) : placeOf.session(id));
}
