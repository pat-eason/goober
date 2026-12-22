import type { FileEntry, FileList } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { Seen } from "./look.ts";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { foldersShown, isEntry, leftOut, rowBy, rowsOf } = await import(
  "./tree.ts"
);

const { EngineError } = await import("../../shell/engine.ts");

/** A name that ends in a slash is a folder. */
const entry = (name: string, change: Partial<FileEntry> = {}): FileEntry => ({
  name: name.replace(/\/$/, ""),
  kind: name.endsWith("/") ? "folder" : "file",
  size: 1,
  secrets_hint: false,
  mark: null,
  ...change,
});
const listOf = (names: string[], change: Partial<FileList> = {}): FileList => ({
  entries: names.map((name) => entry(name)),
  truncated: false,
  unnamed: 0,
  ignored: 0,
  marks: "known",
  ...change,
});
const seen = (
  answer: FileList | undefined,
  change: Partial<Seen<FileList>> = {},
): Seen<FileList> => ({ answer, problem: undefined, isSlow: false, ...change });

/** The rows as they look, with a step to the right for each folder. */
const drawn = (
  folders: Record<string, Seen<FileList>>,
  open: string[],
): string[] =>
  rowsOf(new Map(Object.entries(folders)), new Set(open)).map((row) => {
    const text = isEntry(row) ? row.entry.name : `(${row.note})`;
    return "  ".repeat(row.depth) + text;
  });

test("only folders whose parents are open are read", () => {
  const open = new Set(["src/a/b", "src", "docs", "lib/deep"]);
  expect(foldersShown(open)).toEqual(["", "docs", "src"]);
  expect(foldersShown(new Set([...open, "src/a"]))).toEqual([
    "",
    "docs",
    "src",
    "src/a",
    "src/a/b",
  ]);
});

test("folders come first, and names are sorted as people do it", () => {
  const top = listOf(["B.md", "a.md", "page10", "page2", "src/", "Docs/"]);
  expect(drawn({ "": seen(top) }, [])).toEqual([
    "Docs",
    "src",
    "a.md",
    "B.md",
    "page2",
    "page10",
  ]);
});

test("what is in an open folder is below it, with its own numbers", () => {
  const folders = {
    "": seen(listOf(["src/", "z"])),
    src: seen(listOf(["lib/", "main.ts"])),
    "src/lib": seen(listOf([])),
  };
  expect(drawn(folders, ["src", "src/lib"])).toEqual([
    "src",
    "  lib",
    "    (Empty)",
    "  main.ts",
    "z",
  ]);
  const rows = rowsOf(
    new Map(Object.entries(folders)),
    new Set(["src", "src/lib"]),
  );
  expect(
    rows.filter(isEntry).map(({ path, at, of }) => [path, at, of]),
  ).toEqual([
    ["src", 1, 2],
    ["src/lib", 1, 2],
    ["src/main.ts", 2, 2],
    ["z", 2, 2],
  ]);
  expect(new Set(rows.map(({ key }) => key)).size).toBe(rows.length);
});

test("a folder says what is missing in it", () => {
  const top = seen(listOf(["a/"]));
  const inA = (list: Seen<FileList>) =>
    drawn({ "": top, a: list }, ["a"]).at(-1);
  expect(inA(seen(listOf([], { ignored: 3 })))).toBe(
    "  (Only files that git ignores)",
  );
  expect(inA(seen(listOf(["b"], { ignored: 3 })))).toBe("  b");
  expect(inA(seen(listOf(["b"], { truncated: true })))).toBe(
    "  (Only the first 1 of these are listed)",
  );
  expect(leftOut(listOf(["b"], { unnamed: 1 }))).toEqual([
    "1 more has a name that isn't text",
  ]);
  expect(leftOut(listOf([], { unnamed: 2 }))).toEqual([
    "2 more have names that aren't text",
  ]);
});

test("a folder that can't be read says so, and is never empty instead", () => {
  const top = seen(listOf(["a/"]));
  const problem = new EngineError("file_not_readable", "");
  expect(drawn({ "": top, a: seen(undefined, { problem }) }, ["a"])).toEqual([
    "a",
    expect.stringContaining("can't open this"),
  ]);
  // At first there is nothing to say, and after a while there is.
  expect(drawn({ "": top, a: seen(undefined) }, ["a"])).toEqual(["a"]);
  expect(
    drawn({ "": top, a: seen(undefined, { isSlow: true }) }, ["a"]),
  ).toEqual(["a", "  (Looking…)"]);
  // What was seen before stays, and says that it is from then.
  const slow = new EngineError("files_timeout", "");
  const old = seen(listOf(["b"]), { problem: slow });
  expect(drawn({ "": top, a: old }, ["a"])).toEqual([
    "a",
    "  b",
    expect.stringContaining("how it was before"),
  ]);
});

test("letters lead to names, and the same one again to the next", () => {
  const rows = rowsOf(
    new Map([["", seen(listOf(["cart", "code", "copy", "Data"]))]]),
    new Set(),
  );
  const by = (typed: string, from: number) => rowBy(typed, rows, from)?.key;
  expect(by("c", 0)).toBe("code");
  expect(by("cc", 1)).toBe("copy");
  expect(by("c", 2)).toBe("cart");
  expect(by("cop", 1)).toBe("copy");
  expect(by("co", 1)).toBe("code");
  expect(by("d", 0)).toBe("Data");
  expect(by("x", 0)).toBeUndefined();
});
