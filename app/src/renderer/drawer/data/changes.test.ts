import type { ChangedFile, ChangeList } from "@goober/protocol";
import { expect, test, vi } from "vitest";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { isOpen, nextToView, summaryOf, viewedIn } = await import(
  "./changes.ts"
);

const file = (
  path: string,
  change: Partial<ChangedFile> = {},
): ChangedFile => ({
  path,
  old_path: null,
  kind: "modified",
  untracked: false,
  staged_differs: false,
  hidden: null,
  lines: { added: 1, removed: 1 },
  binary: false,
  secrets_hint: false,
  ...change,
});

const listOf = (
  files: ChangedFile[],
  change: Partial<ChangeList> = {},
): ChangeList => ({
  compared_with: "a".repeat(40),
  has_base: true,
  files,
  count: files.length,
  unnamed: 0,
  absent: 0,
  complete: true,
  untracked_unknown: false,
  filters_off: false,
  ...change,
});

const hidden = file("local.toml", {
  kind: "hidden",
  hidden: "skip_worktree",
  lines: null,
});

test("a file that is hidden from git is none that has changed", () => {
  const summary = summaryOf(listOf([file("a"), hidden, file("b")]));
  expect(summary.files.map(({ path }) => path)).toEqual(["a", "b"]);
  expect(summary.hidden).toEqual([hidden]);
  expect(summary).toMatchObject({ count: 2, isAtLeast: false });
});

test("the lines of all files, and how many files nobody counted", () => {
  const summary = summaryOf(
    listOf([
      file("a", { lines: { added: 30, removed: 0 } }),
      file("b", { lines: { added: 4, removed: 11 } }),
      file("large", { lines: null }),
      file("picture", { lines: null, binary: true }),
    ]),
  );
  expect(summary).toMatchObject({ added: 34, removed: 11, uncounted: 1 });
});

test("it says at least when there can be more than it counted", () => {
  const files = [file("a"), file("b")];
  const of = (change: Partial<ChangeList>) => {
    const { count, isAtLeast } = summaryOf(listOf(files, change));
    return [count, isAtLeast];
  };
  // A list that was cut, or names that are no text: all of them were counted.
  expect(of({ count: 7_000, complete: false })).toEqual([7_000, false]);
  expect(of({ count: 3, unnamed: 1, complete: false })).toEqual([3, false]);
  // New files that nobody looked for, or more than was read.
  expect(of({ untracked_unknown: true, complete: false })).toEqual([2, true]);
  expect(of({ count: 9, untracked_unknown: true, complete: false })).toEqual([
    9,
    true,
  ]);
  expect(of({ complete: false })).toEqual([2, true]);
});

test("only what can be viewed is counted for that", () => {
  const list = listOf([
    file("a"),
    file("b"),
    file("c"),
    file("gone", { kind: "staged_only", lines: null }),
    file("vendor", { kind: "nested", lines: null }),
    hidden,
  ]);
  const marks = new Map([
    ["a", "viewed" as const],
    ["b", "changed" as const],
    ["c", "unknown" as const],
    ["local.toml", "viewed" as const],
  ]);
  expect(viewedIn(summaryOf(list), marks)).toEqual({ viewed: 1, of: 3 });
  // Those that aren't listed are still to be viewed.
  const cut = { ...list, count: 100, complete: false };
  expect(viewedIn(summaryOf(cut), marks)).toEqual({ viewed: 1, of: 97 });
});

test("after a file comes the next one to view, and those above it at the end", () => {
  const files = [
    file("a"),
    file("b"),
    file("c"),
    file("vendor", { kind: "nested", lines: null }),
    file("d"),
  ];
  const marks = new Map([["b", "viewed" as const]]);
  expect(nextToView(files, marks, "a")).toBe("c");
  expect(nextToView(files, marks, "c")).toBe("d");
  expect(nextToView(files, marks, "d")).toBe("a");
  // One that has changed since is one to view again.
  const all = new Map(["a", "c", "d"].map((it) => [it, "viewed" as const]));
  expect(nextToView(files, new Map([...marks, ...all]), "a")).toBeUndefined();
  const again = new Map([...marks, ...all, ["d", "changed" as const] as const]);
  expect(nextToView(files, again, "a")).toBe("d");
});

test("an answer is open as long as somebody was too slow for a part of it", () => {
  const list = listOf([file("a"), file("b")]);
  const marks = new Map([
    ["a", "viewed" as const],
    ["b", null],
  ]);
  expect(isOpen({ list, marks })).toBe(false);
  // A list that was cut is as long as it gets.
  const cut = { ...list, complete: false, count: 9 };
  expect(isOpen({ list: cut, marks })).toBe(false);
  expect(isOpen({ list, marks: undefined })).toBe(true);
  const slow = new Map([...marks, ["b", "unknown" as const] as const]);
  expect(isOpen({ list, marks: slow })).toBe(true);
  const late = { ...list, complete: false, untracked_unknown: true };
  expect(isOpen({ list: late, marks })).toBe(true);
});
