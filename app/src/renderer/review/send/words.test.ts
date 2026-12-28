import type { ReviewKey } from "@goober/protocol";
import { expect, test, vi } from "vitest";

vi.stubGlobal("window", { goober: { onStatus() {} } });

const { keysIn } = await import("./words.ts");

const key = (line: number, more: Partial<ReviewKey> = {}): ReviewKey => ({
  from: "file",
  path: "src/cart.ts",
  side: "new",
  line,
  ...more,
});

test("a key is named by the line that it is in", () => {
  expect(keysIn([key(4)], "The tool")).toBe(
    "This looks like it has a key in it: line 4 of cart.ts. Don't send it if The tool shouldn't have that.",
  );
  const where = (...keys: ReviewKey[]) =>
    keysIn(keys, "The tool").match(/: (.*)\. Don't/)?.[1];
  expect(where(key(1_204, { side: "old" }))).toBe(
    "removed line 1,204 of cart.ts",
  );
  expect(where(key(7, { from: "user" }))).toBe(
    "your comment on line 7 of cart.ts",
  );
  expect(where(key(3, { from: "user", path: null }))).toBe(
    "line 3 of your text",
  );
});

test("of many only the first ones are named", () => {
  const keys = [1, 2, 3, 4, 5].map((line) => key(line));
  expect(keysIn(keys, "The tool")).toContain(
    ": line 1 of cart.ts, line 2 of cart.ts, line 3 of cart.ts, 2 more.",
  );
});
