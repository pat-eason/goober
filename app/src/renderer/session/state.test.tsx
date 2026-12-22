import type { PlaceMarks } from "@goober/protocol";
import { expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { stateOf, stateOfMore } = await import("./state.tsx");
const { activityOf } = await import("../workarea/data/marks.ts");

const NOTHING = { waiting: 0, unsure: 0, runs: 0, terminals: 0 };
const says = (change: Partial<typeof NOTHING>, isWriting = false) => {
  const state = stateOf({ ...NOTHING, ...change }, isWriting);
  return state && [state.mark, state.words];
};

test("nothing is said where nothing goes on", () => {
  expect(says({})).toBeUndefined();
  expect(stateOfMore(0)).toBeUndefined();
});

test("what waits for the user comes before everything that is at work", () => {
  const busy = { unsure: 1, runs: 2, terminals: 3 };
  expect(says({ ...busy, waiting: 1 }, true)).toEqual([
    "waits",
    "waits for your answer",
  ]);
  expect(says({ ...busy, waiting: 2 })).toEqual([
    "waits",
    "2 things wait for your answer",
  ]);
  expect(says(busy)).toEqual(["unsure", "may be waiting for you"]);
});

test("what is at work is named, one or many", () => {
  expect(says({ runs: 1, terminals: 1 }, true)).toEqual([
    "works",
    "an agent is writing",
  ]);
  expect(says({ runs: 1, terminals: 1 })?.[1]).toBe(
    "a coding agent is at work",
  );
  expect(says({ runs: 2 })?.[1]).toBe("2 coding agents are at work");
  expect(says({ terminals: 1 })?.[1]).toBe("a terminal is running");
  expect(says({ terminals: 4 })?.[1]).toBe("4 terminals are running");
});

test("the count is that of the tabs that wait, and an unsure one isn't among them", () => {
  const marks = {
    place: { session: "s" },
    terminals_running: 1,
    runs_working: 1,
    waiting: 2,
    tabs: [
      { kind: "thread", ref: "t", waiting: 5 },
      { kind: "coding_run", ref: "r", waiting: 9 },
      { kind: "coding_run", ref: "q", unsure: true },
    ],
  } as unknown as PlaceMarks;
  const activity = activityOf(marks);
  expect(activity).toEqual({ waiting: 2, unsure: 1, runs: 1, terminals: 1 });
  expect(stateOf(activity, false)?.count).toBe(2);
  expect(stateOfMore(2)?.count).toBe(2);
});
