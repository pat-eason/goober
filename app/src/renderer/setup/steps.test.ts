import { describe, expect, test, vi } from "vitest";
import type { There } from "./steps.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { countDone, sayWhere, stepAt, stepsOf } = await import("./steps.ts");

const NO_PLAN = { burst_ask: null, daily_stop: null };
const ON_PLAN = {
  burst_ask: { requests: 20 },
  daily_stop: { requests: 300 },
};
const NOTHING: There = {
  limits: { burst_ask: null, daily_stop: null, plan: NO_PLAN },
  project: undefined,
  places: [],
  agents: [],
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
  test("nothing is there, so models are next", () => {
    expect(states({})).toEqual([
      "model next",
      "limits later",
      "project later",
      "agent later",
    ]);
  });

  test("a plan is enough for the first step, as a key is", () => {
    for (const place of ["claude_plan", "chatgpt", "keys", "litellm"] as const)
      expect(states({ places: [place] }).slice(0, 2)).toEqual([
        "model done",
        "limits next",
      ]);
  });

  test("which limits are needed depends on where models come from", () => {
    const limits = (there: Partial<There>) => states(there)[1];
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
    const places = ["keys"] as const;
    const one = { ...DOLLARS, daily_stop: null };
    expect(states({ places, limits: one })[1]).toBe("limits next");
    expect(states({ places, limits: DOLLARS })[1]).toBe("limits done");
  });

  test("what is there already is done, wherever it is in the order", () => {
    expect(states({ limits: DOLLARS, agents: ["a1"] })).toEqual([
      "model next",
      "limits done",
      "project later",
      "agent done",
    ]);
  });

  test("with all of them nothing is next", () => {
    const steps = stepsOf({
      limits: DOLLARS,
      project: "p1",
      places: ["keys"],
      agents: ["a1"],
    });
    expect(countDone(steps)).toBe(4);
    expect(steps.some(({ state }) => state === "next")).toBe(false);
  });

  test("it says ids and states, and nothing that somebody wrote", () => {
    const steps = stepsOf({ ...NOTHING, project: "p1", agents: ["a1"] });
    for (const step of steps)
      expect(Object.keys(step).toSorted()).toEqual(["id", "state"]);
  });
});

test("the page of a step knows which one it is", () => {
  expect(stepAt(["home", "models"])).toBe("model");
  expect(stepAt(["home", "limits", "projects"])).toBe("limits");
  expect(stepAt(["projects", "new-project", "any", "home"])).toBe("project");
  expect(stepAt(["agents", "new", "home"])).toBe("agent");
  expect(stepAt(["home"])).toBeUndefined();
  expect(stepAt(["agents", "a1"])).toBeUndefined();
  expect(sayWhere("limits")).toBe("2 of 4");
});
