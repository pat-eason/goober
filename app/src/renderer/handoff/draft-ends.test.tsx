import type { Cost, WhyUnfinished } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { End } from "./data/draft.ts";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
vi.stubGlobal("location", { hash: "#/projects/session/s/plan" });
const { codeOf, wayFrom, whyWithout } = await import("./draft-ends.ts");
const { costOf, takenOff } = await import("./words.ts");
const { explainCode } = await import("../nav/data/problems.ts");

const cost = (basis: Cost["basis"], micro_usd: number | null): Cost => ({
  basis,
  micro_usd,
});
const ended = (
  why: WhyUnfinished,
  problem: string | null = null,
  costs: Cost | null = null,
): End => ({ is: "unfinished", agent: "a", why, problem, cost: costs });
const refused = (code: string): End => ({
  is: "refused",
  agent: "a",
  provider: "openai",
  code,
});
const way = (end: End, provider = "openai") => {
  const out = wayFrom(end, codeOf(end), provider, "s", undefined);
  return out && "label" in out ? out.label : out;
};

test("what it cost is a sentence, and never more than is known", () => {
  expect(costOf(null)).toBe("It cost nothing.");
  expect(costOf(cost("measured", 20_000))).toBe("It cost $0.02.");
  expect(costOf(cost("estimated", 20_000))).toBe("It cost $0.02 at most.");
  expect(costOf(cost("plan", null))).toBe("Your plan paid for it.");
  expect(costOf(cost("plan_or_credits", null))).toBe(
    "Your plan or your usage credits paid for it.",
  );
  expect(costOf(cost("unknown", null))).toBe("Goober can't see what it cost.");
});

test("what was taken off is said, and what becomes of it only when it is so", () => {
  expect(takenOff("tasks", "Margo", true)).toBe(
    "Margo also wrote a list of tasks. It isn't in this text, because your tasks go along by themselves.",
  );
  expect(takenOff("tasks", "Margo", false)).toBe(
    "Margo also wrote a list of tasks. It isn't in this text.",
  );
  expect(takenOff("question", "Margo", true)).toContain("asked you something");
});

test("every end says why and what it cost", () => {
  const all: WhyUnfinished[] = [
    "stopped",
    "too_long",
    "declined",
    "empty",
    "only_tasks",
    "only_question",
    "failed",
  ];
  const said = all.map((why) =>
    whyWithout(ended(why, null, cost("estimated", 20_000)), "Margo"),
  );
  expect(new Set(said).size).toBe(all.length);
  for (const words of said) {
    expect(words).toMatch(/^Margo .*It cost \$0\.02 at most\.$/);
    expect(words).not.toMatch(/_|undefined/);
  }
  // With what the provider did, in the words for it.
  expect(whyWithout(ended("failed", "overloaded"), "Margo")).toMatch(
    /^Margo couldn't write it\. .+ It cost nothing\.$/,
  );
  for (const is of ["closed", "lost"] as const)
    expect(whyWithout({ is, agent: "a" }, "Margo")).toMatch(/toward today\.$/);
});

test("the way on is where the user can do something about it", () => {
  expect(way(ended("stopped"))).toBeUndefined();
  expect(way(ended("too_long"))).toBe("Open the conversation");
  expect(way(ended("only_question"))).toBe("Open the conversation");
  expect(way(ended("failed", "auth"))).toBe("Models and keys");
  expect(way(ended("failed", "auth"), "litellm")).toBe("Open LiteLLM");
  expect(way(ended("failed", "overloaded"))).toBeUndefined();
  expect(way(refused("daily_stop"))).toBe("Open limits");
  expect(way(refused("plan_daily_stop"))).toBe("Open limits");
  expect(way(refused("limits_not_set"))).toBe("Choose limits");
  expect(way(refused("no_key"))).toBe("Add a key");
  expect(way(refused("price_unknown"))).toBe("Enter the price");
  expect(way(refused("context_full"))).toBe("Choose another model");
  expect(way(refused("plan_usage_credits"))).toBe("Open the conversation");
  // The new offer is beside it.
  expect(way(refused("price_changed"))).toBeUndefined();
});

test("a refusal is said in the words for it, with who and what else there is", () => {
  // That every code has words is in the tests of problems.ts.
  expect(whyWithout(refused("draft_running"), "Margo")).toBe(
    explainCode("draft_running"),
  );
  expect(whyWithout(refused("plan_usage_credits"), "Margo")).toMatch(
    /Send Margo a message in this session .* or write it yourself\.$/,
  );
});
