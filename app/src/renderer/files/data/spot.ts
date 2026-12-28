// Where somebody is in a text, by what is there and not by how far down it is. So
// they are at the same place when there are more lines around it, or fewer.

import type { Row } from "./lines.ts";
import type { Places } from "./places.ts";

export interface Spot {
  kind: Exclude<Row["kind"], "part">;
  number: number;
  /** How far below the top of what is seen it is, in pixels. */
  below: number;
}

interface Seen {
  top: number;
  room: number;
}

const isChanged = (row: Row | undefined): boolean =>
  row?.kind === "added" || row?.kind === "removed";

/** The row of the first change on screen, or else of the first line. */
export function rowOnScreen(
  rows: readonly Row[],
  places: Places,
  { top, room }: Seen,
): number | undefined {
  const from = places.firstBelow(top);
  const to = Math.max(from + 1, places.at(top + room));
  const seen = rows.slice(from, to);
  const first = Math.max(seen.findIndex(isChanged), 0);
  const at = seen.findIndex(({ kind }, at) => at >= first && kind !== "part");
  return at < 0 ? undefined : from + at;
}

/** What is there. */
export function spotAt(
  rows: readonly Row[],
  places: Places,
  seen: Seen,
): Spot | undefined {
  const at = rowOnScreen(rows, places, seen);
  const row = at === undefined ? undefined : rows[at];
  if (at === undefined || row === undefined || row.kind === "part")
    return undefined;
  const { kind, number } = row;
  return { kind, number, below: places.topOf(at) - seen.top };
}

/** How far down the text has to be for that. */
export function topOf(
  rows: readonly Row[],
  { kind, number, below }: Spot,
  places: Places,
): number {
  let at = rows.findIndex((row) => row.kind === kind && row.number === number);
  // That line isn't there any more, or it is one of those that are left out.
  if (at < 0)
    at = rows.findIndex((row) => row.kind !== "part" && row.number >= number);
  if (at < 0) at = rows.length - 1;
  return Math.max(0, places.topOf(at) - below);
}

/** The row where the next change begins, from there on or back. */
export function nextChange(
  rows: readonly Row[],
  from: number,
  by: 1 | -1,
): number | undefined {
  for (let at = from + by; at >= 0 && at < rows.length; at += by)
    if (isChanged(rows[at]) && !isChanged(rows[at - 1])) {
      // Whoever is at the line that the change is read at goes on from there.
      if (by < 0 && lineOfChange(rows, at, from - at) === from) continue;
      return at;
    }
  return undefined;
}

/**
 * The row of a change that somebody means who says nothing else: the first line that
 * is there now, and not one that is gone. `most` is how many rows further down it
 * can be, so that it is on the screen as well.
 */
export function lineOfChange(
  rows: readonly Row[],
  from: number,
  most: number,
): number {
  for (let at = from; at <= from + most && isChanged(rows[at]); at++)
    if (rows[at]?.kind === "added") return at;
  return from;
}
