// What the list shows before anything is typed: where the user was last, and what
// can be begun. Narrowed to a kind, everything of it that the app knows anyway.

import type {
  ChatChannel,
  Project,
  SearchHit,
  SearchKind,
  Session,
  StoredText,
} from "@goober/protocol";
import type { AgentEntry } from "../../nav/data/workspace.ts";
import {
  EMPTY,
  type Entry,
  type Group,
  KINDS,
  type Kind,
  type Listing,
  MOST,
  type Row,
  sessionRow,
} from "./results.ts";

/** So many sessions to go back to. */
const RECENT = 5;

/** What the mirror has. */
export interface Known {
  sessions: ReadonlyMap<string, Session>;
  projects: ReadonlyMap<string, Project>;
  channels: ReadonlyMap<string, ChatChannel>;
  agents: ReadonlyMap<string, AgentEntry>;
}

export const entryRow = ({ id, kind, label, about }: Entry): Row => ({
  key: `${kind} ${id}`,
  kind,
  id,
  name: { text: label.text, marks: [] },
  about: about.text,
});

function thingRow(
  kind: SearchKind,
  id: string,
  name: StoredText | null,
  about: Partial<SearchHit>,
): Row {
  const title =
    name && name !== "purged" ? { text: name.text, marks: [] } : null;
  const hit: SearchHit = {
    id,
    title,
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
  return { key: `${kind} ${id}`, kind, hit, name: title };
}

export function browse({
  only,
  recent,
  here,
  beginnings,
  entries,
  known: { sessions, projects, channels, agents },
}: {
  only: Kind | undefined;
  /** The sessions as they were used. Undefined while the engine has not said. */
  recent: readonly string[] | undefined;
  /** The session that is open. Nobody has to go there. */
  here: string | undefined;
  beginnings: readonly Entry[];
  entries: readonly Entry[];
  known: Known;
}): Listing {
  if (only === undefined) {
    // Not the actions alone, which would move down a moment later.
    if (recent === undefined) return EMPTY;
    const last = recent
      .filter((id) => id !== here)
      .flatMap((id) => sessions.get(id) ?? [])
      .slice(0, RECENT)
      .map((session) => sessionRow(session));
    const groups: Group[] = [
      { id: "recent", label: "Recent sessions", rows: last },
      { id: "action", label: "Actions", rows: beginnings.map(entryRow) },
    ];
    const shown = groups.filter(({ rows }) => rows.length > 0);
    return { groups: shown, total: last.length + beginnings.length };
  }
  const isOpen = ({ state }: { state: string }) => state === "open";
  const rows = ((): Row[] => {
    switch (only) {
      case "session":
        return [...sessions.values()]
          .filter(isOpen)
          .sort((a, b) => b.created_at - a.created_at)
          .map((session) => sessionRow(session));
      case "project":
        return [...projects.values()]
          .filter(isOpen)
          .map(({ id, name, channel_id }) =>
            thingRow("project", id, name, { channel_id }),
          );
      case "channel":
        return [...channels.values()]
          .filter(({ archived }) => !archived)
          .map(({ id, name }) => thingRow("channel", id, name, {}));
      case "agent":
        return [...agents.values()]
          .filter(({ archived }) => !archived)
          .map(({ id, name, handle }) => {
            const text = handle === "purged" ? "" : handle.text;
            return thingRow("agent", id, name, {
              excerpt: { text, marks: [] },
            });
          });
      case "setting":
        return entries.filter(({ kind }) => kind === "setting").map(entryRow);
      default:
        // Nobody could read through all that was ever said.
        return [];
    }
  })();
  if (rows.length === 0) return EMPTY;
  const label = KINDS.find(({ id }) => id === only)?.label ?? "";
  // There are more settings than that, and all of them are here.
  const shown = only === "setting" ? rows : rows.slice(0, MOST);
  return { groups: [{ id: only, label, rows: shown }], total: rows.length };
}
