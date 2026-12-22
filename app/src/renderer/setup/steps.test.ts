import { describe, expect, test, vi } from "vitest";
import type { There } from "./steps.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { countDone, stepsOf } = await import("./steps.ts");

const NOTHING: There = {
  limits: { burst_ask: null, daily_stop: null },
  project: undefined,
  providers: [],
  agents: [],
};
const CHOSEN = {
  burst_ask: "off",
  daily_stop: { micro_usd: 10_000_000 },
} as const;

const states = (there: Partial<There>) =>
  stepsOf({ ...NOTHING, ...there }).map(({ id, state }) => `${id} ${state}`);

describe("what is left before the first answer", () => {
  test("nothing is there, so the limits are next", () => {
    expect(states({})).toEqual([
      "limits next",
      "project later",
      "model later",
      "agent later",
    ]);
  });

  test("one limit is not enough, and one that is off counts as chosen", () => {
    expect(states({ limits: { ...CHOSEN, daily_stop: null } })[0]).toBe(
      "limits next",
    );
    expect(states({ limits: CHOSEN })).toEqual([
      "limits done",
      "project next",
      "model later",
      "agent later",
    ]);
  });

  test("what is there already is done, wherever it is in the order", () => {
    expect(states({ providers: ["litellm"], agents: ["a1"] })).toEqual([
      "limits next",
      "project later",
      "model done",
      "agent done",
    ]);
  });

  test("with all of them nothing is next", () => {
    const steps = stepsOf({
      limits: CHOSEN,
      project: "p1",
      providers: ["anthropic"],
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
