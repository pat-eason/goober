import { REVIEW_LIMITS } from "@goober/protocol";
import { expect, test } from "vitest";
import { rowsOfHunks, rowsOfText } from "./lines.ts";
import { lineAt, pick, rowBelow, rowBeside, rowOf } from "./picked.ts";

const hunk = (
  old_start: number,
  new_start: number,
  parts: Parameters<typeof rowsOfHunks>[0][number]["parts"],
) => ({ old_start, old_lines: 9, new_start, new_lines: 9, section: "", parts });

/** 0 part | 1: 10 | 2: -11 | 3: -12 | 4: +11 | 5: 12 | 6 part | 7: 30 | 8: +31 */
const rows = rowsOfHunks([
  hunk(10, 10, [
    { kind: "context", text: "ten\n" },
    { kind: "removed", text: "old 11\nold 12\n" },
    { kind: "added", text: "new 11\n" },
    { kind: "context", text: "twelve\n" },
  ]),
  hunk(30, 30, [
    { kind: "context", text: "thirty\n" },
    { kind: "added", text: "new 31\n" },
  ]),
]);

test("one line, on the side that it is on", () => {
  expect(pick(rows, 1)).toEqual({
    side: "new",
    start: 10,
    end: 10,
    quote: "ten",
    rows: [1, 1],
  });
  expect(pick(rows, 3)).toMatchObject({ side: "old", start: 12, end: 12 });
  expect(pick(rows, 0)).toBeUndefined();
  expect(pick(rows, 99)).toBeUndefined();
});

test("several, up or down, without those of the other side", () => {
  const all = { side: "new", start: 10, end: 12, rows: [1, 5] };
  const quote = "ten\nnew 11\ntwelve";
  expect(pick(rows, 1, 5)).toEqual({ ...all, quote });
  expect(pick(rows, 5, 1)).toEqual({ ...all, quote });
  // Up from the middle of what was removed.
  expect(pick(rows, 3, 1)).toMatchObject({ side: "old", start: 11, end: 12 });
  expect(pick(rows, 2, 5)).toMatchObject({
    side: "old",
    start: 11,
    end: 12,
    quote: "old 11\nold 12",
  });
});

test("the next line, or the next one on the same side", () => {
  const down = [1, 2, 3, 4, 5].map((at) => rowBeside(rows, at, 1));
  expect(down).toEqual([2, 3, 4, 5, 7]);
  expect(rowBeside(rows, 7, -1)).toBe(5);
  expect(rowBeside(rows, 1, -1)).toBeUndefined();
  expect(rowBeside(rows, 8, 1)).toBeUndefined();
  // Whoever wants more lines gets over what was removed between them.
  expect(rowBeside(rows, 1, 1, "new")).toBe(4);
  expect(rowBeside(rows, 4, -1, "new")).toBe(1);
  expect(rowBeside(rows, 2, 1, "old")).toBe(3);
  expect(rowBeside(rows, 3, 1, "old")).toBeUndefined();
});

test("it ends where lines are left out, and when there are too many", () => {
  expect(pick(rows, 4, 8)).toMatchObject({ start: 11, end: 12, rows: [4, 5] });
  expect(pick(rows, 8, 0)).toMatchObject({ start: 30, end: 31, rows: [7, 8] });
  const long = rowsOfText("x\n".repeat(REVIEW_LIMITS.lines * 2));
  const picked = pick(long, 10, long.length);
  expect(picked).toMatchObject({ start: 11, end: 10 + REVIEW_LIMITS.lines });
  expect(picked?.quote.split("\n")).toHaveLength(REVIEW_LIMITS.lines);
});

test("which row a line is in, and where something about a line goes", () => {
  expect(rows.map((row) => rowOfItself(row))).toEqual([
    undefined,
    1,
    2,
    3,
    4,
    5,
    undefined,
    7,
    8,
  ]);
  expect(rowOf(rows, { side: "old", number: 10 })).toBeUndefined();
  expect(rowBelow(rows, { side: "old", end: 12 })).toBe(3);
  expect(rowBelow(rows, { side: "new", end: 12 })).toBe(5);
  // It isn't there, and is not to look as if it were about another place.
  expect(rowBelow(rows, { side: "new", end: 20 })).toBe(5);
  expect(rowBelow(rows, { side: "new", end: 500 })).toBe(8);
  expect(rowBelow(rows, { side: "new", end: 3 })).toBe(-1);
  expect(rowBelow([], { side: "new", end: 3 })).toBe(-1);
});

function rowOfItself(row: (typeof rows)[number]) {
  const line = lineAt(row);
  return line && rowOf(rows, line);
}
