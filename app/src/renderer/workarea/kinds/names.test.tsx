import type { Terminal } from "@goober/protocol";
import { expect, test } from "vitest";
import { defaultName, numbersOf, ownName } from "./names.ts";

type Counted =
  Parameters<typeof numbersOf>[0] extends Iterable<infer T> ? T : never;

const terminal = (
  id: string,
  created_at: number,
  more: Partial<Pick<Terminal, "project_id" | "owner" | "name">> = {},
): Counted => ({
  id,
  created_at,
  project_id: null,
  owner: "shell",
  name: null,
  ...more,
});

test("tab_rename: terminals are counted in each project, as they were opened", () => {
  const numbers = numbersOf([
    terminal("later", 30),
    terminal("first", 10),
    terminal("in-shop", 20, { project_id: "shop" }),
    // The terminal of a coding tool has the name of the tool.
    terminal("of-a-run", 5, { owner: "coding_run" }),
    terminal("second-in-shop", 40, { project_id: "shop" }),
  ]);
  expect(Object.fromEntries(numbers)).toEqual({
    first: 1,
    later: 2,
    "in-shop": 1,
    "second-in-shop": 2,
  });
});

test("tab_rename: two of the same moment have the same numbers in every window", () => {
  const two = [terminal("b", 10), terminal("a", 10)];
  const numbers = [numbersOf(two), numbersOf([...two].reverse())];
  for (const found of numbers)
    expect(Object.fromEntries(found)).toEqual({ a: 1, b: 2 });
});

test("tab_rename: a name of the user's own shows its hidden characters", () => {
  expect(ownName({ text: "a\u{202e}b" })).toBe("a<U+202E>b");
  expect(ownName(null)).toBeUndefined();
  expect(ownName("purged")).toBeUndefined();
  expect(defaultName(3)).toEqual({ name: "Terminal", tail: " 3" });
  expect(defaultName(undefined)).toEqual({ name: "Terminal" });
});
