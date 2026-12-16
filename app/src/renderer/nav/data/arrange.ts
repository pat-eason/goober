// Channels, the projects in them and the sessions in those, in the order they
// are shown.

import type { ChatChannel, Project, Session } from "@goober/protocol";

export interface ProjectBranch {
  project: Project;
  /** Open ones, the newest first. */
  sessions: Session[];
}

export interface ChannelBranch {
  channel: ChatChannel;
  projects: ProjectBranch[];
}

/** What there is to go to: not what is archived or closed. */
export function tree(
  channels: ReadonlyMap<string, ChatChannel>,
  projects: ReadonlyMap<string, Project>,
  sessions: ReadonlyMap<string, Session>,
): ChannelBranch[] {
  const inProject = Map.groupBy(
    newestFirst(sessions.values()).filter(({ state }) => state === "open"),
    ({ project_id }) => project_id,
  );
  const inChannel = Map.groupBy(
    [...projects.values()].filter(({ state }) => state === "open"),
    ({ channel_id }) => channel_id,
  );
  return [...channels.values()]
    .filter(({ archived }) => !archived)
    .map((channel) => ({
      channel,
      projects: (inChannel.get(channel.id) ?? []).map((project) => ({
        project,
        sessions: inProject.get(project.id) ?? [],
      })),
    }));
}

/** The agents of a channel, with or without this one, and who leads them. */
export function withAgent(
  agents: readonly string[],
  lead: string | null,
  agent: string,
  join: boolean,
): [agents: string[], lead: string | null] {
  const others = agents.filter((each) => each !== agent);
  const now = join ? [...others, agent] : others;
  const stays = lead !== null && now.includes(lead);
  return [now, stays ? lead : (now[0] ?? null)];
}

/** Also the ones that an event brought, which come last in the mirror. */
export const newestFirst = (sessions: Iterable<Session>): Session[] =>
  [...sessions].sort((a, b) => b.created_at - a.created_at);
