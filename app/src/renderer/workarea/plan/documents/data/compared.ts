// Two texts side by side, by line. The engine compares versions that it has, and
// what the user is writing is none yet. So this is only for that.

import type { Row } from "../../../../files/data/lines.ts";

/** Lines that belong together, with what is around them. */
export type Part = readonly Row[];

/** Lines that are the same, around those that aren't. */
const AROUND = 2;

const linesOf = (text: string): string[] => {
  const lines = text.split("\n");
  if (lines.at(-1) === "") lines.pop();
  return lines;
};

/** All lines of both, each once. */
function rowsOf(before: readonly string[], now: readonly string[]): Row[] {
  let start = 0;
  const shorter = Math.min(before.length, now.length);
  while (start < shorter && before[start] === now[start]) start += 1;
  let end = 0;
  while (
    end < shorter - start &&
    before[before.length - 1 - end] === now[now.length - 1 - end]
  )
    end += 1;
  const [rows, columns] = [
    before.length - start - end,
    now.length - start - end,
  ];
  // How many lines are the same from there on. A text has 4000 lines at most.
  const wide = columns + 1;
  const same = new Uint16Array((rows + 1) * wide);
  const at = (row: number, column: number) => same[row * wide + column] ?? 0;
  for (let row = rows - 1; row >= 0; row -= 1)
    for (let column = columns - 1; column >= 0; column -= 1)
      same[row * wide + column] =
        before[start + row] === now[start + column]
          ? at(row + 1, column + 1) + 1
          : Math.max(at(row + 1, column), at(row, column + 1));
  const found: Row[] = [];
  const add = (kind: "line" | "added" | "removed", place: number) =>
    found.push({
      kind,
      number: place + 1,
      text: (kind === "removed" ? before : now)[place] ?? "",
    });
  for (let line = 0; line < start; line += 1) add("line", line);
  let [row, column] = [0, 0];
  while (row < rows || column < columns) {
    const isSame =
      row < rows &&
      column < columns &&
      before[start + row] === now[start + column];
    if (isSame) {
      add("line", start + column);
      row += 1;
      column += 1;
    } else if (
      row < rows &&
      (column === columns || at(row + 1, column) >= at(row, column + 1))
    ) {
      add("removed", start + row);
      row += 1;
    } else {
      add("added", start + column);
      column += 1;
    }
  }
  for (let line = now.length - end; line < now.length; line += 1)
    add("line", line);
  return found;
}

/** Empty when the lines of both are the same. */
export function compared(before: string, now: string): Part[] {
  const rows = rowsOf(linesOf(before), linesOf(now));
  const isNear = rows.map(() => false);
  rows.forEach(({ kind }, at) => {
    if (kind === "line") return;
    for (
      let near = Math.max(0, at - AROUND);
      near <= Math.min(rows.length - 1, at + AROUND);
      near += 1
    )
      isNear[near] = true;
  });
  const parts: Row[][] = [];
  rows.forEach((row, at) => {
    if (!isNear[at]) return;
    if (at === 0 || !isNear[at - 1]) parts.push([]);
    parts.at(-1)?.push(row);
  });
  return parts.map(withoutEdges);
}

/** An empty line around them tells nobody where they are. */
function withoutEdges(rows: readonly Row[]): Part {
  const says = ({ kind, text }: Row) => kind !== "line" || text.trim() !== "";
  return rows.slice(rows.findIndex(says), rows.findLastIndex(says) + 1);
}
