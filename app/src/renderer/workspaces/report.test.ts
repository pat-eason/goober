import type { ReportGroup, ReportKind } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  amount,
  changes,
  ignoredLines,
  inOrder,
  listsFiltered,
} from "./report.ts";

const group = (
  kind: ReportKind,
  texts: string[],
  more: Partial<ReportGroup> = {},
): ReportGroup => ({
  kind,
  checked: true,
  count: texts.length,
  items: texts.map((text) => ({ text, copied: false })),
  ...more,
});

const report = (...groups: ReportGroup[]) => ({
  seen: "x",
  files_stay: false,
  filters_off: false,
  groups,
});

test("filters are only spoken of when a file can be listed because of them", () => {
  const changed = report(group("changed", ["a.png"]));
  expect(listsFiltered(changed)).toBe(false);
  expect(listsFiltered({ ...changed, filters_off: true })).toBe(true);
  const other = report(group("untracked", ["a.png"]));
  expect(listsFiltered({ ...other, filters_off: true })).toBe(false);
  expect(listsFiltered({ ...report(), filters_off: true })).toBe(false);
  // Nobody could look at the files, so none is listed.
  const unknown = report(group("changed", [], { checked: false }));
  expect(listsFiltered({ ...unknown, filters_off: true })).toBe(false);
});

test("what could not be checked never looks like nothing", () => {
  expect(amount(group("ignored", [], { checked: false }))).toBe(
    "Could not check",
  );
  expect(amount(group("changed", ["a"], { checked: false }))).toBe(
    "Could not check all of it, at least 1 file",
  );
  expect(amount(group("branch_commit", ["a"], { count: 1234 }))).toBe(
    "1,234 commits",
  );
});

test("ignored files have one line for each folder at the top, and all their names", () => {
  const { items } = group("ignored", [
    ".env",
    "node_modules/",
    "packages/api/.env",
    "packages/web/dist/",
    "tools/cache",
  ]);
  const lines = ignoredLines(items).map(({ folder, items }) => [
    folder,
    ...items.map(({ text }) => text),
  ]);
  expect(lines).toEqual([
    [undefined, ".env"],
    [undefined, "node_modules/"],
    ["packages/", "api/.env", "web/dist/"],
    [undefined, "tools/cache"],
  ]);
});

test("the order doesn't depend on the engine, and nothing is left out", () => {
  const groups = [
    group("branch_commit", ["c"]),
    group("made_up" as ReportKind, ["x"]),
    group("changed", ["a"]),
  ];
  expect(inOrder(groups).map(({ kind }) => kind)).toEqual([
    "changed",
    "branch_commit",
    "made_up",
  ]);
});

test("what changed between two reports", () => {
  const old = report(
    group("changed", ["a", "b"]),
    group("ignored", [".env"]),
    group("untracked", ["same"]),
  );
  const now = report(
    group("changed", ["b", "c"]),
    group("untracked", ["same"]),
    group("hidden", [], { checked: false }),
  );
  expect(changes(old, now)).toEqual([
    {
      kind: "changed",
      added: ["c"],
      gone: ["a"],
      was: "2 files",
      now: "2 files",
    },
    {
      kind: "ignored",
      added: [],
      gone: [".env"],
      was: "1 item",
      now: "0 items",
    },
    {
      kind: "hidden",
      added: [],
      gone: [],
      was: "0 files",
      now: "Could not check",
    },
  ]);
  // Only what is in a file is different, which the lists don't show.
  expect(changes(old, { ...old, seen: "y" })).toEqual([]);
});
