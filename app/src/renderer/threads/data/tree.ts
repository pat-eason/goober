// The threads of a session as a tree, and what follows from where one is in it.
// Nothing here asks the engine anything.

import { CHAT_LIMITS, type Thread, type ThreadStatus } from "@goober/protocol";

/** By id, in the order in which they branched off. */
export type Threads = ReadonlyMap<string, Thread>;

export interface Row {
  thread: Thread;
  /** 1 for one that branched from the main line. */
  level: number;
  /** Which one of the session it is, counted from 1. Agents are told the same. */
  number: number;
  /** Which one of those beside it, and how many they are. */
  place: number;
  of: number;
  /**
   * For each level above, from the main line down, whether another row of that
   * level comes further below. So a line of the drawing goes on there.
   */
  goesOn: readonly boolean[];
}

/** Nothing can be said in it any more. */
export const isOver = (status: ThreadStatus): boolean =>
  status !== "open" && status !== "parked";

/** Each thread is followed by those that branched from it. */
export function rowsOf(threads: Threads): Row[] {
  const numbers = new Map([...threads.keys()].map((id, at) => [id, at + 1]));
  const below = Map.groupBy(threads.values(), ({ parent_thread_id: id }) =>
    // One whose parent is not here yet is shown all the same.
    id !== null && threads.has(id) ? id : null,
  );
  const rows: Row[] = [];
  // A list and not a function that calls itself, however deep they go.
  const next = (parent: string | null, level: number, above: boolean[]) =>
    (below.get(parent) ?? [])
      .map((thread, at, all): Row => {
        const place = at + 1;
        return {
          thread,
          level,
          number: numbers.get(thread.id) ?? 0,
          place,
          of: all.length,
          goesOn: [...above, place < all.length],
        };
      })
      .toReversed();
  const due = next(null, 1, []);
  for (let row = due.pop(); row; row = due.pop()) {
    rows.push(row);
    due.push(...next(row.thread.id, row.level + 1, [...row.goesOn]));
  }
  return rows;
}

/** This thread and those that it is in, from the main line down. */
export function chainOf(threads: Threads, id: string): Thread[] {
  const chain: Thread[] = [];
  for (let at = threads.get(id); at; ) {
    // A parent is always older, so this ends. It does too if that were wrong.
    if (chain.includes(at)) break;
    chain.unshift(at);
    at = threads.get(at.parent_thread_id ?? "");
  }
  return chain;
}

/**
 * Where the result of a thread goes: to the line it branched from, or if that is
 * over, to the nearest one above that is not. Undefined is the main line. The
 * engine decides it when it happens, by the same rule.
 */
export function targetOf(
  threads: Threads,
  id: string,
): { into: Thread | undefined; over: Thread | undefined } {
  const above = chainOf(threads, id).slice(0, -1).reverse();
  const into = above.find(({ status }) => !isOver(status));
  const [parent] = above;
  return { into, over: parent === into ? undefined : parent };
}

/** Whether a thread can branch from what is said in one of this level. */
export const canBranch = (level: number): boolean =>
  level < CHAT_LIMITS.threadDepth;

/** How many there are, and how many of them still go on. */
export function countOf(threads: Threads): { all: number; open: number } {
  let open = 0;
  for (const { status } of threads.values()) if (status === "open") open++;
  return { all: threads.size, open };
}
