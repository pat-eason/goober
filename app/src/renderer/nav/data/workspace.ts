// What the app knows of the user's workspace: the page's one mirror of the
// profile, agents, channels, projects, sessions, settings and limits, the hooks
// that read it, and everything the user can do with them.
//
// API keys are not here. The log says nothing about them, and asking for one can
// make macOS ask the user. See settings/keys.tsx.

import {
  type Agent,
  type ChannelPurge,
  type ChatChannel,
  type CreateAgent,
  type CreateChannel,
  type CreateProject,
  type CreateSession,
  type Event,
  type Page,
  type Profile,
  type Project,
  type ProjectPurge,
  SETTINGS,
  type Session,
  type SessionAgentAdded,
  type SetLook,
  type SettingGroup,
  type SettingInfo,
  type SettingValues,
  type StoredText,
  type TextPurge,
  type UpdateAgent,
  type UpdateChannel,
  type UpdateProfile,
  type UpdateProject,
} from "@goober/protocol";
import { useSyncExternalStore } from "react";
import type { Delivery } from "../../../preload/api.ts";
import { call, hear } from "../../shell/engine.ts";
import {
  askForLimits,
  type ChangeLimits,
  type Limits,
  storeLimits,
} from "./limits.ts";
import { type Kind, Mirror, type MirrorState, type Of } from "./mirror.ts";
import { hasCode, Refusal } from "./problems.ts";
import { bringBack } from "./unsent.ts";

/** Lists leave the persona out, so it is undefined until it was asked for. */
export type AgentEntry = Agent & { persona?: StoredText | null };

/** There is one user, and one of each limit. */
const ME = "user";
const LIMITS = "limits";

/** Every page of a list. The first one is the oldest. */
export async function pages<T extends { id: string }>(
  ask: (after: { after?: number }) => Promise<Page<T>>,
): Promise<{ seq: number; items: [string, T][] }> {
  const first = await ask({});
  const items = first.items.map((item): [string, T] => [item.id, item]);
  for (let { next } = first; next !== null; ) {
    const page = await ask({ after: next });
    items.push(...page.items.map((item): [string, T] => [item.id, item]));
    next = page.next;
  }
  return { seq: first.seq, items };
}

/** Undefined for one that is gone, which is an answer and not a failure. */
export async function unlessGone<T>(
  code: string,
  ask: Promise<{ seq: number; value: T }>,
): Promise<{ seq: number; value: T | undefined }> {
  try {
    return await ask;
  } catch (error) {
    if ((error as { code?: string }).code !== code) throw error;
    return { seq: Number.MAX_SAFE_INTEGER, value: undefined };
  }
}

const agents: Kind<AgentEntry> = {
  all: () => pages<Agent>((page) => call("agent.list", page)),
  async one(id) {
    const ask = call("agent.get", { id });
    const { seq, value } = await unlessGone("agent_not_found", ask);
    return { seq, value: value && { ...value.agent, persona: value.persona } };
  },
  about: (event) =>
    event.entity_type === "agent" ? event.entity_id : undefined,
};

const channels: Kind<ChatChannel> = {
  all: () =>
    pages((page) => call("channel.list", { ...page, with_archived: true })),
  one: (id) => unlessGone("channel_not_found", call("channel.get", { id })),
  about: (event) =>
    event.entity_type === "channel" ? event.entity_id : undefined,
};

const projects: Kind<Project> = {
  all: () =>
    pages((page) => call("project.list", { ...page, with_archived: true })),
  one: (id) => unlessGone("project_not_found", call("project.get", { id })),
  about: (event) =>
    event.entity_type === "project" ? event.entity_id : projectOf(event),
};

/** The project of each workspace that was made while the app looked on. */
const made = new Map<string, string>();

/**
 * A project says how its workspace is, and events about a workspace don't say
 * whose it is. Only the first one does. It can come together with the next ones
 * before the app has asked for the project, so it is remembered.
 */
function projectOf({
  entity_type,
  entity_id,
  data,
}: Event): string | undefined {
  if (entity_type !== "workspace") return undefined;
  if (typeof data.project_id === "string") made.set(entity_id, data.project_id);
  const known = made.get(entity_id);
  if (known !== undefined) return known;
  for (const { id, workspace } of mirror.state().things.projects.values())
    if (workspace.id === entity_id) return id;
  return undefined;
}

const sessions: Kind<Session> = {
  all: () => pages((page) => call("session.list", page)),
  one: (id) => unlessGone("session_not_found", call("session.get", { id })),
  about: (event) =>
    event.entity_type === "session" ? event.entity_id : renamedBy(event),
};

/**
 * A session without a title is called by how the user began it. So what it is
 * called changes with its first message, and when a message is purged.
 */
function renamedBy({ kind, data }: Event): string | undefined {
  const isNew = kind === "message.queued";
  if (!isNew && kind !== "message.purged") return undefined;
  if (typeof data.session_id !== "string" || data.thread_id) return undefined;
  // One that isn't known yet is on its way, and may have been read before.
  const known = mirror.state().things.sessions.get(data.session_id);
  if (known?.title || (isNew && known?.first_words)) return undefined;
  return data.session_id;
}

const profile: Kind<Profile> = {
  async all() {
    const { seq, value } = await call("profile.get", {});
    return { seq, items: [[ME, value]] };
  },
  one: () => call("profile.get", {}),
  about: (event) => (event.entity_type === "profile" ? ME : undefined),
};

type Key = keyof SettingValues;
type SettingValue = SettingValues[Key];

const isLimit = (key: string) => key.startsWith("limits.");

const settings: Kind<SettingValue> = {
  async all() {
    const { seq, value } = await call("settings.get", {});
    return { seq, items: Object.entries(value) };
  },
  async one(key) {
    const { seq, value } = await call("settings.get", { keys: [key] });
    return { seq, value: value[key as Key] };
  },
  about: (event) =>
    event.entity_type === "setting" && !isLimit(event.entity_id)
      ? event.entity_id
      : undefined,
};

/**
 * `limits.get` does not say how new its answer is. So something that does is
 * asked first, and then the limits are at least that new.
 */
async function readLimits(): Promise<{ seq: number; value: Limits }> {
  const { seq } = await call("settings.get", { keys: [] });
  return { seq, value: await askForLimits() };
}

const limits: Kind<Limits> = {
  async all() {
    const { seq, value } = await readLimits();
    return { seq, items: [[LIMITS, value]] };
  },
  one: readLimits,
  about: (event) =>
    event.entity_type === "setting" && isLimit(event.entity_id)
      ? LIMITS
      : undefined,
};

const KINDS = {
  agents,
  channels,
  projects,
  sessions,
  profile,
  settings,
  limits,
};
type KindName = keyof typeof KINDS;
type State = MirrorState<typeof KINDS>;
export type Things = State["things"];

const listeners = new Set<(message: Delivery) => void>();

/**
 * Hear everything that the mirror hears, after it. There is one subscription for
 * the whole page: the mirror begins it, and begins it again after a
 * `resync_required`. See `Delivery`.
 */
export function listen(listener: (message: Delivery) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

let following = false;
/**
 * The subscription was taken on, so nothing is missed from now on. Only then is
 * the time to ask for what is there. `listen` tells when it begins and ends.
 */
export const isFollowing = (): boolean => following;

const mirror = new Mirror(
  KINDS,
  (since, handler) =>
    hear(since, (message) => {
      if (message.push === "subscribed") following = true;
      if (message.push === "resync_required") following = false;
      handler(message);
      for (const listener of listeners) listener(message);
    }),
  bringBack,
);
window.goober.onStatus(({ state }) => {
  if (state === "connected") mirror.connected();
});

// Reading ----------------------------------------------------------------------

/** For what is no component. The second one tells of every change. */
export const { state: known, watch: watchKnown } = mirror;

/** `select` has to give back the same thing while nothing has changed. */
function useMirror<T>(select: (state: State) => T): T {
  const read = () => select(mirror.state());
  return useSyncExternalStore(mirror.watch, read, read);
}

export const usePhase = (): State["phase"] => useMirror(({ phase }) => phase);

/** For what is no component. Those have `useAll` and `useOne`. */
export const watchThings = (changed: () => void): (() => void) =>
  mirror.watch(changed);
export const readAll = <N extends KindName>(name: N): Things[N] =>
  mirror.state().things[name];

/** All of a kind, by id. */
export const useAll = <N extends KindName>(name: N): Things[N] =>
  useMirror(({ things }) => things[name]);

/** Undefined when there is none with this id, or not yet: see `usePhase`. */
export const useOne = <N extends KindName>(
  name: N,
  id: string,
): Of<(typeof KINDS)[N]> | undefined =>
  useMirror(
    ({ things }) => things[name].get(id) as Of<(typeof KINDS)[N]> | undefined,
  );

const NOBODY: Profile = { name: null, call_me: null, about: null };
export const useProfile = (): Profile => useOne("profile", ME) ?? NOBODY;

/** Undefined until it is known. */
export const useSetting = <K extends Key>(
  key: K,
): SettingValues[K] | undefined =>
  useOne("settings", key) as SettingValues[K] | undefined;

/** Undefined until they are known. A null in them is one never chosen. */
export const useLimits = (): Limits | undefined => useOne("limits", LIMITS);

/** The persona too, which the list does not have. */
export const loadAgent = (id: string): void => mirror.refresh("agents", id);

// Changing ----------------------------------------------------------------------

const text = (written: string): StoredText => ({ text: written });
const textOrNone = (written: string): StoredText | null =>
  written === "" ? null : text(written);

/** What a patch changes, without the fields that the user left alone. */
const only = <T extends object>(change: T): Partial<T> =>
  Object.fromEntries(
    Object.entries(change).filter(([, value]) => value !== undefined),
  ) as Partial<T>;

export function updateProfile(change: UpdateProfile): Promise<void> {
  const fields = Object.entries(change).map(([field, written]) => [
    field,
    textOrNone(written),
  ]);
  return mirror.change(
    "profile",
    ME,
    (now) => ({ ...now, ...Object.fromEntries(fields) }),
    () => call("profile.update", change),
  );
}

// Deleting for good. Nothing shows at once here: until it is deleted it is
// there. It waits for changes that are under way, because a text that is saved
// after the deletion would stay.

export async function purgeAbout(): Promise<TextPurge> {
  await mirror.settled("profile", ME);
  return (await call("profile.purge_about", {})).value;
}

export async function createAgent(params: CreateAgent): Promise<string> {
  const { seq, value } = await call("agent.create", params);
  const { agent, persona } = value;
  mirror.put("agents", agent.id, { seq, value: { ...agent, persona } });
  return agent.id;
}

const agentCall = async (
  method: "agent.update" | "agent.archive" | "agent.restore",
  params: UpdateAgent,
) => {
  const { seq, value } = await call(method, params);
  return { seq, value: { ...value.agent, persona: value.persona } };
};

export const updateAgent = (change: UpdateAgent): Promise<void> =>
  mirror.change(
    "agents",
    change.id,
    (now) => ({
      ...now,
      ...only({
        name: change.name === undefined ? undefined : text(change.name),
        provider: change.provider,
        model: change.model,
      }),
    }),
    () => agentCall("agent.update", change),
  );

export const setAgentArchived = (
  id: string,
  archived: boolean,
): Promise<void> =>
  mirror.change(
    "agents",
    id,
    (now) => ({ ...now, archived }),
    () => agentCall(archived ? "agent.archive" : "agent.restore", { id }),
  );

/** Whether it gets to read and write the documents of a plan. */
export const setPlanDocuments = (id: string, on: boolean): Promise<void> =>
  mirror.change(
    "agents",
    id,
    (now) => ({ ...now, plan_documents: on }),
    async () => {
      const { seq, value } = await call("agent.set_plan_documents", { id, on });
      return { seq, value: { ...value.agent, persona: value.persona } };
    },
  );

/** See `purgeAbout`. */
export async function purgePersona(id: string): Promise<TextPurge> {
  await mirror.settled("agents", id);
  return (await call("agent.purge_persona", { id })).value;
}

export async function createChannel(params: CreateChannel): Promise<string> {
  const answer = await call("channel.create", params);
  mirror.put("channels", answer.value.id, answer);
  return answer.value.id;
}

export const updateChannel = (change: UpdateChannel): Promise<void> =>
  mirror.change(
    "channels",
    change.id,
    (now) => ({
      ...now,
      ...only({
        name: change.name === undefined ? undefined : text(change.name),
      }),
    }),
    () => call("channel.update", change),
  );

export const setChannelArchived = (
  id: string,
  archived: boolean,
): Promise<void> =>
  mirror.change(
    "channels",
    id,
    (now) => ({ ...now, archived }),
    () => call(archived ? "channel.archive" : "channel.restore", { id }),
  );

/** See `purgeAbout`. The channel can look archived before it is. */
export async function purgeChannel(id: string): Promise<ChannelPurge> {
  await mirror.settled("channels", id);
  return (await call("channel.purge", { id })).value;
}

/** `lead` is null when nobody is left. */
export const setChannelAgents = (
  id: string,
  agents: string[],
  lead: string | null,
): Promise<void> =>
  mirror.change(
    "channels",
    id,
    (now) => ({ ...now, agents, lead }),
    () =>
      call("channel.set_agents", {
        id,
        agents,
        ...(lead === null ? {} : { lead }),
      }),
  );

export const setLook = (
  name: "channels" | "projects",
  look: SetLook,
): Promise<void> =>
  name === "channels"
    ? mirror.change(
        "channels",
        look.id,
        (now) => ({ ...now, ...look }),
        () => call("channel.set_look", look),
      )
    : mirror.change(
        "projects",
        look.id,
        (now) => ({ ...now, ...look }),
        () => call("project.set_look", look),
      );

export async function createProject(params: CreateProject): Promise<string> {
  const answer = await call("project.create", params);
  mirror.put("projects", answer.value.id, answer);
  return answer.value.id;
}

export const updateProject = (change: UpdateProject): Promise<void> =>
  mirror.change(
    "projects",
    change.id,
    (now) => ({
      ...now,
      ...only({
        name: change.name === undefined ? undefined : text(change.name),
        coding_tool:
          change.coding_tool === "" ? null : (change.coding_tool as never),
      }),
    }),
    () => call("project.update", change),
  );

/** Whether its agents may read its files. Who gets that is said before. */
export const setAgentReading = (id: string, on: boolean): Promise<void> =>
  mirror.change(
    "projects",
    id,
    (now) => ({ ...now, agent_reading: on ? "on" : "off" }),
    () => call("project.set_agent_reading", { id, on }),
  );

/** Whether its agents suggest tasks. What that costs is said before. */
export const setTasksSuggest = (
  id: string,
  tasks_suggest: boolean,
): Promise<void> =>
  mirror.change(
    "projects",
    id,
    (now) => ({ ...now, tasks_suggest }),
    () => call("project.set_tasks_suggest", { id, tasks_suggest }),
  );

/** Whether its agents bring questions to the user. What that costs is said before. */
export const setDecisionsSuggest = (
  id: string,
  decisions_suggest: boolean,
): Promise<void> =>
  mirror.change(
    "projects",
    id,
    (now) => ({ ...now, decisions_suggest }),
    () => call("project.set_decisions_suggest", { id, decisions_suggest }),
  );

export const moveProject = (id: string, channel_id: string): Promise<void> =>
  mirror.change(
    "projects",
    id,
    (now) => ({ ...now, channel_id }),
    () => call("project.move", { id, channel_id }),
  );

/**
 * The whole list goes to the engine. So `next` gets it when its turn has come,
 * with what every change before this one has made of it.
 */
const changeProjectAgents = (
  id: string,
  next: (now: readonly string[]) => string[],
): Promise<void> =>
  mirror.change(
    "projects",
    id,
    (now) => now,
    () => {
      const now = mirror.state().things.projects.get(id)?.agents ?? [];
      return call("project.set_agents", { id, agents: next(now) });
    },
  );

/** In this project only, after those that are. */
export const addProjectAgent = (id: string, agent: string): Promise<void> =>
  changeProjectAgents(id, (now) => [...without(now, agent), agent]);

/** Gives a function that puts the agent back where it was. */
export async function removeProjectAgent(
  id: string,
  agent: string,
): Promise<() => Promise<void>> {
  let place = 0;
  await changeProjectAgents(id, (now) => {
    place = now.indexOf(agent);
    return without(now, agent);
  });
  return () =>
    changeProjectAgents(id, (now) =>
      without(now, agent).toSpliced(place, 0, agent),
    );
}

const without = (agents: readonly string[], agent: string): string[] =>
  agents.filter((each) => each !== agent);

/**
 * Look whether the folder of a workspace is there. What is new comes as an
 * event. This says whether it is gone, or that nobody can tell.
 */
export async function findWorkspace(
  id: string,
): Promise<"there" | "gone" | "unknown"> {
  const { returned, unknown } = await call("workspace.check", { id });
  if (unknown.includes(id)) return "unknown";
  return returned.includes(id) ? "there" : "gone";
}

/** Opening looks at the folder first, so it does not show before it is done. */
export const setProjectOpen = (id: string, open: boolean): Promise<void> =>
  mirror.change(
    "projects",
    id,
    (now) => (open ? now : { ...now, state: "closed" }),
    () => call(open ? "project.reopen" : "project.close", { id }),
  );

/** See `purgeAbout`. The project can look closed before it is. */
export async function purgeProject(id: string): Promise<ProjectPurge> {
  await mirror.settled("projects", id);
  return (await call("project.purge", { id })).value;
}

export async function createSession(params: CreateSession): Promise<string> {
  const answer = await call("session.create", params);
  mirror.put("sessions", answer.value.id, answer);
  return answer.value.id;
}

/**
 * After those it has. The answer says whether a provider gets to read the
 * session that has had none of it, which has to be said before the agent is
 * asked anything.
 */
export async function addSessionAgent(
  session: string,
  agent: string,
): Promise<SessionAgentAdded> {
  await mirror.settled("sessions", session);
  const answer = await call("session.add_agent", {
    session_id: session,
    agent_id: agent,
  });
  mirror.put("sessions", session, {
    seq: answer.seq,
    value: answer.value.session,
  });
  return answer.value;
}

/** An empty title takes it away. */
export const renameSession = (id: string, title: string): Promise<void> =>
  mirror.change(
    "sessions",
    id,
    (now) => ({ ...now, title: textOrNone(title) }),
    () => call("session.rename", { id, title }),
  );

const SESSION = {
  open: "session.reopen",
  closed: "session.close",
  archived: "session.archive",
} as const;

export const setSessionState = (
  id: string,
  state: Session["state"],
): Promise<void> =>
  mirror.change(
    "sessions",
    id,
    (now) => ({ ...now, state }),
    () => call(SESSION[state], { id }),
  );

/**
 * Once the engine has whatever the page shows already of this project and of
 * sessions. One that was opened again a moment ago is closed for it until then,
 * and it would refuse what the user wants to do there.
 */
export const placesSettled = async (project: string): Promise<void> => {
  await Promise.all([mirror.settled("projects", project), sessionsSettled()]);
};

/** Once the engine has every change of a session that the page shows already. */
export const sessionsSettled = (): Promise<void> =>
  mirror.settledAll("sessions");

/** Null goes back to the default. */
export const setSetting = <K extends Key>(
  key: K,
  value: SettingValues[K] & (boolean | number | string),
): Promise<void> =>
  mirror.change(
    "settings",
    key,
    () => value,
    async () => {
      const { seq, value: done } = await call("settings.set", { key, value });
      return { seq, value: done.values[key] as SettingValue };
    },
  );

/** The same for one that only a method of its own can change. */
export const changeSetting = <K extends Key>(
  key: K,
  value: SettingValues[K] & (boolean | number | string),
  change: () => Promise<unknown>,
): Promise<void> =>
  mirror.change(
    "settings",
    key,
    () => value,
    async () => {
      await change();
      const { seq, value: now } = await settings.one(key);
      return { seq, value: now ?? value };
    },
  );

/** Those of a group that `settings.reset` puts back to their defaults. */
export const keysOf = (group: SettingGroup): Key[] =>
  (Object.entries(SETTINGS) as [Key, SettingInfo][])
    .filter(([, info]) => info.group === group && !info.user_only)
    .map(([key]) => key);

/**
 * Put a whole group back. One request does all of it, after the changes that
 * are under way. Gives a function that takes it back, if there was anything to
 * change.
 */
export async function resetSettings(
  group: SettingGroup,
): Promise<(() => Promise<void>) | undefined> {
  const keys = keysOf(group);
  const answer = Promise.all(
    keys.map((key) => mirror.settled("settings", key)),
  ).then(() => call("settings.reset", { group }));
  await Promise.all(
    keys.map((key) =>
      mirror.change(
        "settings",
        key,
        () => (SETTINGS[key] as { default: SettingValue }).default,
        async () => {
          const { seq, value } = await answer;
          return { seq, value: value.values[key] as SettingValue };
        },
      ),
    ),
  );
  const { change_ids } = (await answer).value;
  if (change_ids.length === 0) return undefined;
  return async () => {
    let refusal: unknown;
    let undone = 0;
    for (const change_id of change_ids)
      try {
        const { seq, value } = await call("settings.undo", { change_id });
        for (const [key, now] of Object.entries(value.values))
          mirror.put("settings", key, { seq, value: now as SettingValue });
        undone += 1;
      } catch (error) {
        // One that was changed again since stays, and the others go back.
        if (!hasCode(error, "setting_changed_since")) throw error;
        refusal = error;
      }
    if (refusal === undefined) return;
    throw undone === 0
      ? refusal
      : new Refusal(
          "What you changed since then stays. The rest is back as it was.",
        );
  };
}

const SITES = "links.allowed_sites";

/**
 * Whether links to this site open without a question. `host` is the `hostname`
 * of an address. Does not show before it is stored, as with the limits.
 */
export const setSiteAllowed = (host: string, allowed: boolean): Promise<void> =>
  mirror.change(
    "settings",
    SITES,
    (now) => now,
    async () => {
      const method = allowed ? "links.allow_site" : "links.remove_site";
      const { seq, value } = await call(method, { host });
      return { seq, value: value.values[SITES] as SettingValue };
    },
  );

const LITELLM_MODELS = "litellm.models";

/**
 * Which models of the user's LiteLLM agents may use. The whole list goes to the
 * engine, so `next` gets it when its turn has come. Does not show before it is
 * stored, as with the limits.
 */
export const changeLiteLlmModels = (
  next: (now: readonly string[]) => string[],
): Promise<void> =>
  mirror.change(
    "settings",
    LITELLM_MODELS,
    (now) => now,
    async () => {
      const now = mirror.state().things.settings.get(LITELLM_MODELS);
      const models = next((now ?? []) as readonly string[]);
      const { seq, value } = await call("litellm.set_models", { models });
      return { seq, value: value.values[LITELLM_MODELS] as SettingValue };
    },
  );

const FOLDED = "ui.folded";

/**
 * Which channels and projects are folded in the sidebar. `next` gets what is there
 * when its turn has come, because all of it goes to the engine.
 */
export const changeFolded = (
  next: (now: readonly string[]) => string[],
): Promise<void> =>
  mirror.change(
    "settings",
    FOLDED,
    (now) => next((now ?? []) as string[]),
    async () => {
      const now = mirror.state().things.settings.get(FOLDED);
      const { seq, value } = await call("settings.set", {
        key: FOLDED,
        value: next((now ?? []) as string[]),
      });
      return { seq, value: value.values[FOLDED] as SettingValue };
    },
  );

const LAST_CHOICES = "workspaces.last_choices";
type LastChoices = SettingValues[typeof LAST_CHOICES];

/**
 * How the last project from each repository was begun. `next` gets what is there
 * when its turn has come, because all of it goes to the engine. With `isForGood`
 * nothing stays there of what is replaced.
 */
export const changeLastChoices = (
  next: (now: LastChoices) => LastChoices,
  isForGood = false,
): Promise<void> =>
  mirror.change(
    "settings",
    LAST_CHOICES,
    (now) => next((now ?? {}) as LastChoices),
    async () => {
      const now = mirror.state().things.settings.get(LAST_CHOICES);
      if (isForGood) await call("settings.purge", { key: LAST_CHOICES });
      const { seq, value } = await call("settings.set", {
        key: LAST_CHOICES,
        value: next((now ?? {}) as LastChoices),
      });
      return { seq, value: value.values[LAST_CHOICES] as SettingValue };
    },
  );

/** Does not show before it is stored. Nobody should rely on a limit that isn't. */
export const setLimits = (change: ChangeLimits): Promise<void> =>
  mirror.change(
    "limits",
    LIMITS,
    (now) => now,
    async () => {
      await storeLimits(change);
      return readLimits();
    },
  );
