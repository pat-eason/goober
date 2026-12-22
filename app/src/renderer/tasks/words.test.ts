// One word for one thing, in everything that the screens of the tasks say.

import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import * as words from "./words.ts";

/** It does for a number, for a name, and for a list of either. */
const SOME = ["3"];

/** Every text, under the name that it has in words.ts. */
function textsOf(thing: unknown, name = ""): [name: string, text: string][] {
  if (typeof thing === "string") return [[name, thing]];
  if (typeof thing === "function")
    return textsOf(thing(...Array(thing.length).fill(SOME)), name);
  if (typeof thing !== "object" || thing === null) return [];
  return Object.entries(thing).flatMap(([key, value]) =>
    textsOf(value, name ? `${name}.${key}` : key),
  );
}

const all = textsOf(words);
const having = (what: RegExp): string[] =>
  all.filter(([, text]) => what.test(text)).map(([name]) => name);

test("tasks_copy: every text is looked at", () => {
  expect(all.length).toBeGreaterThan(80);
  expect(having(/undefined|\[object/)).toEqual([]);
});

test("tasks_copy: a suggestion is skipped, and a task is dropped", () => {
  // The list has both, as the engine doesn't tell them apart.
  expect(having(/\bskip/i)).toEqual([
    "OFF.why",
    "SUGGESTION.skip",
    "SUGGESTION.skipAll",
    "SUGGESTION.isSkipped",
    "SUGGESTION.areSkipped",
    "SUGGESTION.hasMoved",
    "SUGGESTION.isOver",
    // With the thread that it came up in.
    "ENDED.skipped",
  ]);
  // Also where an agent suggests that a task goes.
  expect(having(/\bdrop/i)).toEqual([
    "OFF.why",
    "TASK.drop",
    "TASK.isDropped",
    "SUGGESTION.dropIt",
    "REFUSED.limit",
  ]);
  // There is a yes for each one, and none for several.
  expect(having(/\b(add|replace|accept) (all|both|every)/i)).toEqual([]);
});

test("tasks_copy: it is the user who marks a task done", () => {
  // As a word of its own it would say that something had been checked.
  expect(having(/^(done|completed?|finished|fixed|ready)\W*$/i)).toEqual([]);
  expect(having(/\b(complete|finish|resolve|verif)/i)).toEqual([]);
  expect(having(/\bdone\b/i)).toEqual([
    "TASK.markedDone",
    "TASK.noDoneWhen",
    "TASK.doneWhen",
    "TASK.markDone",
    "TASK.isDone",
    "FORM.doneWhen",
    "FORM.doneWhenNote",
    "DONE.title",
    "REFUSED.limit",
  ]);
  expect(words.TASK.markDone).toBe("Mark done");
  expect(words.TASK.markedDone("today at 2:58 PM")).toBe(
    "Marked done today at 2:58 PM",
  );
});

test("tasks_copy: nothing is called what it isn't", () => {
  // What an agent is told is its background, and what costs money says so.
  expect(having(/\bbrief/i)).toEqual([]);
  expect(having(/\b(item|todo|to-do|ticket|issue|backlog)s?\b/i)).toEqual([]);
  expect(having(/colour|cancelled|\bwhilst\b/i)).toEqual([]);
  // No tool is named, and nothing is offered that isn't there yet.
  expect(having(/claude|codex|opencode|hand.?off|hand it/i)).toEqual([]);
});

test("tasks_copy: the screens say nothing that isn't in words.ts", () => {
  const sources = readdirSync(import.meta.dirname, { encoding: "utf8" }).filter(
    (path) => path.endsWith(".tsx"),
  );
  expect(sources.length).toBeGreaterThan(8);
  const own = sources.flatMap((path) => {
    const code = readFileSync(join(import.meta.dirname, path), "utf8")
      .replaceAll(/\/\*[\s\S]*?\*\/|^\s*\/\/.*$/gm, "")
      .replaceAll("=>", "");
    const between =
      code.match(/>[^<>{}()=;:]*[a-z]{2}[^<>{}()=;:]*<\//gi) ?? [];
    const said =
      code.match(/(aria-label|title|placeholder|label|alt)="[^"]+"/g) ?? [];
    return [...between, ...said].map((text) => `${path}: ${text}`);
  });
  expect(own).toEqual([]);
});
