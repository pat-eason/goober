import { expect, test } from "vitest";
import { defaultName, ownName } from "./names.ts";

test("tab_rename: a name of the user's own shows its hidden characters", () => {
  expect(ownName({ text: "a\u{202e}b" })).toBe("a<U+202E>b");
  expect(ownName(null)).toBeUndefined();
  expect(ownName("purged")).toBeUndefined();
});

test("tab_rename: one without a name goes by the number the engine gave it", () => {
  expect(defaultName(3)).toEqual({ name: "Terminal", tail: " 3" });
  // One from before there were numbers, or that nobody knows any more.
  expect(defaultName(null)).toEqual({ name: "Terminal" });
  expect(defaultName(undefined)).toEqual({ name: "Terminal" });
});
