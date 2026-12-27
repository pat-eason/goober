// How a session begins in its project. There is none before the first message is
// sent, so whoever only looks leaves nothing behind. It takes along what was
// opened and arranged before it was there.

import type { Project } from "@goober/protocol";
import { useMemo } from "react";
import type { Participant } from "../chat/composer.tsx";
import type { Line } from "../chat/data/conversation.ts";
import { outbox } from "../chat/data/talk.ts";
import { leadOf, offeredAgents, usualAgents } from "../home/choices.ts";
import { written } from "../identifiers/names.tsx";
import { explain } from "../nav/data/problems.ts";
import {
  createSession,
  listen,
  useAll,
  useOne,
} from "../nav/data/workspace.ts";
import { announce, toast } from "../settings/parts/messages.ts";
import { call } from "../shell/engine.ts";
import { areaOf } from "../workarea/data/areas.ts";
import { moveWork } from "../workspaces/when-ready.ts";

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

/** Makes the session and sends the message. Resolves with the session's id. */
export async function beginIn(
  project: string,
  { all, lead }: Who,
  text: string,
): Promise<string> {
  const session = await createSession({
    project_id: project,
    agents: all.map(({ id }) => id),
    ...(lead ? { lead: lead.id } : {}),
  });
  outbox.setDraft(draftOfNew(project), "");
  void outbox.send({ session }, text);
  announce("Sent.");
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
  return session;
}
