// What the list must not do by itself, read from the code: the order and the ways
// are the engine's, and only a click answers.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

const RENDERER = join(import.meta.dirname, "..");

/** Comments can name what the code must not do. */
const codeOf = (source: string) =>
  source.replaceAll(/\/\*[\s\S]*?\*\//g, "").replaceAll(/^\s*\/\/.*$/gm, "");
const sources = new Map(
  readdirSync(RENDERER, { recursive: true, encoding: "utf8" })
    .filter((path) => /\.tsx?$/.test(path))
    .filter((path) => !/\.test\.tsx?$|\/testing\//.test(path))
    .sort()
    .map((path) => [path, codeOf(readFileSync(join(RENDERER, path), "utf8"))]),
);
const inbox = [...sources].filter(([path]) => path.startsWith("inbox/"));
const using = (what: RegExp, files: Iterable<[string, string]> = sources) =>
  [...files].filter(([, code]) => what.test(code)).map(([path]) => path);

test("the code is where these tests look for it", () => {
  expect(sources.size).toBeGreaterThan(100);
  expect(inbox.length).toBeGreaterThan(15);
});

test("inbox_keeps_engine_order: nothing puts the items in another order", () => {
  const orders = /\.(sort|toSorted|reverse|toReversed)\(/;
  expect(using(orders, inbox)).toEqual([]);
  // There is one list. Whoever wants it takes it from there.
  expect(using(/"inbox\.items"/)).toEqual(["inbox/data/inbox.ts"]);
  expect(using(/"inbox\.list"/)).toEqual([]);
});

test("inbox_open_by_run_id: the place comes with the item, and a run goes by its id", () => {
  expect(using(/inbox\.open_target/)).toEqual([]);
  // There is none any more once the run is over.
  expect(using(/terminal_id/, inbox)).toEqual([]);
});

test("inbox_run_seen_on_open: what shows the terminal of a run says that it was seen", () => {
  expect(using(/"coding_run\.seen"/)).toEqual([
    // When the user dismisses it, with a click or with its key.
    "inbox/data/inbox.ts",
    "workarea/data/seen.ts",
  ]);
  expect(using(/\bdismiss\(\[?item/)).toEqual([
    "inbox/dismiss.tsx",
    "inbox/item.tsx",
  ]);
  // Every way leads to a tab, and this is what is in the tab of a run.
  expect(using(/\buseSeen\(/)).toEqual([
    "workarea/data/seen.ts",
    "workarea/kinds/coding-run.tsx",
  ]);
  expect(using(/\bKIND: TabKind = "coding_run"/)).toEqual([
    "workarea/kinds/coding-run.tsx",
  ]);
});

test("inbox_in_place_answer: an answer has one way to the engine, and it is never sent twice", () => {
  for (const call of ["answer", "later", "unlater"])
    expect(using(new RegExp(`"inbox\\.${call}"`))).toEqual([
      "inbox/data/inbox.ts",
    ]);
  expect(using(/\banswerItem\(/)).toEqual(["inbox/item.tsx"]);
  // The way to the next one, the number and the marks know nothing of answers.
  for (const path of ["next.ts", "count.tsx", "on-project.tsx", "visit.ts"])
    expect(sources.get(`inbox/${path}`), path).not.toMatch(
      /answerItem|\bcall\(|\.input\(|paste/,
    );
});
