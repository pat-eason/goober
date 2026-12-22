// One thing has one word, on every page that tells about it. So each of these is
// written once, in words.ts, and everything else takes it from there.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { CAN_TALK, DRAG_IT_BACK, FOLDER, SETUP, WAYS_OUT } from "./words.ts";

const RENDERER = join(import.meta.dirname, "..");
const HOME = "workspaces/words.ts";
/** There "Use it as it is" is about what an agent has written. */
const ABOUT_A_DRAFT = ["threads/merge/form.tsx"];

const sources = readdirSync(RENDERER, { recursive: true, encoding: "utf8" })
  .filter((path) => /\.tsx?$/.test(path))
  .filter((path) => !/\.test\.tsx?$|\/testing\//.test(path))
  .map((path) => [path, readFileSync(join(RENDERER, path), "utf8")] as const);

const textsIn = (thing: object): string[] =>
  Object.values(thing).flatMap((each) =>
    typeof each === "string" ? [each] : textsIn(each),
  );

/**
 * Files that have it as a text of its own: in quotes, or between two tags. In a
 * longer sentence the same words can mean something else.
 */
const having = (text: string): string[] => {
  const words = text
    .replaceAll(/[.*+?^${}()|[\]\\]/g, "\\$&")
    .replaceAll(" ", "\\s+");
  const alone = new RegExp(`["'\`>]\\s*${words}\\s*["'\`<]`);
  return sources.filter(([, code]) => alone.test(code)).map(([path]) => path);
};

test("project_page_states_words: each is in one place of the source", () => {
  expect(sources.length).toBeGreaterThan(100);
  const all = [SETUP, FOLDER, WAYS_OUT].flatMap(textsIn);
  expect(all.length).toBeGreaterThan(18);
  for (const text of [...all, CAN_TALK]) {
    const others = having(text).filter((path) => !ABOUT_A_DRAFT.includes(path));
    expect(others, text).toEqual([HOME]);
  }
});

test("project_page_states_words: a sentence names the button that is there", () => {
  expect(DRAG_IT_BACK).toContain(`choose ${FOLDER.rebuild}.`);
  // What these were called before is nowhere any more.
  const before =
    /choose Recover|Use it anyway|Change the setup|The folder isn't there|[>"`]\s*(Recover|In the Trash)\s*[<"`]/;
  const found = sources.filter(([, code]) => before.test(code));
  expect(found.map(([path]) => path)).toEqual([]);
});
