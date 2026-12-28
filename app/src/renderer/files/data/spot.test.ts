import type { DiffHunk } from "@goober/protocol";
import { expect, test } from "vitest";
import { rowsOfHunks } from "./lines.ts";
import { nextChange, spotAt, topOf } from "./spot.ts";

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

test("whoever wants to see all lines stays at the change that they look at", () => {
  // The first one is the fifth row, and the second one the fourteenth.
  const first = spotAt(parts, { top: 0, room: 100, height: 10 });
  expect(first).toEqual({ kind: "removed", number: 50, below: 40 });
  const second = spotAt(parts, { top: 95, room: 80, height: 10 });
  expect(second).toEqual({ kind: "removed", number: 80, below: 35 });
  if (!first || !second) throw new Error("there is no spot");
  expect(topOf(all, first, 10)).toBe(all.findIndex(isAt(50)) * 10 - 40);
  expect(topOf(all, second, 10)).toBe(all.findIndex(isAt(80)) * 10 - 35);
  // And back again.
  expect(topOf(parts, first, 10)).toBe(0);
  expect(topOf(parts, second, 10)).toBe(95);
});
const isAt =
  (line: number) =>
  ({ kind, number }: { kind: string; number: number }) =>
    kind === "removed" && number === line;

test("where there is no change it is the first line, or the next that is there", () => {
  const spot = spotAt(all, { top: 0, room: 100, height: 10 });
  expect(spot).toEqual({ kind: "line", number: 1, below: 10 });
  if (!spot) throw new Error("there is no spot");
  expect(topOf(parts, spot, 10)).toBe(0);
  const end = { kind: "line", number: 99, below: 0 } as const;
  expect(topOf(parts, end, 10)).toBe((parts.length - 1) * 10);
  expect(spotAt([], { top: 0, room: 100, height: 10 })).toBeUndefined();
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
