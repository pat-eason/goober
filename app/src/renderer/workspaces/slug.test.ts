import { expect, test } from "vitest";
import { folderName, freeName } from "./slug.ts";

test.each([
  ["Gift cards", "gift-cards"],
  ["  Checkout  ", "checkout"],
  ["a.b/c", "a-b-c"],
  ["Größe & Maß", "groesse-mass"],
  ["Crème brûlée", "creme-brulee"],
  ["e\u{301}te\u{301}", "ete"],
  ["_private_", "private"],
  ["snake_case", "snake_case"],
  ["100%", "100"],
  [`${"a".repeat(47)}-b`, "a".repeat(47)],
  // The engine makes one up for these.
  ["漢字", ""],
])("%j becomes %j", (name, folder) => {
  expect(folderName(name)).toBe(folder);
});

test("a name to suggest is free, or there is none", () => {
  const taken = ["shop", "shop 2"];
  const isFree = (name: string) => !taken.includes(name);
  expect(freeName("docs", isFree)).toBe("docs");
  expect(freeName("shop", isFree)).toBe("shop 3");
  expect(freeName("--upload-pack", isFree)).toBe("");
});

test.each(["", "   ", "-x", "a--b", "!!!"])(
  "no folder can be named after %j",
  (name) => {
    expect(folderName(name)).toBeUndefined();
  },
);
