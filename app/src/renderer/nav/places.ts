// The addresses of everything that has a page. The first part is a screen, and
// the strip shows which one that is.

import { addressOf, parseRoute } from "../shell/routes.ts";

export const HOME = "home";
export const PROJECTS = "projects";
export const AGENTS = "agents";

export const placeOf = {
  home: addressOf(HOME),
  everything: addressOf(PROJECTS),
  channel: (id: string) => addressOf(PROJECTS, "channel", id),
  project: (id: string) => addressOf(PROJECTS, "project", id),
  projectSettings: (id: string) =>
    addressOf(PROJECTS, "project", id, "settings"),
  session: (id: string) => addressOf(PROJECTS, "session", id),
  /** All the threads of a session, where they don't fit beside it. */
  threads: (session: string) =>
    addressOf(PROJECTS, "session", session, "threads"),
  /** Without a thread it is the main line. */
  thread: (session: string, thread?: string) =>
    addressOf(
      PROJECTS,
      "session",
      session,
      ...(thread === undefined ? [] : ["thread", thread]),
    ),
  sessionSettings: (id: string) =>
    addressOf(PROJECTS, "session", id, "settings"),
  newChannel: addressOf(PROJECTS, "new-channel"),
  /** In this channel, unless the user picks another. */
  newProject: (channel?: string) =>
    addressOf(PROJECTS, "new-project", ...(channel ? [channel] : [])),
  /** The same for somebody who was sent, with the way back to there. */
  newProjectFor: (channel: string | undefined, from: readonly string[]) =>
    addressOf(PROJECTS, "new-project", channel ?? "any", ...from),
  newSession: (project?: string) =>
    addressOf(PROJECTS, "new-session", ...(project ? [project] : [])),
  /**
   * The limits with two amounts to begin with. `from` is where the user wanted
   * to go on, and nothing when that is Home.
   */
  firstLimits: (from: readonly string[] = []) =>
    addressOf(HOME, "limits", ...(from[0] === HOME ? [] : from)),
  agents: addressOf(AGENTS),
  agent: (id: string) => addressOf(AGENTS, id),
  /** The same, with the list of models open. */
  agentModel: (id: string) => addressOf(AGENTS, id, "model"),
  newAgent: addressOf(AGENTS, "new"),
  /**
   * An agent that joins where it is made. `from` is that place, and the way back
   * leads there: see way-back.tsx.
   */
  newAgentFor: (from: readonly string[]) => addressOf(AGENTS, "new", ...from),
  keys: addressOf("settings", "keys"),
  /** The field for the key of this provider, or all of them, and the way back. */
  addKey: (provider: string | undefined, from: readonly string[]) =>
    addressOf(
      "settings",
      "keys",
      provider === undefined ? "add" : `keys.${provider}`,
      ...from,
    ),
  tools: addressOf("settings", "tools"),
  /** How a coding tool is allowed to report, and the way back. */
  toolReports: (from: readonly string[] = []) =>
    addressOf("settings", "tools", "reporting", ...from),
  litellm: addressOf("settings", "keys", "litellm"),
  litellmFor: (from: readonly string[]) =>
    addressOf("settings", "keys", "litellm", ...from),
};

/** The address of a screen by its parts, as `here` gives them. */
export const addressFrom = ([screen = HOME, ...rest]: readonly string[]) =>
  addressOf(screen, ...rest);

/** The address as its parts, for the way back to it. */
export function here(): string[] {
  const { screen, rest } = parseRoute(location.hash);
  // The app opens without an address, and then it shows its first screen.
  return [screen || HOME, ...rest];
}

export const goTo = (address: string): void => {
  location.hash = address;
};
