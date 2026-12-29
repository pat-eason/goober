// How a session begins in its project: with the first message, or with a coding
// tool or a terminal. There is none before that, so whoever only looks leaves
// nothing behind. It takes along what was opened and arranged before it was there.

import type { Project, SkillRef, WorkspaceState } from "@goober/protocol";
import { useMemo } from "react";
import type { Participant } from "../chat/composer.tsx";
import type { Line } from "../chat/data/conversation.ts";
import { outbox } from "../chat/data/talk.ts";
import { leadOf, offeredAgents, usualAgents } from "../home/choices.ts";
import { written } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import {
  addSessionAgent,
  createSession,
  listen,
  readAll,
  useAll,
  useOne,
} from "../nav/data/workspace.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";
import { nameOf } from "../tools/names.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { freeName } from "../workspaces/slug.ts";
import { moveWork, type Work } from "../workspaces/when-ready.ts";

/** Where the draft is kept. No session has this id. */
export const draftOfNew = (project: string): Line => ({
  session: `new-session-in-${project}`,
});
listen((message) => {
  if (message.push === "event" && message.kind === "project.purged")
    outbox.forget(draftOfNew(message.entity_id).session);
});

export interface Who {
  all: readonly Participant[];
  /** Answers when nobody is mentioned. */
  lead: Participant | undefined;
}

/**
 * Whoever belongs to the channel and to the project, as in the engine. If nobody
 * does, those who took part last.
 */
export function useWho(project: Project | undefined): Who {
  const channel = useOne("channels", project?.channel_id ?? "");
  const [agents, sessions] = [useAll("agents"), useAll("sessions")];
  return useMemo(() => {
    const offered = offeredAgents(agents, channel, project);
    const own = new Set([
      ...(channel?.agents ?? []),
      ...(project?.agents ?? []),
    ]);
    const belong = offered.filter(({ id }) => own.has(id));
    const usual = usualAgents(offered, sessions, channel, project);
    const chosen =
      belong.length > 0
        ? belong
        : offered.filter(({ id }) => usual.includes(id));
    const places = [...agents.keys()];
    const all = chosen.map((agent): Participant => {
      const { id, handle } = agent;
      return { id, handle: written(handle), agent, place: places.indexOf(id) };
    });
    const leader = leadOf(
      all.map(({ id }) => id),
      channel,
    );
    return { all, lead: all.find(({ id }) => id === leader) };
  }, [agents, sessions, channel, project]);
}

/**
 * Let them take part in a session that nobody takes part in yet. Whoever is first
 * answers when nobody is mentioned.
 */
export async function joinAll(
  session: string,
  { all, lead }: Who,
): Promise<void> {
  const others = all.filter(({ id }) => id !== lead?.id);
  for (const { id } of lead ? [lead, ...others] : others)
    await addSessionAgent(session, id);
}

/** Makes the session and sends the message. Resolves with the session's id. */
export async function beginIn(
  project: string,
  { all, lead }: Who,
  text: string,
  skill?: SkillRef,
): Promise<string> {
  const session = await createSession({
    project_id: project,
    agents: all.map(({ id }) => id),
    ...(lead ? { lead: lead.id } : {}),
  });
  outbox.setDraft(draftOfNew(project), "");
  void outbox.send({ session }, text, [], skill);
  announce("Sent.");
  await takeAlong(project, session);
  return session;
}

/** Nothing can start without the folder. */
export const NO_FOLDER: ReadonlySet<WorkspaceState> = new Set([
  "missing",
  "removing",
  "trashed",
  "forgotten",
]);

/** What it is called: like the project if it is the first one there. */
function titleFor(project: string, work: Work | undefined): string {
  const its = [...readAll("sessions").values()]
    .filter(({ project_id }) => project_id === project)
    .map(({ title }) => written(title));
  if (its.length === 0) return written(readAll("projects").get(project)?.name);
  const usual =
    work === undefined
      ? "Changes"
      : work === "terminal"
        ? "Terminal"
        : nameOf(work);
  return freeName(usual, (name) => !its.includes(name));
}

/**
 * Makes the session that a coding tool or a terminal runs in, so that its files,
 * its changes and what the user asks their agents about all that are beside it.
 * Without `work` it is for looking at those only. Nobody takes part yet, and nothing
 * is sent to anybody.
 */
export async function beginSessionFor(
  project: string,
  work?: Work,
): Promise<string> {
  const session = await createSession({
    project_id: project,
    title: titleFor(project, work),
    agents: [],
  });
  const line = draftOfNew(project);
  const text = outbox.draft(line);
  if (text !== "") {
    outbox.addToDraft({ session }, text);
    outbox.setDraft(line, "");
  }
  await takeAlong(project, session);
  return session;
}

/** The tabs that were opened before the session was there, and what is to come. */
async function takeAlong(project: string, session: string): Promise<void> {
  const place = { new: project };
  // It comes after whatever was arranged a moment ago.
  await areaOf(place)
    .ask(async () => {
      await call("work_layout.adopt", {
        project_id: project,
        session_id: session,
      });
      return call("work_layout.get", { place });
    })
    // The session is there all the same, and so is what runs.
    .catch((error) => toast({ text: explain(error) }));
  moveWork(project, session);
}
