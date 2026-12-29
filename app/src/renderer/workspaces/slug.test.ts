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

test("a number stays in the folder, also when the name is a long one", () => {
  const taken = new Set<string>();
  const next = (name: string) => {
    const free = freeName(name, (it) => !taken.has(folderName(it) ?? ""));
    taken.add(folderName(free) ?? "");
    return free;
  };
  const long = "A discount code is applied to a cart with three items";
  expect([next(long), next(long), next(long)]).toEqual([
    long,
    "A discount code is applied to a cart with 2",
    "A discount code is applied to a cart with 3",
  ]);
  const word = "ß".repeat(60);
  expect([next(word), next(word)]).toEqual([word, `${"ß".repeat(23)} 2`]);
  // No letter of these is in the folder, and the number alone is.
  taken.add("");
  expect([next("漢字"), next("漢字")]).toEqual(["漢字 2", "漢字 3"]);
});

test("where nothing is free, there is no name, and the search ends", () => {
  expect(freeName("shop", () => false)).toBe("");
});

test.each(["", "   ", "-x", "a--b", "!!!"])(
  "no folder can be named after %j",
  (name) => {
    expect(folderName(name)).toBeUndefined();
  },
);
