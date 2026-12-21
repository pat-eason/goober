// What a new session starts with before the user has chosen anything: the project
// and the agents they used last, or the only ones there are.

import type { ChatChannel, Project, Session } from "@goober/protocol";
import { newestFirst } from "../nav/data/arrange.ts";
import type { AgentEntry } from "../nav/data/workspace.ts";

type All<T> = ReadonlyMap<string, T>;

/**
 * The projects that something can start in. One in an archived channel is only
 * offered to somebody who comes from it.
 */
export const offeredProjects = (
  projects: All<Project>,
  channels: All<ChatChannel>,
  wanted: string | undefined,
): Project[] =>
  [...projects.values()].filter(
    ({ id, state, channel_id }) =>
      state === "open" &&
      (id === wanted || channels.get(channel_id)?.archived === false),
  );

/** The one with the newest session, or the first that there is. */
export function usualProject(
  offered: readonly Project[],
  sessions: All<Session>,
): Project | undefined {
  for (const { project_id } of newestFirst(sessions.values())) {
    const project = offered.find(({ id }) => id === project_id);
    if (project) return project;
  }
  return offered[0];
}

/**
 * Everybody who can take part. First those who belong to the channel and to the
 * project, whoever answers there by default before all others.
 */
export function offeredAgents(
  agents: All<AgentEntry>,
  channel: ChatChannel | undefined,
  project: Project | undefined,
): AgentEntry[] {
  const ids = new Set([
    ...(channel?.lead ? [channel.lead] : []),
    ...(channel?.agents ?? []),
    ...(project?.agents ?? []),
    ...agents.keys(),
  ]);
  return [...ids].flatMap((id) => {
    const agent = agents.get(id);
    return agent && !agent.archived ? [agent] : [];
  });
}

/** Whoever took part last in this project, or whoever belongs to it. */
export function usualAgents(
  offered: readonly AgentEntry[],
  sessions: All<Session>,
  channel: ChatChannel | undefined,
  project: Project | undefined,
): string[] {
  const only = (ids: readonly string[]) =>
    offered.flatMap(({ id }) => (ids.includes(id) ? [id] : []));
  const all = newestFirst(sessions.values());
  const last = all.find(({ project_id }) => project_id === project?.id);
  const usual = [
    last?.agents ?? [],
    [...(channel?.agents ?? []), ...(project?.agents ?? [])],
    all[0]?.agents ?? [],
    offered.slice(0, 1).map(({ id }) => id),
  ];
  return usual.map(only).find((ids) => ids.length > 0) ?? [];
}

/** Who answers when nobody is mentioned. The engine has the same rule. */
export const leadOf = (
  chosen: readonly string[],
  channel: ChatChannel | undefined,
): string | undefined => chosen.find((id) => id === channel?.lead) ?? chosen[0];
