import type { DiffHunk } from "@goober/protocol";
import { expect, test } from "vitest";
import { rowsOfHunks } from "./lines.ts";
import { Places } from "./places.ts";
import { lineOfChange, nextChange, spotAt, topOf } from "./spot.ts";

const numbered = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, at) => `${from + at}\n`).join("");
const hunk = (start: number, parts: DiffHunk["parts"]): DiffHunk => ({
  old_start: start,
  old_lines: 1,
  new_start: start,
  new_lines: 1,
  section: "",
  parts,
});
const change = (at: number): DiffHunk["parts"] => [
  { kind: "removed", text: `${at}\n` },
  { kind: "added", text: `${at}!\n` },
];

/** Lines 50 and 80 of a hundred, with what is around them, and with everything. */
const parts = rowsOfHunks(
  [50, 80].map((at) =>
    hunk(at - 3, [
      { kind: "context", text: numbered(at - 3, at - 1) },
      ...change(at),
      { kind: "context", text: numbered(at + 1, at + 3) },
    ]),
  ),
);
const all = rowsOfHunks([
  hunk(1, [
    { kind: "context", text: numbered(1, 49) },
    ...change(50),
    { kind: "context", text: numbered(51, 79) },
    ...change(80),
    { kind: "context", text: numbered(81, 100) },
  ]),
]);

const inParts = new Places(10, parts.length);
const inAll = new Places(10, all.length);

test("whoever wants to see all lines stays at the change that they look at", () => {
  // The first one is the fifth row, and the second one the fourteenth.
  const first = spotAt(parts, inParts, { top: 0, room: 100 });
  expect(first).toEqual({ kind: "removed", number: 50, below: 40 });
  const second = spotAt(parts, inParts, { top: 95, room: 80 });
  expect(second).toEqual({ kind: "removed", number: 80, below: 35 });
  if (!first || !second) throw new Error("there is no spot");
  expect(topOf(all, first, inAll)).toBe(all.findIndex(isAt(50)) * 10 - 40);
  expect(topOf(all, second, inAll)).toBe(all.findIndex(isAt(80)) * 10 - 35);
  // And back again.
  expect(topOf(parts, first, inParts)).toBe(0);
  expect(topOf(parts, second, inParts)).toBe(95);
});

test("a comment between the lines moves nothing that is looked at", () => {
  const above = { key: "a", after: 2, height: 70 };
  const withOne = new Places(10, parts.length, [above]);
  // In the middle of the comment: what is below it counts.
  const spot = spotAt(parts, withOne, { top: 60, room: 100 });
  expect(spot).toEqual({ kind: "removed", number: 50, below: 50 });
  if (!spot) throw new Error("there is no spot");
  expect(topOf(parts, spot, withOne)).toBe(60);
  // It is gone, and the line is where it was on the screen.
  expect(topOf(parts, { ...spot, below: 20 }, inParts)).toBe(20);
});
const isAt =
  (line: number) =>
  ({ kind, number }: { kind: string; number: number }) =>
    kind === "removed" && number === line;

test("where there is no change it is the first line, or the next that is there", () => {
  const spot = spotAt(all, inAll, { top: 0, room: 100 });
  expect(spot).toEqual({ kind: "line", number: 1, below: 10 });
  if (!spot) throw new Error("there is no spot");
  expect(topOf(parts, spot, inParts)).toBe(0);
  const end = { kind: "line", number: 99, below: 0 } as const;
  expect(topOf(parts, end, inParts)).toBe((parts.length - 1) * 10);
  const nothing = new Places(10, 0);
  expect(spotAt([], nothing, { top: 0, room: 100 })).toBeUndefined();
});

test("from one change to the next, each where it begins", () => {
  const first = all.findIndex(isAt(50));
  const second = all.findIndex(isAt(80));
  expect(nextChange(all, 0, 1)).toBe(first);
  expect(nextChange(all, first, 1)).toBe(second);
  expect(nextChange(all, second, 1)).toBeUndefined();
  expect(nextChange(all, second, -1)).toBe(first);
  expect(nextChange(all, first, -1)).toBeUndefined();
});

test("of a change it is the line that is there now, unless that is far away", () => {
  const first = all.findIndex(isAt(50));
  const second = all.findIndex(isAt(80));
  expect(lineOfChange(all, first, 10)).toBe(first + 1);
  expect(all[first + 1]).toMatchObject({ kind: "added", number: 50 });
  expect(lineOfChange(all, first, 0)).toBe(first);
  // One that has nothing new, and a line that is no change.
  const gone = rowsOfHunks([hunk(1, [{ kind: "removed", text: "a\nb\n" }])]);
  const start = gone.findIndex(({ kind }) => kind === "removed");
  expect(lineOfChange(gone, start, 10)).toBe(start);
  expect(lineOfChange(all, 1, 10)).toBe(1);
  // From there it goes on to the others, and not to where the same one begins.
  expect(nextChange(all, first + 1, 1)).toBe(second);
  expect(nextChange(all, second + 1, -1)).toBe(first);
  expect(nextChange(all, first + 1, -1)).toBeUndefined();
});
