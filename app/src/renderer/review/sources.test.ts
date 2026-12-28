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

test("one place sends, and only the button below the whole text leads there", () => {
  expect(using(/"review\.preview"/)).toEqual(["review/send/preview.ts"]);
  expect(using(/"review\.(send|send_now|cancel|copied)"/)).toEqual([
    "review/send/send.ts",
  ]);
  // The page with all of the text on it.
  for (const what of [/\bsendShown\(/, /\bsayCopied\(/])
    expect(using(what)).toEqual([
      "review/send/dialog.tsx",
      "review/send/send.ts",
    ]);
  const dialog = sources.get("review/send/dialog.tsx") ?? "";
  expect(dialog.match(/\bsendShown\(/g)).toHaveLength(1);
  // It counts only when it has been in its place for a moment.
  const pressed = dialog.match(
    /<StartButton[\s\S]*?press=\{\(\) => void send\(\)\}/g,
  );
  expect(pressed).toHaveLength(1);
  expect(dialog.match(/\bsend\(\)/g)).toHaveLength(1);
  // The buttons beside what waits. A plan has a page of its own for that.
  for (const what of [/\bsendNow\(/, /\bcancelSend\(/])
    expect(using(what)).toEqual([
      "handoff/waiting.tsx",
      "review/send/send.ts",
      "review/send/waits.tsx",
    ]);
});

test("nothing opens the page for a text but what the user presses", () => {
  // In the drawer, and above the text of a file.
  expect(using(/\baskToSend\(/)).toEqual([
    "review/list.tsx",
    "review/send-button.tsx",
    "review/send/asking.ts",
    "review/send/waits.tsx",
  ]);
  // A text that is there already, to be changed and sent.
  expect(using(/\baskToSendText\(/)).toEqual([
    // "Commit and open a pull request", in the drawer and above the last file.
    "review/commit-button.tsx",
    "review/send/waits.tsx",
  ]);
});

test("the page stores nothing of it, and what a file says is only text", () => {
  for (const [path, code] of own)
    expect(code, path).not.toMatch(
      /localStorage|sessionStorage|indexedDB|caches\.|document\.cookie|innerHTML|InnerHTML|console\./,
    );
});
