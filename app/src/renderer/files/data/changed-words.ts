// Which words of a line have changed. A line that was removed and one that was
// added belong together when much of them is the same, and then what isn't the same
// can be marked. Lines are compared when somebody sees them, because a change can
// have very many.

import type { Row } from "./lines.ts";

/** From the first character on, up to the one that is no longer in it. */
export interface Range {
  start: number;
  end: number;
}

/** Lines on each side that are compared. With more, it is another text. */
const LINES = 60;
/** Characters in each of them. */
const LENGTH = 400;
/** How much of two lines has to be the same, for one to be the other's next. */
const ALIKE = 0.5;

const NONE: readonly Range[] = [];
const WORDS = /[\p{L}\p{M}\p{N}_$]+|\s+|./gsu;

const wordsOf = (text: string): readonly string[] => text.match(WORDS) ?? [];
const isSpace = (word: string): boolean => word.trim() === "";

/** From 0 to 1, by the words that both have, wherever they are. */
function alike(before: readonly string[], now: readonly string[]): number {
  const left = new Map<string, number>();
  let [all, others, both] = [0, 0, 0];
  for (const word of before) {
    if (isSpace(word)) continue;
    all += word.length;
    left.set(word, (left.get(word) ?? 0) + 1);
  }
  for (const word of now) {
    if (isSpace(word)) continue;
    others += word.length;
    const times = left.get(word) ?? 0;
    if (times === 0) continue;
    left.set(word, times - 1);
    both += word.length;
  }
  return both / Math.max(all, others, 1);
}

/**
 * The best way through two lists that keeps the order of both. `worth` says how
 * good it is to have two of them together, and 0 when they can't be.
 */
function together(
  rows: number,
  columns: number,
  worth: (row: number, column: number) => number,
): [row: number, column: number][] {
  const wide = columns + 1;
  const best = new Float64Array((rows + 1) * wide);
  const values = new Float64Array(rows * columns);
  const at = (row: number, column: number) => best[row * wide + column] ?? 0;
  for (let row = rows - 1; row >= 0; row--)
    for (let column = columns - 1; column >= 0; column--) {
      const value = worth(row, column);
      values[row * columns + column] = value;
      best[row * wide + column] = Math.max(
        at(row + 1, column),
        at(row, column + 1),
        value > 0 ? value + at(row + 1, column + 1) : 0,
      );
    }
  const found: [number, number][] = [];
  let [row, column] = [0, 0];
  while (row < rows && column < columns) {
    const value = values[row * columns + column] ?? 0;
    if (value > 0 && at(row, column) === value + at(row + 1, column + 1))
      found.push([row++, column++]);
    else if (at(row, column) === at(row + 1, column)) row++;
    else column++;
  }
  return found;
}

/** The parts of a line that aren't in the other one, by which words are. */
function rest(words: readonly string[], isSame: ReadonlySet<number>): Range[] {
  const found: Range[] = [];
  let [at, between] = [0, ""];
  for (const [place, word] of words.entries()) {
    const [start, end] = [at, at + word.length];
    at = end;
    if (isSame.has(place)) {
      between += word;
      continue;
    }
    const last = found.at(-1);
    // Two words with only a space or a comma in between are one change.
    if (last && between.length < 3 && !/[\p{L}\p{N}]/u.test(between))
      last.end = end;
    else found.push({ start, end });
    between = "";
  }
  return found;
}

/** What has changed in two lines, or nothing when that is all of them. */
function compare(
  before: readonly string[],
  now: readonly string[],
): [before: readonly Range[], now: readonly Range[]] {
  const [same, sameNow] = [new Set<number>(), new Set<number>()];
  const has = (place: number, placeNow: number) => {
    same.add(place);
    sameNow.add(placeNow);
  };
  const shorter = Math.min(before.length, now.length);
  let start = 0;
  while (start < shorter && before[start] === now[start]) has(start, start++);
  let end = 0;
  while (
    end < shorter - start &&
    before[before.length - 1 - end] === now[now.length - 1 - end]
  ) {
    end++;
    has(before.length - end, now.length - end);
  }
  const middle = (words: readonly string[]) =>
    words.slice(start, words.length - end);
  const [middleBefore, middleNow] = [middle(before), middle(now)];
  for (const [row, column] of together(
    middleBefore.length,
    middleNow.length,
    (row, column) => {
      const word = middleBefore[row] ?? "";
      if (word !== middleNow[column]) return 0;
      return isSpace(word) ? 0.1 : word.length;
    },
  ))
    has(start + row, start + column);
  return [rest(before, same), rest(now, sameNow)];
}

/** For the row at that place, the parts of it that have changed. */
export function changedWords(
  rows: readonly Row[],
): (at: number) => readonly Range[] {
  const found = new Map<number, readonly Range[]>();
  /** How many there are of a kind, from there on. One more than are compared. */
  const count = (at: number, step: 1 | -1, kind: Row["kind"]) => {
    let many = 0;
    while (many <= LINES && rows[at + many * step]?.kind === kind) many++;
    return many;
  };
  const words = (at: number) => {
    const text = rows[at]?.text ?? "";
    return text.length > LENGTH ? [] : wordsOf(text);
  };
  return (at) => {
    const kind = rows[at]?.kind;
    if (kind !== "added" && kind !== "removed") return NONE;
    const known = found.get(at);
    if (known) return known;
    found.set(at, NONE);
    // Where the ones that were added begin, below those that were removed.
    const middle =
      kind === "added" ? at - count(at, -1, kind) + 1 : at + count(at, 1, kind);
    const removed = count(middle - 1, -1, "removed");
    const added = count(middle, 1, "added");
    if (removed === 0 || added === 0) return NONE;
    if (removed > LINES || added > LINES) return NONE;
    const top = middle - removed;
    const before = Array.from({ length: removed }, (_, it) => words(top + it));
    const now = Array.from({ length: added }, (_, it) => words(middle + it));
    for (const [row, column] of together(removed, added, (row, column) => {
      const much = alike(before[row] ?? [], now[column] ?? []);
      return much < ALIKE ? 0 : much;
    })) {
      const [was, is] = compare(before[row] ?? [], now[column] ?? []);
      found.set(top + row, was);
      found.set(middle + column, is);
    }
    return found.get(at) ?? NONE;
  };
}
