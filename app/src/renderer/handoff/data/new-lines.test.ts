import type { PlanDocumentChange, PlanDocumentChanges } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  bodyOf,
  endsOf,
  factsOf,
  type NewLine,
  newLines,
} from "./new-lines.ts";

const part = (text: string) => ({
  passage: {} as PlanDocumentChange["new"][number]["passage"],
  text,
});
const change = (after: number, gone: string, added: string) => ({
  after_line: after,
  gone: gone ? [part(gone)] : [],
  new: added ? [part(added)] : [],
});
const changes = (
  all: PlanDocumentChange[],
  document: object = { id: "d", version: 3, marks: [] },
) => ({ document, changes: all }) as unknown as PlanDocumentChanges;

const SIGN = { line: " ", added: "+", removed: "-" };
const drawn = (boxes: readonly NewLine[][]) =>
  boxes.map((lines) =>
    lines.map(
      ({ kind, parts }) => SIGN[kind] + parts.map(({ text }) => text).join(""),
    ),
  );
const lines = (count: number) =>
  Array.from({ length: count }, (_, at) => `Line ${at + 1}`);

test("a change is shown with what is around it, and nothing else of the text", () => {
  const now = lines(12);
  now[5] = "Line 6 is new";
  expect(
    drawn(newLines(changes([change(5, "Line 6\n", "Line 6 is new\n")]), now)),
  ).toEqual([
    [" Line 4", " Line 5", "-Line 6", "+Line 6 is new", " Line 7", " Line 8"],
  ]);
});

test("two that are close are in one box, and no line is there twice", () => {
  const now = lines(20);
  const close = [change(4, "", "Line 5\n"), change(7, "Old\n", "")];
  expect(drawn(newLines(changes(close), now))).toEqual([
    [
      " Line 3",
      " Line 4",
      "+Line 5",
      " Line 6",
      " Line 7",
      "-Old",
      " Line 8",
      " Line 9",
    ],
  ]);
  const far = [change(4, "", "Line 5\n"), change(15, "Old\n", "")];
  expect(newLines(changes(far), now)).toHaveLength(2);
});

test("at both ends of the text, and with all of it gone", () => {
  const now = lines(3);
  expect(
    drawn(
      newLines(changes([change(0, "", "Line 1\n"), change(3, "End", "")]), now),
    ),
  ).toEqual([["+Line 1", " Line 2", " Line 3", "-End"]]);
  expect(drawn(newLines(changes([change(0, "All of it\n", "")]), []))).toEqual([
    ["-All of it"],
  ]);
  expect(newLines(changes([]), now)).toEqual([]);
});

test("empty lines around a change are left out, and one that is new is not", () => {
  const now = ["One", "", "Two", "", ""];
  expect(drawn(newLines(changes([change(2, "", "Two\n\n")]), now))).toEqual([
    [" One", " ", "+Two", "+"],
  ]);
});

test("all that is new and all that is gone has an end that has to be seen", () => {
  const now = lines(8);
  const boxes = newLines(
    changes([change(2, "Old\n", "Line 3\n"), change(6, "", "Line 7\n")]),
    now,
  );
  expect(endsOf(boxes)).toHaveLength(3);
  // The lines around them were read before.
  for (const { kind, parts } of boxes.flat())
    expect(parts.some(({ end }) => end !== undefined)).toBe(kind !== "line");
  // Read is what they say: the same words elsewhere in the text are still read, and
  // other words are not.
  const moved = newLines(changes([change(4, "Old\n", "Line 3\n")]), now);
  expect(endsOf(moved)).toEqual(endsOf(boxes).slice(0, 2));
  const other = newLines(changes([change(2, "Old\n", "Line 3!\n")]), now);
  expect(endsOf(other)[1]).not.toBe(endsOf(boxes)[1]);
  // A line that is gone is no line that is new.
  const added = newLines(changes([change(2, "", "Old\n")]), now);
  expect(endsOf(boxes)).not.toContain(endsOf(added)[0]);
});

test("a long line and very many lines are in parts that a small window can show", () => {
  const long = "word ".repeat(1_000);
  const [box = []] = newLines(changes([change(0, "", long)]), [long]);
  const [line] = box;
  expect(line?.parts.map(({ text }) => text).join("")).toBe(long);
  for (const { text, end } of line?.parts ?? []) {
    expect(text.length).toBeLessThanOrEqual(401);
    expect(end).toBeDefined();
  }
  const many = "x\n".repeat(60_000);
  const boxes = newLines(changes([change(0, "", many)]), many.split("\n"));
  expect(endsOf(boxes).length).toBeLessThan(2_000);
});

test("the version and what was read for it are something to have seen as well", () => {
  const facts = (document: object) => factsOf(changes([], document));
  const before = { id: "d", version: 3, marks: ["files"], title: "Plan" };
  expect(facts({ ...before, title: "Other" })).toBe(facts(before));
  expect(facts({ ...before, version: 4 })).not.toBe(facts(before));
  expect(facts({ ...before, marks: [] })).not.toBe(facts(before));
});

test("the lines are those of the text, without its title", () => {
  expect(bodyOf("The title\n\nOne\n\nTwo\n")).toEqual(["One", "", "Two"]);
});
