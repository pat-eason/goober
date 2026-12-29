import { expect, test } from "vitest";
import { countOf, reasonOf } from "./words.ts";

test("find_count: how many there are, which one is in front, and whether that is all", () => {
  expect(countOf({ count: 3, at: 0, is: "all" })).toBe("1 of 3");
  expect(countOf({ count: 1200, at: 1199, is: "all" })).toBe("1,200 of 1,200");
  expect(countOf({ count: 3, at: undefined, is: "all" })).toBe("3");
  expect(countOf({ count: 3, at: 1, is: "looking" })).toBe("2 of 3+");
  expect(countOf({ count: 0, at: undefined, is: "looking" })).toBe("Looking…");
  // Nobody is told that it isn't there when only a part was looked through.
  expect(reasonOf({ count: 0, at: undefined, is: "all" })).toBeUndefined();
  expect(reasonOf({ count: 0, at: undefined, is: "some" })).toMatch(/nearest/);
});
