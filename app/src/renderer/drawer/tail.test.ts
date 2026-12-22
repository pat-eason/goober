import { expect, test } from "vitest";
import { tailOf } from "./tail.ts";

test("a long name keeps its end, and a short one is in one piece", () => {
  expect(tailOf("page.txt")).toEqual(["page.txt", ""]);
  expect(tailOf("a-very-long-name-of-a-component.test.tsx")).toEqual([
    "a-very-long-name-of-a-compon",
    "ent.test.tsx",
  ]);
  expect(tailOf("/private/tmp/somewhere/shop", 5)).toEqual([
    "/private/tmp/somewhere",
    "/shop",
  ]);
});

test("no character is taken apart, and nothing gets lost", () => {
  // Each of these is one character of several parts.
  for (const one of ["👩‍👩‍👧‍👦", "e\u0301", "🇳🇱"]) {
    const name = one.repeat(20);
    const [start, end] = tailOf(name);
    expect(start + end).toBe(name);
    expect(end.length % one.length).toBe(0);
    expect(end).not.toBe("");
  }
});
