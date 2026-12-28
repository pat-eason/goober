// What the list shows before anything is typed: where the user was last, the coding
// tools that run, and what can be begun. Narrowed to a kind, everything of it that
// the app knows anyway.

import {
  agentRow,
  channelRow,
  type Known,
  projectRow,
  sessionRow,
} from "./known.ts";
import {
  EMPTY,
  type Entry,
  type Group,
  KINDS,
  type Kind,
  type Listing,
  MOST,
  type Row,
} from "./results.ts";

/** So many sessions to go back to, and so many tools. */
const RECENT = 5;
const RUNNING = 5;

export const entryRow = ({ id, kind, label, about }: Entry): Row => ({
  key: `${kind} ${id}`,
  kind,
  id,
  name: { text: label.text, marks: [] },
  about: { text: about.text, marks: [] },
});

export function browse({
  only,
  recent,
  here,
  running,
  everythingThatRuns,
  beginnings,
  entries,
  known: { sessions, projects, channels, agents },
}: {
  only: Kind | undefined;
  /** The sessions as they were used. Undefined while the engine has not said. */
  recent: readonly string[] | undefined;
  /** The session that is open. Nobody has to go there. */
  here: string | undefined;
  /** The coding tools, in the order to show them in. */
  running: readonly Entry[];
  /** Leads to those that there is no room for. */
  everythingThatRuns: Entry;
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
    const tools = running.slice(0, RUNNING).map(entryRow);
    if (running.length > RUNNING) tools.push(entryRow(everythingThatRuns));
    const groups: Group[] = [
      { id: "recent", label: "Recent sessions", rows: last },
      { id: "running", label: "Running", rows: tools },
      { id: "action", label: "Actions", rows: beginnings.map(entryRow) },
    ];
    const shown = groups.filter(({ rows }) => rows.length > 0);
    return { groups: shown, total: shown.flatMap(({ rows }) => rows).length };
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
          .map((project) => projectRow(project));
      case "channel":
        return [...channels.values()]
          .filter(({ archived }) => !archived)
          .map((channel) => channelRow(channel));
      case "agent":
        return [...agents.values()]
          .filter(({ archived }) => !archived)
          .map((agent) => agentRow(agent));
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
