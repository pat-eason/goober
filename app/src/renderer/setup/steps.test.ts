import { describe, expect, test, vi } from "vitest";
import type { There } from "./steps.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { countDone, isNew, sayWhere, stepAt, stepsOf } = await import(
  "./steps.ts"
);

const NO_PLAN = { burst_ask: null, daily_stop: null };
const ON_PLAN = {
  burst_ask: { requests: 20 },
  daily_stop: { requests: 300 },
};
const NOTHING: There = {
  limits: { burst_ask: null, daily_stop: null, plan: NO_PLAN },
  project: undefined,
  places: [],
};
const DOLLARS = {
  burst_ask: "off",
  daily_stop: { micro_usd: 10_000_000 },
  plan: NO_PLAN,
} as const;
const REQUESTS = { burst_ask: null, daily_stop: null, plan: ON_PLAN };

const states = (there: Partial<There>) =>
  stepsOf({ ...NOTHING, ...there }).map(({ id, state }) => `${id} ${state}`);

describe("what is left before the first answer", () => {
  test("nothing is there, so the code is next, and the limits are last", () => {
    expect(states({})).toEqual(["project next", "model later", "limits later"]);
    expect(states({ project: "p1" })).toEqual([
      "project done",
      "model next",
      "limits later",
    ]);
  });

  test("a plan is enough for the models, as a key is", () => {
    for (const place of ["claude_plan", "chatgpt", "keys", "litellm"] as const)
      expect(states({ project: "p1", places: [place] })).toEqual([
        "project done",
        "model done",
        "limits next",
      ]);
  });

  test("which limits are needed depends on where models come from", () => {
    const limits = (there: Partial<There>) =>
      states({ project: "p1", ...there })[2];
    const onPlan = ["claude_plan"] as const;
    expect(limits({ places: onPlan, limits: REQUESTS })).toBe("limits done");
    expect(limits({ places: onPlan, limits: DOLLARS })).toBe("limits next");
    expect(limits({ places: ["keys"], limits: DOLLARS })).toBe("limits done");
    expect(limits({ places: ["keys"], limits: REQUESTS })).toBe("limits next");
    // Whoever has both needs both.
    const both = ["chatgpt", "litellm"] as const;
    expect(limits({ places: both, limits: REQUESTS })).toBe("limits next");
    expect(limits({ places: both, limits: DOLLARS })).toBe("limits next");
    expect(
      limits({ places: both, limits: { ...DOLLARS, plan: ON_PLAN } }),
    ).toBe("limits done");
  });

  test("one limit is not enough, and one that is off counts as chosen", () => {
    const there = { project: "p1", places: ["keys"] } as const;
    const one = { ...DOLLARS, daily_stop: null };
    expect(states({ ...there, limits: one })[2]).toBe("limits next");
    expect(states({ ...there, limits: DOLLARS })[2]).toBe("limits done");
  });

  test("what is there already is done, wherever it is in the order", () => {
    expect(states({ limits: DOLLARS })).toEqual([
      "project next",
      "model later",
      "limits done",
    ]);
    expect(states({ places: ["keys"], limits: DOLLARS })).toEqual([
      "project next",
      "model done",
      "limits done",
    ]);
  });

  test("with all of them nothing is next", () => {
    const steps = stepsOf({
      limits: DOLLARS,
      project: "p1",
      places: ["keys"],
    });
    expect(countDone(steps)).toBe(3);
    expect(steps.some(({ state }) => state === "next")).toBe(false);
  });

  test("it says ids and states, and nothing that somebody wrote", () => {
    for (const step of stepsOf({ ...NOTHING, project: "p1" }))
      expect(Object.keys(step).toSorted()).toEqual(["id", "state"]);
  });
});

test("nothing was ever there, and all of it is put away, are two things", () => {
  const none = { all: 0, open: 0 };
  const some = { all: 2, open: 1 };
  const away = { all: 2, open: 0 };
  expect(isNew(0, none, none, none)).toBe(true);
  // What somebody has set up already is no reason to be somewhere else.
  expect(isNew(0, some, some, some)).toBe(true);
  expect(isNew(0, away, none, none)).toBe(false);
  expect(isNew(0, some, away, none)).toBe(false);
  expect(isNew(0, some, some, away)).toBe(false);
  // Something has begun, with an agent or with a coding tool.
  expect(isNew(1, some, some, none)).toBe(false);
});

test("the page of a step knows which one it is", () => {
  expect(stepAt(["home", "models"])).toBe("model");
  expect(stepAt(["home", "limits", "projects"])).toBe("limits");
  expect(stepAt(["projects", "new-project", "any", "home"])).toBe("project");
  expect(stepAt(["agents", "new", "home"])).toBeUndefined();
  expect(stepAt(["home"])).toBeUndefined();
  expect(sayWhere("project")).toBe("1 of 3");
  expect(sayWhere("limits")).toBe("3 of 3");
});
