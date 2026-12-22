// What terminals are called that the user has not named: "Terminal 3" is the
// third that was opened in its project, or in the home folder. So every window
// says the same, a name never changes by itself, and none is given out twice.

import type { StoredText, Terminal } from "@goober/protocol";
import { marked } from "../../identifiers/names.tsx";

type Counted = Pick<
  Terminal,
  "id" | "project_id" | "owner" | "created_at" | "name"
>;

export function numbersOf(
  terminals: Iterable<Counted>,
): ReadonlyMap<string, number> {
  const shells = [...terminals].filter(({ owner }) => owner === "shell");
  shells.sort((a, b) => a.created_at - b.created_at || (a.id < b.id ? -1 : 1));
  const counts = new Map<string | null, number>();
  return new Map(
    shells.map(({ id, project_id }) => {
      const number = (counts.get(project_id) ?? 0) + 1;
      counts.set(project_id, number);
      return [id, number];
    }),
  );
}

/** What the user calls it. Undefined when they don't, or it was deleted. */
export const ownName = (
  name: StoredText | null | undefined,
): string | undefined =>
  name && name !== "purged" ? marked(name.text) : undefined;

/** The number says the most, so it is the end that is never cut. */
export const defaultName = (
  number: number | undefined,
): { name: string; tail?: string } =>
  number === undefined
    ? { name: "Terminal" }
    : { name: "Terminal", tail: ` ${number}` };
