// Which items are one line on Home. What a restart of the Mac or of Goober ends is
// one thing that has happened, however many tools were at work.

import type { DrawnItem } from "./data/drawn.ts";

/** Two are read as fast as a line about them. */
const MANY = 3;

export interface Entry {
  first: DrawnItem;
  /** More than one only where they are one line. */
  items: readonly DrawnItem[];
  /** There is one more of the kind, which is shown by itself. */
  isMore: boolean;
}

/** `going` are those that the user goes on with right now, one after the other. */
const isCutOff =
  (going: ReadonlySet<string>) =>
  ({ item, isOver }: DrawnItem): boolean =>
    item.kind === "run_cut_off" && (!isOver || going.has(item.id));

/**
 * In the same order, and those that are together where the first of them is. The
 * one that is `alone` is no part of them: it is open, and the rest are a line
 * below it.
 */
export function entriesOf(
  items: readonly DrawnItem[],
  alone: string | undefined,
  going: ReadonlySet<string> = new Set(),
): Entry[] {
  const cut = items.filter(isCutOff(going));
  const rest = cut.filter(({ item }) => item.id !== alone);
  const isMore = rest.length < cut.length;
  return items.flatMap((it) => {
    if (cut.length < MANY || !rest.includes(it))
      return { first: it, items: [it], isMore: false };
    return it === rest[0] ? { first: it, items: rest, isMore } : [];
  });
}
