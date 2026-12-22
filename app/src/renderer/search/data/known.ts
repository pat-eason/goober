// What the app has names for by itself, as rows like those of the engine. They
// are what the list shows before anything is typed, and all there is of them
// while there is no engine to ask.

import type {
  ChatChannel,
  Project,
  SearchHit,
  SearchKind,
  Session,
  StoredText,
} from "@goober/protocol";
import type { AgentEntry } from "../../nav/data/workspace.ts";
import type { Row } from "./results.ts";
import { Searchable } from "./words.ts";

/** What the mirror has. */
export interface Known {
  sessions: ReadonlyMap<string, Session>;
  projects: ReadonlyMap<string, Project>;
  channels: ReadonlyMap<string, ChatChannel>;
  agents: ReadonlyMap<string, AgentEntry>;
}

type Thing = Session | Project | ChatChannel | AgentEntry;

const textOf = (text: StoredText | null): string =>
  text && text !== "purged" ? text.text : "";

const names = new WeakMap<Thing, readonly Searchable[]>();

/**
 * What it is called. The handle of an agent is as good as its name. Kept,
 * because there can be thousands and each key press looks through all.
 */
export function namesOf(it: Thing): readonly Searchable[] {
  const known = names.get(it);
  if (known) return known;
  const texts =
    "title" in it
      ? [it.title ? textOf(it.title) : (it.first_words ?? "")]
      : [textOf(it.name), "handle" in it ? textOf(it.handle) : ""];
  const all = texts
    .filter((text) => text !== "")
    .map((text) => new Searchable(text));
  names.set(it, all);
  return all;
}

function rowOf(
  kind: SearchKind,
  it: Thing,
  words: readonly string[],
  about: Partial<SearchHit>,
): Row {
  const [name] = namesOf(it);
  const hit: SearchHit = {
    id: it.id,
    title: null,
    excerpt: null,
    state: "open",
    channel_id: null,
    project_id: null,
    session_id: null,
    session_title: null,
    session_first_words: null,
    thread_id: null,
    author: null,
    agent_id: null,
    created_at: null,
    ...about,
  };
  return {
    key: `${kind} ${it.id}`,
    kind,
    hit,
    name: name?.marked(words) ?? null,
  };
}

/** With the letters marked that match `words`. */
type ToRow<T> = (it: T, words?: readonly string[]) => Row;

export const sessionRow: ToRow<Session> = (it, words = []) => {
  const { state, project_id, first_words, created_at } = it;
  const about = { state, project_id, created_at };
  return rowOf("session", it, words, {
    ...about,
    session_first_words: first_words,
  });
};

export const projectRow: ToRow<Project> = (it, words = []) =>
  rowOf("project", it, words, { state: it.state, channel_id: it.channel_id });

const archivedOr = (archived: boolean) => (archived ? "archived" : "open");

export const channelRow: ToRow<ChatChannel> = (it, words = []) =>
  rowOf("channel", it, words, { state: archivedOr(it.archived) });

export const agentRow: ToRow<AgentEntry> = (it, words = []) => {
  const handle = new Searchable(textOf(it.handle)).marked(words);
  const state = archivedOr(it.archived);
  return rowOf("agent", it, words, { state, excerpt: handle });
};
