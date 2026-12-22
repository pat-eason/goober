import type { TaskCounts } from "@goober/protocol";
import { expect, test } from "vitest";
import { ofLetGo, ofMerge } from "./ended.ts";

const NONE: TaskCounts = {
  waiting: 0,
  accepted: 0,
  open: 0,
  open_elsewhere: 0,
  in_plan: 0,
};
const letGo = (counts: Partial<TaskCounts>) => ofLetGo({ ...NONE, ...counts });

test("discard_says_tasks: what is let go says what is skipped and what stays", () => {
  expect(letGo({ waiting: 3, open: 2 })).toBe(
    "3 task suggestions from it still wait for your yes, and will be skipped. The 2 tasks that you added from it stay, set aside until you say what becomes of them.",
  );
  expect(letGo({ waiting: 1 })).toBe(
    "The task suggestion from it that still waits for your yes will be skipped.",
  );
  expect(letGo({ open: 1, open_elsewhere: 1 })).toBe(
    "The task that you added from it stays, set aside until you say what becomes of it. It isn't in this session's plan any more.",
  );
  expect(letGo({ open: 2, open_elsewhere: 2 })).toMatch(
    / None of them is in this session's plan any more\.$/,
  );
  expect(letGo({ open: 3, open_elsewhere: 1 })).toMatch(
    / 1 of them isn't in this session's plan any more\.$/,
  );
  expect(letGo({ open: 3, open_elsewhere: 2 })).toMatch(
    / 2 of them aren't in this session's plan any more\.$/,
  );
  // One that is marked done stays as it is, and there is nothing to say of it.
  expect(letGo({ accepted: 2 })).toBeUndefined();
  expect(letGo({})).toBeUndefined();
});

test("merge_says_tasks: nothing becomes of them when a thread comes back", () => {
  const some = { ...NONE, waiting: 3, accepted: 1, open: 1 };
  const said =
    "The task that you added from it stays as it is. 3 suggestions from it still wait for your yes in the plan.";
  expect(ofMerge(some, "recap")).toBe(said);
  expect(ofMerge(some, "full")).toBe(said);
  expect(ofMerge(some, "handoff")).toBe(
    `${said} The plan of the new session starts empty.`,
  );
  expect(ofMerge(NONE, "handoff")).toBeUndefined();
});
