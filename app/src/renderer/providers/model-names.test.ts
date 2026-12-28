import type { ListedModel } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  daysSince,
  firstModels,
  type KnownModels,
  meantModel,
  modelName,
  newestDay,
  showDay,
} from "./model-names.ts";

const model = (id: string, name: string, usual = false): ListedModel => ({
  id,
  name,
  usual,
  as_of: "2026-12-15",
  rates: {
    input: 1,
    output: 1,
    cached: null,
  } as unknown as ListedModel["rates"],
});

const known = {
  anthropic: [
    model("claude-opus-5-5", "Claude Opus 5.5"),
    model("claude-opus-5", "Claude Opus 5"),
    model("claude-sonnet-5-5", "Claude Sonnet 5.5", true),
    model("claude-haiku-5-5", "Claude Haiku 5.5"),
  ],
  openai: [
    model("gpt-6.2-astra", "GPT-6.2 Astra"),
    model("gpt-6.2-sol", "GPT-6.2 Sol", true),
    model("gpt-6-sol", "GPT-6 Sol"),
  ],
  fireworks: [
    model("accounts/fireworks/models/glm-5p3", "GLM 5.3", true),
    model("accounts/fireworks/models/glm-5p3-flash", "GLM 5.3 Flash"),
  ],
} satisfies KnownModels;
const COMPANIES = ["anthropic", "openai", "fireworks"] as const;
const meant = (typed: string) => meantModel(typed, known, COMPANIES)?.model.id;

test("what a model is called leads to its id", () => {
  for (const [typed, id] of [
    ["Claude Opus", "claude-opus-5-5"],
    ["claude opus 5.5", "claude-opus-5-5"],
    ["  opus  ", "claude-opus-5-5"],
    ["Claude Opus 5", "claude-opus-5"],
    ["claude", "claude-sonnet-5-5"],
    ["gpt 6.2", "gpt-6.2-sol"],
    ["GPT-6.2 astra", "gpt-6.2-astra"],
    ["glm", "accounts/fireworks/models/glm-5p3"],
    ["glm flash", "accounts/fireworks/models/glm-5p3-flash"],
  ] as const)
    expect(meant(typed), typed).toBe(id);
});

test("nothing is guessed at where nothing fits", () => {
  for (const typed of [
    "",
    "  ",
    "op",
    "...",
    "gemini",
    "opus claude",
    "claude opus 9",
    "claude-opus-5-5-20261001",
    "accounts/me/models/mine",
    "sk-looks-like-a-key",
  ])
    expect(meant(typed), typed).toBeUndefined();
  // An id is what is asked for, so there is nothing to say about one.
  expect(meant("claude-opus-5-5")).toBeUndefined();
  expect(meant(" claude-opus-5 ")).toBeUndefined();
});

test("a name leads to the first place that has it, and to none that isn't used", () => {
  const all = { ...known, claude_plan: [model("opus", "Newest Claude Opus")] };
  const from = (...sources: Parameters<typeof meantModel>[2]) => {
    const found = meantModel("Claude Opus", all, sources);
    return found && [found.provider, found.model.id];
  };
  expect(from(...COMPANIES)).toEqual(["anthropic", "claude-opus-5-5"]);
  expect(from("claude_plan", ...COMPANIES)).toEqual(["claude_plan", "opus"]);
  expect(from("anthropic", "claude_plan")).toEqual([
    "anthropic",
    "claude-opus-5-5",
  ]);
  expect(from("openai")).toBeUndefined();
  // What is an id only in a plan that isn't used is a name.
  expect(meantModel("opus", all, COMPANIES)?.model.id).toBe("claude-opus-5-5");
  expect(meantModel("opus", all, ["claude_plan"])).toBeUndefined();
});

test("a model that Goober doesn't know is called by its id", () => {
  expect(modelName(known, "openai", "gpt-6.2-sol")).toBe("GPT-6.2 Sol");
  expect(modelName(known, "anthropic", "gpt-6.2-sol")).toBe("gpt-6.2-sol");
  expect(modelName(known, "litellm", "gpt-6.2-sol")).toBe("gpt-6.2-sol");
  expect(modelName(undefined, "openai", "gpt-6.2-sol")).toBe("gpt-6.2-sol");
});

test("a plan has names of its own, and those of its company", () => {
  const all = { ...known, claude_plan: [model("opus", "Claude Opus")] };
  expect(modelName(all, "claude_plan", "opus")).toBe("Claude Opus");
  expect(modelName(all, "claude_plan", "claude-opus-5")).toBe("Claude Opus 5");
  expect(modelName(all, "claude_plan", "gpt-6-sol")).toBe("gpt-6-sol");
  expect(modelName(all, "anthropic", "opus")).toBe("opus");
  expect(modelName(all, "chatgpt", "gpt-6-sol")).toBe("GPT-6 Sol");
});

test("the usual one comes first, and then one of each line", () => {
  const names = (company: keyof typeof known) =>
    firstModels(known[company]).map(({ name }) => name);
  expect(names("anthropic")).toEqual([
    "Claude Sonnet 5.5",
    "Claude Opus 5.5",
    "Claude Haiku 5.5",
  ]);
  expect(names("openai")).toEqual(["GPT-6.2 Sol", "GPT-6.2 Astra"]);
  const many = "abcdefgh".split("").map((each) => model(each, each));
  expect(firstModels(many)).toHaveLength(4);
});

test("the age of the list is counted in days where the user is", () => {
  expect(newestDay(known.openai)).toBe("2026-12-15");
  expect(newestDay([])).toBeUndefined();
  expect(showDay("2026-12-15", new Date(2026, 11, 20))).toBe("December 15");
  expect(showDay("2026-12-15", new Date(2027, 0, 2))).toBe("December 15, 2026");
  const since = (...now: [number, number, number, number]) =>
    daysSince("2026-12-15", new Date(...now));
  expect(since(2026, 11, 15, 0)).toBe(0);
  expect(since(2026, 11, 15, 23)).toBe(0);
  expect(since(2027, 1, 13, 1)).toBe(60);
  expect(since(2027, 1, 14, 23)).toBe(61);
  expect(since(2020, 0, 1, 12)).toBe(0);
});
