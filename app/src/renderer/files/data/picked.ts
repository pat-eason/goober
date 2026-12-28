// Lines that somebody picked to write about them. They are on one side of a change
// and follow each other, so that their numbers say which ones are meant.

import { REVIEW_LIMITS, type ReviewSide } from "@goober/protocol";
import type { Row } from "./lines.ts";

/** The engine keeps the first thousand characters of a line, and some are two. */
const KEPT = 2_000;

export interface LineAt {
  side: ReviewSide;
  number: number;
}

export interface Picked {
  side: ReviewSide;
  start: number;
  end: number;
  /** What they say, with a line break between them. */
  quote: string;
  /** The first and the last row of them. */
  rows: readonly [first: number, last: number];
}

/** Undefined for a row that is no line. */
export function lineAt(row: Row | undefined): LineAt | undefined {
  if (row === undefined || row.kind === "part") return undefined;
  const { kind, number } = row;
  return { side: kind === "removed" ? "old" : "new", number };
}

/** Undefined when it isn't among them, or not any more. */
export function rowOf(
  rows: readonly Row[],
  { side, number }: LineAt,
): number | undefined {
  const at = rows.findIndex(
    (row) =>
      row.number === number &&
      row.kind !== "part" &&
      (row.kind === "removed") === (side === "old"),
  );
  return at < 0 ? undefined : at;
}

/**
 * The row of the line above or below. With `side` it is the next one of those, and
 * what is between them on the other side is not one of the lines.
 */
export function rowBeside(
  rows: readonly Row[],
  from: number,
  by: 1 | -1,
  side?: ReviewSide,
): number | undefined {
  for (let at = from + by; rows[at] !== undefined; at += by) {
    const line = lineAt(rows[at]);
    if (line && (side === undefined || line.side === side)) return at;
  }
  return undefined;
}

/**
 * From one row towards another one, up or down. It ends before a line is missing,
 * and where there are as many as a comment can be about. Lines of the other side
 * that are between them are not meant.
 */
export function pick(
  rows: readonly Row[],
  from: number,
  to = from,
): Picked | undefined {
  const first = lineAt(rows[from]);
  if (first === undefined) return undefined;
  const by = to < from ? -1 : 1;
  const found = [{ at: from, number: first.number }];
  for (let at = from + by; by * (to - at) >= 0; at += by) {
    const line = lineAt(rows[at]);
    // Below the head of a part is another place.
    if (line === undefined || found.length === REVIEW_LIMITS.lines) break;
    if (line.side !== first.side) continue;
    if (line.number !== (found.at(-1)?.number ?? 0) + by) break;
    found.push({ at, number: line.number });
  }
  if (by < 0) found.reverse();
  const [start, end] = [found[0], found.at(-1)];
  if (start === undefined || end === undefined) return undefined;
  return {
    side: first.side,
    start: start.number,
    end: end.number,
    quote: found
      .map(({ at }) => rows[at]?.text.slice(0, KEPT) ?? "")
      .join("\n"),
    rows: [start.at, end.at],
  };
}

/**
 * Below which row something about these lines goes: the last one of them, or else
 * the nearest line above where they were. -1 for the top.
 */
export function rowBelow(
  rows: readonly Row[],
  { side, end }: Pick<Picked, "side" | "end">,
): number {
  return (
    rowOf(rows, { side, number: end }) ??
    rows.findLastIndex((row) => row.kind !== "part" && row.number <= end)
  );
}
