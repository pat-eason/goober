import { expect, test, vi } from "vitest";
import type { KnownModels } from "./model-names.ts";
import type { Facts } from "./places.ts";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { planInstead } = await import("./plan-instead.tsx");

const NOTHING: Facts = {
  claude_plan: { is: "away", why: "signed_out", chosen: true },
  chatgpt: { is: "away", why: "signed_out", chosen: false },
  keys: { is: "away", why: "no_key", chosen: false },
  litellm: { is: "away", why: "no_address", chosen: false },
};
const ON_MAX = {
  is: "ready",
  plan: "max",
  used_up: null,
  chosen: false,
} as const;
const CLAUDE: Partial<Facts> = { claude_plan: ON_MAX };
const CHATGPT: Partial<Facts> = {
  chatgpt: { is: "ready", account: null, chosen: true },
};
const known = {
  chatgpt: [{ id: "sol" }],
  claude_plan: [{ id: "opus" }],
} as unknown as KnownModels;

const instead = (provider: string, model: string, facts: Partial<Facts>) =>
  planInstead({ provider, model }, { ...NOTHING, ...facts }, known);

test("a plan is offered for the models of its own company", () => {
  expect(instead("anthropic", "opus-5", CLAUDE)).toBe("claude_plan");
  expect(instead("openai", "sol", CHATGPT)).toBe("chatgpt");
  for (const provider of ["openai", "fireworks", "litellm"])
    expect(instead(provider, "any", CLAUDE)).toBeUndefined();
});

test("only one that can answer right away", () => {
  // Chosen, and signed out.
  expect(instead("anthropic", "opus-5", {})).toBeUndefined();
  const looking = (chosen: boolean) =>
    instead("anthropic", "opus-5", { claude_plan: { is: "looking", chosen } });
  expect(looking(false)).toBeUndefined();
  // It was there when the user chose it.
  expect(looking(true)).toBe("claude_plan");
  const usedUp = (resets_at: number | null) =>
    instead("anthropic", "opus-5", {
      claude_plan: { ...ON_MAX, used_up: { resets_at, credits: "no" } },
    });
  expect(usedUp(null)).toBeUndefined();
  expect(usedUp(Date.now() + 60_000)).toBeUndefined();
  // That is over, and nobody has asked since.
  expect(usedUp(Date.now() - 60_000)).toBe("claude_plan");
});

test("only with the same model, because nothing else is to change", () => {
  // This one takes any model of its company by the full id.
  expect(instead("anthropic", "not-listed", CLAUDE)).toBe("claude_plan");
  expect(instead("openai", "not-listed", CHATGPT)).toBeUndefined();
});
