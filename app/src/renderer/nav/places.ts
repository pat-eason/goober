// The addresses of everything that has a page. The first part is a screen, and
// the strip shows which one that is.

import { addressOf } from "../shell/routes.ts";

export const PROJECTS = "projects";
export const AGENTS = "agents";

export const placeOf = {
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
  newSession: (project?: string) =>
    addressOf(PROJECTS, "new-session", ...(project ? [project] : [])),
  agent: (id: string) => addressOf(AGENTS, id),
  newAgent: addressOf(AGENTS, "new"),
  keys: addressOf("settings", "keys"),
  litellm: addressOf("settings", "keys", "litellm"),
};

export const goTo = (address: string): void => {
  location.hash = address;
};
