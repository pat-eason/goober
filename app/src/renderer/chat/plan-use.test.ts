import type { ClaudePlanUsedUp, UsageCredits } from "@goober/protocol";
import { describe, expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.mock("../nav/data/workspace.ts", () => ({ listen() {} }));
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { planUse } = await import("./plan-use.ts");

const NOW = 1_800_000_000_000;
const LATER = NOW + 3 * 3_600_000;

const told = (
  credits: UsageCredits,
  resets_at: number | null = LATER,
): ClaudePlanUsedUp => ({
  used_up: { resets_at, credits },
  yes_until: credits === "allowed" ? LATER : null,
});
const FINE: ClaudePlanUsedUp = { used_up: null, yes_until: null };
const question = (code: string, resets_at: number | null) => ({
  code,
  plan: { used: null, limit: null, more: null, resets_at },
});
const PLAN = { by: "plan" };
const usedUp = (until: number | null) => ({ by: "nobody", until });

describe("what pays for the next reply on a Claude plan", () => {
  const use = (
    known: ClaudePlanUsedUp | undefined,
    held?: ReturnType<typeof question>,
  ) => planUse("claude_plan", held, known, NOW);

  test("is what the engine says, and nothing before it has", () => {
    expect(use(undefined)).toBeUndefined();
    expect(use(FINE)).toEqual(PLAN);
    expect(use(told("allowed"))).toEqual({ by: "credits" });
    for (const credits of ["no", "asks"] as const) {
      expect(use(told(credits))).toEqual(usedUp(LATER));
      expect(use(told(credits, null))).toEqual(usedUp(null));
    }
  });

  test("nobody, while the engine asks because of it", () => {
    for (const code of ["plan_used_up", "plan_usage_credits"])
      for (const known of [undefined, FINE, told("allowed")])
        expect(use(known, question(code, LATER))).toEqual(usedUp(LATER));
    // The time has come, and the question is still there.
    expect(use(FINE, question("plan_used_up", NOW))).toEqual(PLAN);
    // Any other question is not about what is left.
    expect(use(FINE, question("plan_ask_to_continue", null))).toEqual(PLAN);
  });
});

test("ChatGPT says no time, so only an open question says that nothing is left", () => {
  const use = (held?: ReturnType<typeof question>) =>
    planUse("chatgpt", held, undefined, NOW);
  expect(use(question("plan_used_up", null))).toEqual(usedUp(null));
  expect(use()).toEqual(PLAN);
  // What is known of the other plan says nothing about this one.
  expect(planUse("chatgpt", undefined, told("asks"), NOW)).toEqual(PLAN);
});
