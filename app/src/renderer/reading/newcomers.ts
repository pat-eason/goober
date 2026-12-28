// Agents that bring a new company into a project whose files agents may read: they
// join it, or change what they answer with. The user's yes holds for them too, but
// whoever said it was told of others. So the user is told, and asked nothing.

import type { ChatChannel, Project, Session } from "@goober/protocol";
import { DATA_CONTROLS, OPT_OUT } from "../chatgpt/words.ts";
import { plainName } from "../identifiers/names.tsx";
import { withAgent } from "../nav/data/arrange.ts";
import {
  type AgentEntry,
  moveProject,
  readAll,
  setChannelAgents,
  useAll,
  useSetting,
} from "../nav/data/workspace.ts";
import { toast } from "../settings/parts/messages.ts";
import { BEHIND, isPlan, LITELLM } from "../settings/providers.ts";
import { call } from "../shell/engine.ts";
import { canAlsoRead } from "./words.ts";

/** One agent, or several with the same provider. */
export interface Comers {
  names: readonly string[];
  /** Nothing for one that isn't there yet. */
  ids?: readonly string[];
  /** The one that they come with. Undefined while none is chosen. */
  provider: string | undefined;
}

/** The projects that it is about. */
export type Where =
  /** They are about to join this one, or a session in it. */
  | { project: string }
  /** They are about to join this one, and with it every project in it. */
  | { channel: string }
  /** They have just joined it. */
  | { nowIn: string }
  /** Wherever they are, because they are about to get another provider. */
  | "everywhere"
  | "nowhere";

type Within = Pick<
  Project,
  "id" | "name" | "channel_id" | "agents" | "state" | "agent_reading"
>;

export interface World {
  projects: ReadonlyMap<string, Within>;
  channels: ReadonlyMap<string, Pick<ChatChannel, "agents">>;
  sessions: ReadonlyMap<
    string,
    Pick<Session, "project_id" | "agents" | "state">
  >;
  agents: ReadonlyMap<string, Pick<AgentEntry, "provider" | "archived">>;
}

/** As the engine counts them when it says who gets what is read. */
function everybodyIn(
  { id, agents, channel_id }: Within,
  { channels, sessions }: World,
): ReadonlySet<string> {
  const all = new Set(agents);
  for (const each of channels.get(channel_id)?.agents ?? []) all.add(each);
  for (const { project_id, state, agents } of sessions.values())
    if (project_id === id && state === "open")
      for (const each of agents) all.add(each);
  return all;
}

const isMeant = (where: Exclude<Where, string>, project: Within): boolean =>
  "channel" in where
    ? where.channel === project.channel_id
    : ("project" in where ? where.project : where.nowIn) === project.id;

const companyOf = (provider: string): string =>
  isPlan(provider) ? BEHIND[provider] : provider;

/**
 * Whether an agent with `now` brings nothing new to where one with `before` is. On a
 * ChatGPT plan OpenAI may learn from what is read, and with a key it may not.
 */
const isTheSame = (before: string, now: string): boolean =>
  before === now || (now !== "chatgpt" && companyOf(before) === companyOf(now));

/** The open projects with a yes where this provider brings a new company. */
export function newlyReadable(
  world: World,
  { ids = [], provider }: Pick<Comers, "ids" | "provider">,
  where: Where,
): Within[] {
  if (provider === undefined || where === "nowhere") return [];
  return [...world.projects.values()].filter((project) => {
    if (project.agent_reading !== "on" || project.state !== "open")
      return false;
    if (where !== "everywhere" && !isMeant(where, project)) return false;
    const all = everybodyIn(project, world);
    if (where === "everywhere" && !ids.some((id) => all.has(id))) return false;
    // Once they have joined they are no proof that it was there before them.
    const joined = where !== "everywhere" && "nowIn" in where ? ids : [];
    return ![...all].some((id) => {
      const other = joined.includes(id) ? undefined : world.agents.get(id);
      return other?.archived === false && isTheSame(other.provider, provider);
    });
  });
}

function say(
  world: World,
  address: string | null,
  comers: Comers,
  where: Where,
): string | undefined {
  const { names, provider } = comers;
  const projects = newlyReadable(world, comers, where);
  if (provider === undefined || projects.length === 0) return undefined;
  return canAlsoRead(
    names,
    projects.map(({ name }) => plainName(name)),
    { provider, address: provider === LITELLM ? address : null },
  );
}

/** What to say about the files. Undefined where there is nothing new about them. */
export function useNewReader(comers: Comers, where: Where): string | undefined {
  const world = {
    projects: useAll("projects"),
    channels: useAll("channels"),
    sessions: useAll("sessions"),
    agents: useAll("agents"),
  };
  const address = useSetting("litellm.address") ?? null;
  return say(world, address, comers, where);
}

/**
 * The same where nobody draws it: for one agent, or for several and one project. One
 * sentence for each company.
 */
function sayNow(agents: readonly AgentEntry[], where: Where): Said {
  const world = {
    projects: readAll("projects"),
    channels: readAll("channels"),
    sessions: readAll("sessions"),
    agents: readAll("agents"),
  };
  const address = readAll("settings").get("litellm.address");
  const news = agents.filter(
    ({ id, provider }) =>
      newlyReadable(world, { ids: [id], provider }, where).length > 0,
  );
  const said = new Map<string, string | undefined>();
  for (const { provider } of news) {
    const company = companyOf(provider);
    if (said.has(company)) continue;
    const theirs = news.filter((it) => companyOf(it.provider) === company);
    const names = theirs.map(({ name }) => plainName(name));
    const ids = theirs.map(({ id }) => id);
    said.set(
      company,
      say(
        world,
        typeof address === "string" ? address : null,
        { names, ids, provider },
        where,
      ),
    );
  }
  return {
    said: [...said.values()].filter((each) => each !== undefined),
    mayTrain: news.some(({ provider }) => provider === "chatgpt"),
  };
}

interface Said {
  said: readonly string[];
  /** One of them is on a ChatGPT plan. */
  mayTrain: boolean;
}

/**
 * For what saves at once: said right after, with a way back if there is one. Later it
 * stands in the settings of each project.
 */
async function tell(
  { said, mayTrain }: Said,
  undo: (() => Promise<void>) | undefined,
): Promise<void> {
  if (said.length === 0) return;
  // In the engine's own words. Without them the rest is said all the same.
  const training = mayTrain
    ? await call("chatgpt.sign_in_notice", {}).then(
        ({ training }) => training,
        () => undefined,
      )
    : undefined;
  toast({
    text: [...said, training].filter(Boolean).join(" "),
    ...(training !== undefined && {
      link: { label: OPT_OUT, href: DATA_CONTROLS },
    }),
    ...(undo && { undo }),
  });
}

/** The switch of an agent in a channel. */
export async function switchInChannel(
  { id: channel, agents, lead }: Pick<ChatChannel, "id" | "agents" | "lead">,
  agent: AgentEntry,
  isIn: boolean,
): Promise<void> {
  const { id } = agent;
  const news = sayNow(isIn ? [agent] : [], { channel });
  await setChannelAgents(channel, ...withAgent(agents, lead, id, isIn));
  // Only the switch. Whatever else has changed since then stays.
  await tell(news, async () => {
    const now = readAll("channels").get(channel);
    if (now?.agents.includes(id))
      await setChannelAgents(
        channel,
        ...withAgent(now.agents, now.lead, id, false),
      );
  });
}

/** A project goes to another channel, and the agents of that one join it. */
export async function moveToChannel(
  { id: project, channel_id: before }: Pick<Project, "id" | "channel_id">,
  channel: string,
): Promise<void> {
  const agents = readAll("agents");
  const channels = readAll("channels");
  const joining = (channels.get(channel)?.agents ?? []).flatMap((id) => {
    const agent = agents.get(id);
    return agent === undefined || agent.archived ? [] : [agent];
  });
  const news = sayNow(joining, { project });
  // Nothing can go back to a channel without a name.
  const canGoBack = channels.get(before)?.name !== "purged";
  await moveProject(project, channel);
  await tell(
    news,
    canGoBack
      ? async () => {
          if (readAll("projects").get(project)?.channel_id === channel)
            await moveProject(project, before);
        }
      : undefined,
  );
}
