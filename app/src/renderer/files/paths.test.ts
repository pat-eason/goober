import { expect, test } from "vitest";
import { findPaths } from "./paths.ts";

const found = (text: string) =>
  findPaths(text).map(({ path, line, at, length }) => {
    // What is marked on the screen begins with the path.
    expect(text.slice(at, at + length).startsWith(path)).toBe(true);
    return line === undefined ? path : `${path} ${line}`;
  });

test.each([
  ["see src/pay.ts:12.", ["src/pay.ts 12"]],
  ["src/pay.ts:12:5: error", ["src/pay.ts 12"]],
  ["src/pay.ts(12,5): error TS2345", ["src/pay.ts 12"]],
  ["src/pay.ts:12-20", ["src/pay.ts 12"]],
  ["docs/a.md#L7-L9", ["docs/a.md 7"]],
  ["\u23fa Update(src/webhooks/retry.ts)", ["src/webhooks/retry.ts"]],
  ["    at run (/work/shop/pay.ts:3:9)", ["/work/shop/pay.ts 3"]],
  ["at file:///work/shop/pay.ts:3:9", ["/work/shop/pay.ts 3"]],
  ["app/(shop)/[id]/page.tsx", ["app/(shop)/[id]/page.tsx"]],
  [
    '`package.json`, Makefile:3 and "./a b"',
    ["package.json", "Makefile 3", "./a"],
  ],
  ["--config=conf/x.toml", ["conf/x.toml"]],
  ["../other/x", ["../other/x"]],
  ["**src/pay.ts**", ["src/pay.ts"]],
])("paths in %j", (text, paths) => {
  expect(found(text)).toEqual(paths);
});

test.each([
  "https://example.com/a.ts:12",
  "10.5 1.2.3 12:30 3/4 2026-12-27",
  "just words, and more.",
  "/ // . .. ...",
  "",
  `${"a/".repeat(600)}b.ts`,
])("none in %j", (text) => {
  expect(found(text)).toEqual([]);
});

test("a character that nobody sees is no part of one", () => {
  expect(found("src/pay\u{202e}st.ts")).toEqual(["src/pay", "st.ts"]);
});

test("a long line with nothing but slashes and brackets takes no time", () => {
  // The time of this process alone: others can keep the computer busy.
  const before = process.cpuUsage();
  for (const it of ["(", ")", "/", "a:1", "(1,1)", ".)"])
    for (const end of ["", "x"]) found(it.repeat(200_000) + end);
  expect(process.cpuUsage(before).user / 1_000).toBeLessThan(2_000);
});
