// Where somebody is in a text, by what is there and not by how far down it is. So
// they are at the same place when there are more lines around it, or fewer.

import type { Row } from "./lines.ts";

export interface Spot {
  kind: Exclude<Row["kind"], "part">;
  number: number;
  /** How far below the top of what is seen it is, in pixels. */
  below: number;
}

const isChanged = (row: Row | undefined): boolean =>
  row?.kind === "added" || row?.kind === "removed";

/** The first change on screen, or else the first line. */
export function spotAt(
  rows: readonly Row[],
  { top, room, height }: { top: number; room: number; height: number },
): Spot | undefined {
  const from = Math.ceil(top / height);
  const to = Math.max(from + 1, Math.floor((top + room) / height));
  const seen = rows.slice(from, to);
  const at = Math.max(seen.findIndex(isChanged), 0);
  const row = seen.slice(at).find(({ kind }) => kind !== "part");
  if (row === undefined || row.kind === "part") return undefined;
  const { kind, number } = row;
  return { kind, number, below: rows.indexOf(row, from) * height - top };
}

/** How far down the text has to be for that. */
export function topOf(
  rows: readonly Row[],
  { kind, number, below }: Spot,
  height: number,
): number {
  let at = rows.findIndex((row) => row.kind === kind && row.number === number);
  // That line isn't there any more, or it is one of those that are left out.
  if (at < 0)
    at = rows.findIndex((row) => row.kind !== "part" && row.number >= number);
  if (at < 0) at = rows.length - 1;
  return Math.max(0, at * height - below);
}

/** The row where the next change begins, from there on or back. */
export function nextChange(
  rows: readonly Row[],
  from: number,
  by: 1 | -1,
): number | undefined {
  for (let at = from + by; at >= 0 && at < rows.length; at += by)
    if (isChanged(rows[at]) && !isChanged(rows[at - 1])) return at;
  return undefined;
}
