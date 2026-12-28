// The addresses of everything that has a page. The first part is a screen, and
// the strip shows which one that is.

import type { PlanId } from "../settings/providers.ts";
import { addressOf, parseRoute } from "../shell/routes.ts";

export const HOME = "home";
export const PROJECTS = "projects";
export const AGENTS = "agents";
/** Parts of a project, after its id. */
export const PAGE = "page";
export const NEW = "new";
/** The list of models, after the id of an agent. */
export const MODEL = "model";
/** Parts of a session, after its id. A tab has its kind there: see session/. */
export const MAIN = "main";
export const THREADS = "threads";
export const PLAN = "plan";
/** Before the id of one of its documents, and of a build that was started from it. */
export const DOC = "doc";
export const RUN = "run";

export const placeOf = {
  home: addressOf(HOME),
  everything: addressOf(PROJECTS),
  channel: (id: string) => addressOf(PROJECTS, "channel", id),
  /** To go on there: the session used last, or a new one. */
  project: (id: string) => addressOf(PROJECTS, "project", id),
  /** Its sessions, and where its files are. */
  projectPage: (id: string) => addressOf(PROJECTS, "project", id, PAGE),
  projectSettings: (id: string) =>
    addressOf(PROJECTS, "project", id, "settings"),
  /** A session that begins with the first message in it. */
  newIn: (project: string) => addressOf(PROJECTS, "project", project, NEW),
  /** As the user left it. */
  session: (id: string) => addressOf(PROJECTS, "session", id),
  /** What is to be done in it. There is one, so it needs no id of its own. */
  plan: (session: string) => addressOf(PROJECTS, "session", session, PLAN),
  /** One of the documents of its plan, or another one that is opened in it. */
  document: (session: string, id: string) =>
    addressOf(PROJECTS, "session", session, PLAN, DOC, id),
  /** What a build was asked for. Its terminal has an address of its own. */
  askedFor: (session: string, run: string) =>
    addressOf(PROJECTS, "session", session, PLAN, RUN, run),
  /** The thread that was shown last, with the map of all of them. */
  threads: (session: string) =>
    addressOf(PROJECTS, "session", session, THREADS),
  /** Without a thread it is the main line. */
  thread: (session: string, thread?: string) =>
    addressOf(
      PROJECTS,
      "session",
      session,
      ...(thread === undefined ? [MAIN] : ["thread", thread]),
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
  /** With this repository chosen. */
  newProjectIn: (repository: string) =>
    addressOf(PROJECTS, "new-project-in", repository),
  /** With a coding tool chosen that opens in it. */
  newProjectWithTool: addressOf(PROJECTS, "new-project-with-tool"),
  newSession: (project?: string) =>
    addressOf(PROJECTS, "new-session", ...(project ? [project] : [])),
  /** Where agents get their models, before the limits. `from` is as with those. */
  firstModels: (from: readonly string[] = []) =>
    addressOf(HOME, "models", ...(from[0] === HOME ? [] : from)),
  /**
   * The limits with two amounts to begin with. `from` is where the user wanted
   * to go on, and nothing when that is Home.
   */
  firstLimits: (from: readonly string[] = []) =>
    addressOf(HOME, "limits", ...(from[0] === HOME ? [] : from)),
  agents: addressOf(AGENTS),
  /** `from` is for the way back, as with a new one. */
  agent: (id: string, from: readonly string[] = []) =>
    addressOf(AGENTS, id, ...from),
  /** The same, with the list of models open. */
  agentModel: (id: string, from: readonly string[] = []) =>
    addressOf(AGENTS, id, MODEL, ...from),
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
  /** The row of this plan, and the way back. */
  aPlan: (plan: PlanId, from: readonly string[]) =>
    addressOf("settings", "keys", `providers.${plan}.enabled`, ...from),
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
