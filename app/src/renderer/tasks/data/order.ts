// Where a task goes when the user moves it. The list has one order for the whole
// project, and a plan shows some of it. The engine has the last word: this is so
// that the page can say at once what is wrong, with the numbers.

import type { Task } from "@goober/protocol";

type Placed = Pick<Task, "id" | "number" | "after">;

/**
 * The task that it is to stand before, or null for the end of the whole list.
 * Undefined when it stays where it is. `to` counts among those that are shown,
 * without the task itself.
 */
export function placeOfMove(
  all: readonly Placed[],
  shown: readonly Placed[],
  id: string,
  to: number,
): string | null | undefined {
  const at = shown.findIndex((task) => task.id === id);
  const others = shown.filter((task) => task.id !== id);
  const wanted = Math.min(Math.max(to, 0), others.length);
  if (at < 0 || wanted === at) return undefined;
  const next = others[wanted];
  if (next !== undefined) return next.id;
  // After the last one of this plan, and before what others have below it.
  const rest = all.filter((task) => task.id !== id);
  const last = rest.findIndex((task) => task.id === others.at(-1)?.id);
  return rest[last + 1]?.id ?? null;
}

/** The two tasks that would stand the wrong way round. */
export interface WrongWay {
  later: number;
  earlier: number;
}

export function wrongWay(
  all: readonly Placed[],
  id: string,
  before: string | null,
): WrongWay | undefined {
  const own = all.find((task) => task.id === id);
  if (own === undefined) return undefined;
  const rest = all.filter((task) => task.id !== id);
  const found = rest.findIndex((task) => task.id === before);
  const at = found < 0 ? rest.length : found;
  const [above, below] = [rest.slice(0, at), rest.slice(at)];
  const earlier = below.find((task) => own.after.includes(task.id));
  if (earlier) return { later: own.number, earlier: earlier.number };
  const later = above.find((task) => task.after.includes(id));
  return later && { later: later.number, earlier: own.number };
}

/**
 * What it can come after: what stands above it in this plan. The engine takes no
 * other, so that no two tasks can wait for each other.
 */
export const above = <T extends Placed>(shown: readonly T[], id: string): T[] =>
  shown.slice(
    0,
    Math.max(
      0,
      shown.findIndex((task) => task.id === id),
    ),
  );
