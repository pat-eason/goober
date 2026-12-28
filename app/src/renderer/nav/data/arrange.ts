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

/** As the sidebar lists it. What is hidden there is folded. */
export interface ShownProject extends ProjectBranch {
  hidden: Session[];
}

export interface ShownChannel {
  channel: ChatChannel;
  projects: ShownProject[];
  hidden: ProjectBranch[];
}

/**
 * Of what is folded, only the row where the user is stays. Nobody has to unfold
 * anything to see where they are.
 */
export function shownOf(
  channels: readonly ChannelBranch[],
  folded: ReadonlySet<string>,
  here: Partial<Stop>,
): ShownChannel[] {
  const split = <T>(all: T[], within: string, isHere: (each: T) => boolean) =>
    folded.has(within)
      ? {
          shown: all.filter(isHere),
          hidden: all.filter((each) => !isHere(each)),
        }
      : { shown: all, hidden: [] };
  return channels.map(({ channel, projects }) => {
    const those = split(
      projects,
      channel.id,
      ({ project }) => project.id === here.project,
    );
    return {
      channel,
      hidden: those.hidden,
      projects: those.shown.map(({ project, sessions }) => {
        const its = split(
          sessions,
          project.id,
          ({ id }) => id === here.session,
        );
        return { project, sessions: its.shown, hidden: its.hidden };
      }),
    };
  });
}

/** Where work goes on: a session, or a project in which none has begun yet. */
export interface Stop {
  project: string;
  session?: string;
}

/** All of them, from the top of the sidebar to its end. */
export const stopsOf = (channels: readonly ChannelBranch[]): Stop[] =>
  channels.flatMap(({ projects }) =>
    projects.flatMap(({ project: { id: project }, sessions }): Stop[] =>
      sessions.length === 0
        ? [{ project }]
        : sessions.map(({ id }) => ({ project, session: id })),
    ),
  );

/**
 * The next one or the one before, and around at the end. Whoever is on the page
 * of a project is above its sessions, and whoever is nowhere here is outside.
 */
export function stopFrom(
  stops: readonly Stop[],
  here: Partial<Stop>,
  by: 1 | -1,
): Stop | undefined {
  const own = stops.findIndex(
    ({ session }) => session !== undefined && session === here.session,
  );
  const first = stops.findIndex(({ project }) => project === here.project);
  const isThere = own >= 0 || stops[first]?.session === undefined;
  const at = own >= 0 ? own : first;
  if (at < 0) return stops.at(by > 0 ? 0 : -1);
  // From above its sessions the first of them is the next one.
  const to = isThere || by < 0 ? at + by : at;
  return stops.at(to % stops.length);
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
