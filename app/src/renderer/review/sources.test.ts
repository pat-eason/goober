// What must not happen to a comment without the user, read from the code itself.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const RENDERER = join(import.meta.dirname, "..");

/** Comments can name what the code must not do. */
const codeOf = (source: string) =>
  source.replaceAll(/\/\*[\s\S]*?\*\//g, "").replaceAll(/^\s*\/\/.*$/gm, "");
/** The code of the app without its tests, by where it is. */
const sources = new Map(
  readdirSync(RENDERER, { recursive: true, encoding: "utf8" })
    .filter((path) => /\.tsx?$/.test(path))
    .filter((path) => !/\.test\.tsx?$|\/testing\//.test(path))
    .sort()
    .map((path) => [path, codeOf(readFileSync(join(RENDERER, path), "utf8"))]),
);
const own = [...sources].filter(([path]) => path.startsWith("review/"));
const using = (what: RegExp) =>
  [...sources].filter(([, code]) => what.test(code)).map(([path]) => path);

test("the code is where these tests look for it", () => {
  expect(own.length).toBeGreaterThan(8);
});

test("one place writes comments, and only what the user does leads there", () => {
  expect(using(/"review\.(list|add|update|delete|mark_done)"/)).toEqual([
    "review/data/reviews.ts",
  ]);
  // The button on the comment and the key D: on a line, and in the drawer. Tasks
  // have something of that name too.
  const done = using(/\bmarkDone\(/).filter((it) => !it.startsWith("tasks/"));
  expect(done).toEqual([
    "review/card.tsx",
    "review/comments.tsx",
    "review/data/reviews.ts",
    "review/list.tsx",
  ]);
  // "Delete" on the comment.
  expect(using(/\btakeAway\(/)).toEqual([
    "review/card.tsx",
    "review/data/reviews.ts",
  ]);
});

test("the page stores nothing of it, and what a file says is only text", () => {
  for (const [path, code] of own)
    expect(code, path).not.toMatch(
      /localStorage|sessionStorage|indexedDB|caches\.|document\.cookie|innerHTML|InnerHTML|console\./,
    );
});
