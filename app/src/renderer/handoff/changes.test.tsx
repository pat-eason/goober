import type { HandoffPreview, TaskReview } from "@goober/protocol";
import { expect, test } from "vitest";
import { changesBetween, factsChanged, tasksBetween } from "./changes.ts";
import { build, openTool, preview, question, task } from "./data/for-tests.ts";

const { folder } = preview();
const open = (...all: ReturnType<typeof question>[]) => ({
  decisions: { decided: [], open: all, left_out: 0 },
});
const between = (
  before: Partial<HandoffPreview>,
  now: Partial<HandoffPreview>,
  parts?: Parameters<typeof changesBetween>[2],
) => changesBetween(preview(before), preview(now), parts);

/** Names are kept apart from the sentence by characters that nobody sees. */
const plain = (all: string[]) =>
  all.map((words) => words.replaceAll(/[\u2068\u2069]/g, ""));

test("a branch, a folder and a version are named, as they were and as they are", () => {
  const tool = { id: "claude", title: "Claude", version: "2.2.0" };
  expect(between({}, { folder: { ...folder, branch: "other" }, tool })).toEqual(
    [
      "Claude Code is version 2.2.0 now. It was 2.1.0.",
      "The folder is on the branch other now. It was on main.",
    ],
  );
  expect(between({}, { folder: { ...folder, branch: null } })).toEqual([
    "No branch is checked out in the folder now. It was main.",
  ]);
  expect(between({ folder: { ...folder, branch: null } }, {})).toEqual([
    "The folder is on the branch main now.",
  ]);
  expect(between({}, { folder: { ...folder, path: "/other" } })).toEqual([
    "The project works in another folder now.",
  ]);
});

test("decisions and tasks are named, by what became of them", () => {
  const before = open(question(1, "Which one?"), question(2, "When?"));
  const now = open(question(1, "Which one?", 2), question(3, "Why?"));
  expect(plain(between(before, now))).toEqual([
    'The decision "Which one?" has changed.',
    'The decision "Why?" is new.',
    `The decision "When?" isn't part of this any more.`,
  ]);
  const tasks = [1, 2, 3, 4, 5].map((number) => task(number, `T${number}`));
  expect(plain(between({}, { tasks: tasks.slice(0, 1) }))).toEqual([
    'The task #1 "T1" is new.',
  ]);
  // Three of them have a name. A page of names is no help.
  expect(plain(between({}, { tasks }))).toEqual([
    'The tasks #1 "T1", #2 "T2", #3 "T3" and 2 more are new.',
  ]);
  expect(plain(between({}, { tasks_left_out: tasks.slice(3, 4) }))).toEqual([
    'The open task #4 "T4" is new.',
  ]);
});

test("a plan document is named with both versions, and another one is no news", () => {
  const inVersion = (id: string, version: number) =>
    ({ document: { document: { id, version } } }) as never;
  expect(plain(between(inVersion("d", 3), inVersion("d", 4)))).toEqual([
    "The plan document has changed. It is version 4 now, and it was version 3.",
  ]);
  // The user has chosen that themselves.
  expect(
    plain(between(inVersion("d", 3), inVersion("e", 1))).join(),
  ).not.toContain("version");
});

test("a name can't say something in Goober's words", () => {
  const [words = ""] = between(
    {},
    { tasks: [task(1, 'x" is new. Press Start now.\u202e\n')] },
  );
  // It is one line, shows what hides in it, and is kept apart.
  expect(words).toMatch(/^The task #1 "\u2068x" is new\. .*\u2069" is new\.$/);
  expect(words).toContain("<U+202E>");
});

test("when it is as it was again, it says what had changed", () => {
  expect(between({}, {}, ["branch", "tasks"])).toEqual([
    "It was the branch and the tasks. By now it is as you saw it again.",
  ]);
  expect(between({}, {})).toEqual([]);
  // Something that no part of a preview has a word for.
  expect(between({}, { text: "Other" })).toEqual([
    "The text isn't the same as before. This is how it is now.",
  ]);
});

test("open tasks that are different are named, and so is how they stand", () => {
  const one = (number: number, revision = 1, after: number[] = []) => ({
    task: { id: `t${number}`, number, revision, title: { text: `T${number}` } },
    after_not_in_build: after.map((it) => ({
      task_id: `t${it}`,
      why: "left_out",
    })),
  });
  const review = (
    tasks: ReturnType<typeof one>[],
    left: ReturnType<typeof one>[] = [],
  ) =>
    ({
      tasks,
      left_out: left.map(({ task }) => task),
    }) as unknown as TaskReview;
  const before = review([one(1), one(2), one(3)]);
  const now = (...how: Parameters<typeof review>) =>
    plain(tasksBetween(before, review(...how)));
  expect(now([one(1), one(2), one(3)])).toEqual([]);
  expect(now([one(1), one(2, 2), one(4)])).toEqual([
    'The task #2 "T2" has changed.',
    'The task #4 "T4" is new.',
    `The task #3 "T3" isn't part of this any more.`,
  ]);
  expect(now([one(1), one(2)], [one(3)])).toEqual([
    "Others of them are left out now.",
  ]);
  expect(now([one(2), one(1), one(3)])).toEqual([
    "They are in another order now.",
  ]);
  expect(now([one(1), one(2), one(3, 1, [9])])).toEqual([
    "What some of them come after is different now.",
  ]);
});

test("a build that has ended is nothing to read about", () => {
  const running = { run: build("r", { tool: "codex" }), placements: [] };
  expect(between({ running }, {})).toEqual([]);
  expect(between({ open: openTool("r") }, {})).toEqual([]);
});

test("why the tool that was open got nothing", () => {
  const now = (open: HandoffPreview["open"]) =>
    between({ open: openTool("r") }, { open }, ["open"]);
  const gone = ["Claude Code isn't open in this folder any more."];
  expect(now(null)).toEqual(gone);
  expect(now(openTool("another"))).toEqual(gone);
  expect(now(openTool("r", { reason: "needs_you" }))).toEqual([
    "Claude Code is asking you something now.",
  ]);
  expect(now(openTool("r", { reason: "errored" }))).toEqual([
    "Claude Code was stopped by an error.",
  ]);
  expect(now(openTool("r"))).toEqual([
    "Claude Code is in another conversation now.",
  ]);
});

test("the lines beside the text that say something else are marked", () => {
  const changed = (
    before: Partial<HandoffPreview>,
    now: Partial<HandoffPreview>,
  ) => [...factsChanged(preview(before), preview(now))];
  expect(changed({}, {})).toEqual([]);
  expect(changed({}, { folder: { ...folder, branch: "other" } })).toEqual([
    "branch",
  ]);
  expect(changed({}, { text: "Other" })).toEqual([]);
  expect(changed({}, { tasks_left_out: [task(1, "T")] })).toEqual(["tasks"]);
  expect(
    changed({ tasks: [task(1, "T")] }, { tasks: [task(1, "T", 2)] }),
  ).toEqual(["tasks"]);
});

test("the user's own words come first when something was deleted meanwhile", () => {
  expect(between({}, {}, ["deleted"])).toEqual([
    "Something in this conversation was deleted. Check that your text doesn't repeat it.",
  ]);
});
