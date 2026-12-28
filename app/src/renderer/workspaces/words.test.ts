// One thing has one word, on every page that tells about it. So each of these is
// written once, in words.ts, and everything else takes it from there.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import {
  CAN_TALK,
  DRAG_IT_BACK,
  FOLDER,
  fetchedWords,
  fetchFromWords,
  SETUP,
  WAYS_OUT,
} from "./words.ts";

const RENDERER = join(import.meta.dirname, "..");
const HOME = "workspaces/words.ts";
/** Where the same words are about something else, and may change without these. */
const ABOUT_OTHERS: Record<string, string[]> = {
  // What an agent has written.
  [SETUP.skip]: ["threads/merge/form.tsx"],
  // Whether a program is on this Mac.
  [FOLDER.check]: ["tools/card.tsx"],
};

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
    const others = ABOUT_OTHERS[text] ?? [];
    expect(having(text).sort(), text).toEqual([...others, HOME].sort());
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

test("fetch_words: how old the branches of the remotes are", () => {
  const now = new Date(2026, 5, 10, 12).getTime();
  const minute = 60_000;
  expect(fetchedWords(now, now)).toBe("Last fetched just now.");
  expect(fetchedWords(now - 6 * minute, now)).toBe("Last fetched 6 min ago.");
  expect(fetchedWords(now - 30 * 60 * minute, now)).toMatch(
    /^Last fetched yesterday at 6:00.AM\.$/,
  );
  expect(fetchedWords(null, now)).toBe("Fetch to see what others have pushed.");
});

test("whoever fetches sees all of the hosts first", () => {
  expect(fetchFromWords([])).toBe("Fetch");
  expect(fetchFromWords(["github.com"])).toMatch(
    /^Fetch from \W*github\.com\W*$/,
  );
  expect(fetchFromWords(["github.com", "a.example", "b.example"])).toMatch(
    /^Fetch from \W*github\.com\W*, \W*a\.example\W*, and \W*b\.example\W*$/,
  );
  // One can be called anything in the settings of ssh.
  expect(fetchFromWords(["git\u202ehub"])).toContain("U+202E");
});
