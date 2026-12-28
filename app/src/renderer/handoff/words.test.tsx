// One word for one thing, in everything that the screens of a handoff say. That
// they say nothing else is in sources.test.ts.

import { expect, test } from "vitest";
import * as words from "./words.ts";

// Those that take more than a number or a name.
const {
  afterReading,
  comesAfter,
  costOf,
  notTold,
  ofTask,
  onBranch,
  nameOfFolder,
  outside,
  sizeOf,
  startedAt,
  startedWithout,
  takenOff,
  toolAt,
  workingSince,
  writtenOutWords,
  ...simple
} = words;

/** Every text, under the name that it has in words.ts. */
function textsOf(thing: unknown, name = ""): [name: string, text: string][] {
  if (typeof thing === "string") return [[name, thing]];
  if (typeof thing === "function")
    return textsOf(thing(...Array(thing.length).fill("3")), name);
  if (typeof thing !== "object" || thing === null) return [];
  return Object.entries(thing).flatMap(([key, value]) =>
    textsOf(value, name ? `${name}.${key}` : key),
  );
}

const all = textsOf(simple);
const having = (what: RegExp): string[] =>
  all.filter(([, text]) => what.test(text)).map(([name]) => name);

test("handoff_copy: every text is looked at", () => {
  expect(all.length).toBeGreaterThan(90);
  expect(having(/undefined|\[object/)).toEqual([]);
});

test("handoff_copy: it is handed off, and nobody says that it was done", () => {
  expect(words.handOffTo("claude")).toBe("Hand off to Claude Code");
  expect(words.handOffTo("codex")).toBe("Hand off to Codex");
  expect(words.handOffTo(undefined)).toBe("Hand off to a coding tool");
  expect(words.handedOff("codex")).toBe("Handed off to Codex");
  expect(words.instead("codex")).toBe("Codex instead");
  expect(having(/hand(s|ed)?-off|hand it|send to|dispatch/i)).toEqual([]);
  // Goober knows what it gave to a tool, and not what came of it.
  expect(
    having(/\b(finished|fixed|complete[ds]?|safe|verified|understood)\b/i),
  ).toEqual([]);
  // As something that somebody does, and never of a build.
  expect(having(/\bdone\b/i)).toEqual([
    "PAGE.field",
    "PAGE.empty",
    "BAR.writing",
    "BAR.done",
    // The user has said it of a task.
    "ASKED.isDone",
  ]);
});

test("handoff_copy: a build is told by its tool, its time and what was in it", () => {
  const now = new Date(2030, 0, 1, 12).getTime();
  const run = { tool: "codex", created_at: now - 60_000 } as never;
  expect(toolAt(run, now)).toMatch(/^Codex, today at .*\d [AP]M$/);
  expect(ofTask(run, now)).toMatch(
    /^Codex was asked for this today at .*\d [AP]M\.$/,
  );
  expect(words.askedFor(3, 1)).toBe("3 tasks and 1 decision.");
  expect(words.askedFor(1, 0)).toBe("1 task.");
  expect(words.askedFor(0, 0)).toBe("Without any task.");
  const without = (skipped: boolean, left_out: number) =>
    startedWithout({ skipped, left_out });
  expect(without(true, 0)).toBe("It was started without a task list.");
  expect(without(false, 0)).toBeUndefined();
  expect(without(false, 1)).toBe(
    "It was started without one open task of the plan. It stayed on the list.",
  );
  expect(without(false, 2)).toBe(
    "It was started without 2 open tasks of the plan. They stayed on the list.",
  );
});

test("handoff_copy: nothing is called what it isn't", () => {
  expect(having(/\b(brief|preview|confirmation|run|agent)s?\b/i)).toEqual([
    // Who wrote it, for somebody who has it read out.
    "TEXT.said",
    // What a program does.
    "NEWS.lost",
    "AFTER.works",
    "AFTER.noTab",
  ]);
  expect(having(/grey|colour|cancelled|\bwhilst\b/i)).toEqual([]);
  // No tool is named, except by its table.
  const plain = all.filter(([, text]) => /claude|codex/i.test(text));
  expect(plain).toEqual([]);
});

test("each number has its own words", () => {
  expect(words.TASKS.title(1)).toBe("1 task is open.");
  expect(words.TASKS.title(2)).toBe("2 tasks are open.");
  expect(words.TASKS.words(1)).toBe(
    "Check it, or go on without it and it stays on the list.",
  );
  expect(words.TASKS.confirm(3)).toBe("Confirm 3 tasks");
  expect(words.TASKS.someOut(1)).toBe(
    "You have left out 1 of them. It stays on the list.",
  );
  expect(words.NEWS.added(1)).toBe("A task was added since you looked.");
  expect(words.NEWS.added(2)).toBe("2 tasks were added since you looked.");
  expect(words.DECISIONS.title(1)).toBe("1 decision is still open.");
  expect(words.DECISIONS.told(undefined)).toBe(
    "Your coding tool is told to ask you and not to choose.",
  );
});

test("tasks are confirmed for one tool, and the other one is named", () => {
  expect(words.confirmedBefore("codex", "claude", 1)).toBe(
    "You confirmed it for Codex. Confirm it once more for Claude Code.",
  );
  expect(words.confirmedBefore("claude", "codex", 3)).toBe(
    "You confirmed them for Claude Code. Confirm them once more for Codex.",
  );
  expect(words.TASKS.noBackground(true)).toContain("The document in the plan");
  expect(words.TASKS.noBackground(false)).not.toContain("document");
});

test("what an agent wrote after reading files is named, each of them", () => {
  expect(afterReading([2], [])).toBe("#2 was written after reading files.");
  expect(afterReading([2, 5], ["Which bed?"])).toBe(
    '#2, #5, and "Which bed?" were written after reading files.',
  );
});

test("a branch and a folder are shown with whatever hides in them", () => {
  const folder = {
    id: "w",
    repository_id: null,
    name: { text: "a\u202eb" },
    path: "/a",
    branch: "x\u200by",
  };
  expect(nameOfFolder(folder)).toBe("a<U+202E>b");
  expect(onBranch(folder)).toBe(", on the branch x<U+200B>y.");
  expect(onBranch({ ...folder, branch: null })).toBe(".");
});

test("another build is told by its session", () => {
  const now = new Date(2030, 0, 1, 12).getTime();
  const run = { created_at: now - 60_000 };
  expect(workingSince(run, undefined, now)).toMatch(
    /^It was started today at .*\d [AP]M\.$/,
  );
  expect(workingSince(run, "Refunds", now)).toMatch(/, from Refunds\.$/);
});

test("what is written out is explained, for the characters that are there", () => {
  const command = (shown: string) => ({
    shown,
    count: 1,
    why: "tool_command" as const,
  });
  const hidden = { shown: "<U+202E>", count: 1, why: "hidden" as const };
  expect(writtenOutWords("codex", [])).toEqual([]);
  expect(
    writtenOutWords("codex", [command("<U+0040>"), command("<U+0024>")]),
  ).toEqual([
    "Codex treats @ and $ as commands. Goober sends them written out, so they stay plain text.",
  ]);
  expect(writtenOutWords("codex", [command("<U+0040>")])).toEqual([
    "Codex treats @ as a command. Goober sends it written out, so it stays plain text.",
  ]);
  expect(writtenOutWords("claude", [hidden])).toEqual([
    "There is a character in this text that nobody can see. Goober sends it written out, as <U+202E>.",
  ]);
});

test("what else is a sentence is one", () => {
  expect(sizeOf({ size: 1, limit: 65_536 })).toBe("1 KB of 64 KB");
  expect(sizeOf({ size: 1_025, limit: 65_536 })).toBe("2 KB of 64 KB");
  expect(notTold("codex", ["Which database?"])).toBe(
    `Codex wasn't told of "Which database?", which came up while it started.`,
  );
  expect(outside({ other_sessions: 0, no_session: 0 })).toBe("");
  expect(outside({ other_sessions: 2, no_session: 1 })).toBe(
    "The project also has 2 tasks in other sessions and 1 task in no session. They are not in it.",
  );
  expect(startedAt({ created_at: 0 } as never, 0)).toMatch(/^Started .*\.$/);
  expect(comesAfter({ number: 2, why: "asked" } as never)).toMatch(
    /^It comes after .*2, which .*\.$/,
  );
});
