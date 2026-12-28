import type { UsageToday } from "@goober/protocol";
import { describe, expect, test, vi } from "vitest";
import type { Limits } from "../nav/data/limits.ts";
import type { Facts } from "../providers/places.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { sayDollars, sayRequests, unitsToday } = await import("./today.ts");

const NEVER = { burst_ask: null, daily_stop: null };
const NOT_CHOSEN: Limits = { ...NEVER, plan: NEVER };
const DOLLARS: Limits = {
  burst_ask: { micro_usd: 2_000_000 },
  daily_stop: { micro_usd: 10_000_000 },
  plan: NEVER,
};
const NOTHING: Facts = {
  claude_plan: { is: "away", why: "missing", chosen: false },
  chatgpt: { is: "away", why: "signed_out", chosen: false },
  keys: { is: "away", why: "no_key", chosen: false },
  litellm: { is: "away", why: "no_address", chosen: false },
};
const FOUND = {
  is: "ready",
  plan: "max",
  used_up: null,
  chosen: false,
} as const;
const PLAN: Partial<Facts> = { claude_plan: { ...FOUND, chosen: true } };
const KEY: Partial<Facts> = {
  keys: { is: "ready", companies: ["openai"], chosen: true },
};

describe("what of today is in the status bar", () => {
  const units = (
    facts: Partial<Facts>,
    used: Partial<UsageToday> = {},
    limits = NOT_CHOSEN,
  ) => {
    const none = { spent_micro_usd: 0, reserved_micro_usd: 0, unpriced: 0 };
    const today = { ...none, plan_requests: 0, ...used } as UsageToday;
    return unitsToday(today, limits, { ...NOTHING, ...facts });
  };

  test("nothing before there is anything to count", () => {
    expect(units({})).toEqual([]);
    // Found is not chosen.
    expect(units({ claude_plan: FOUND })).toEqual([]);
  });

  test("somebody with only a plan sees no dollars", () => {
    expect(units(PLAN)).toEqual(["requests"]);
    // They had a key before.
    expect(units(PLAN, {}, DOLLARS)).toEqual(["requests"]);
  });

  test("with both kinds the plans come first", () => {
    expect(units({ ...PLAN, ...KEY })).toEqual(["requests", "dollars"]);
    expect(units(KEY)).toEqual(["dollars"]);
  });

  test("what was used today stays, whatever is chosen now", () => {
    expect(units(KEY, { plan_requests: 2 })).toEqual(["requests", "dollars"]);
    for (const used of [
      { spent_micro_usd: 1 },
      { reserved_micro_usd: 1 },
      { unpriced: 1 },
    ])
      expect(units(PLAN, used)).toEqual(["requests", "dollars"]);
  });

  test("limits in dollars without a key are still to be seen", () => {
    expect(units({}, {}, DOLLARS)).toEqual(["dollars"]);
  });
});

test("an amount that nobody knows is never said to be nothing", () => {
  expect(sayDollars(0, 1, undefined)).toBe("cost unknown");
  expect(sayDollars(0, 0, undefined)).toBe("$0.00");
  expect(sayDollars(1_200_000, 1, undefined)).toBe("$1.20 and more");
  expect(sayDollars(1_200_000, 1, 10_000_000)).toBe("$1.20 and more of $10.00");
  expect(sayDollars(1_200_000, 0, 10_000_000)).toBe("$1.20 of $10.00");
});

test("requests are said beside their limit, if there is one", () => {
  expect(sayRequests(3, 300)).toBe("3 of 300 requests");
  expect(sayRequests(1, undefined)).toBe("1 request");
  expect(sayRequests(1_200, undefined)).toBe("1,200 requests");
  expect(sayRequests(0, 100_000)).toBe("0 of 100,000 requests");
});
