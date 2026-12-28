import type {
  ChatGptTrouble,
  ModelsMissing,
  PlanQuestion,
  PlanTrouble,
  Question,
} from "@goober/protocol";
import { describe, expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
vi.stubGlobal("window", { goober: { onStatus() {} } });
vi.stubGlobal("location", { hash: "#/projects/session/s1" });
const { askAboutPlan, isAboutPlan } = await import("./plan-questions.ts");
const { explainCode } = await import("../nav/data/problems.ts");
const { unlistedWords } = await import("../providers/place-words.ts");

const MARGO = { id: "a1", name: "Margo", provider: "claude_plan" };
const NOT_YET = { isBack: false, isRenewed: false, isOnly: false };
/** Beside the buttons there is no room for more, in a window of the usual size. */
const ONE_LINE = 58;
const asked = (code: string, plan?: Partial<PlanQuestion>): Question => ({
  id: 1,
  code,
  reason: null,
  agent_id: MARGO.id,
  reserve_micro_usd: null,
  spent_micro_usd: null,
  limit_micro_usd: null,
  plan: plan
    ? { used: null, limit: null, more: null, resets_at: null, ...plan }
    : null,
});
const ask = (
  code: string,
  plan?: Partial<PlanQuestion>,
  since = NOT_YET,
  held = MARGO,
) => askAboutPlan(asked(code, plan), held, since);

/** Every reason, and where its first button leads. */
const WAYS: Readonly<Record<PlanTrouble, RegExp | undefined>> = {
  plan_off: /Open Models and keys/,
  plan_tool_missing: /get/,
  plan_tool_too_old: /update/,
  plan_tool_not_original: /install/,
  plan_tool_not_safe: /install/,
  // It is asked once more, and that is what the yes is for.
  plan_tool_silent: undefined,
  plan_signed_out: /Sign in/,
  plan_other_sign_in: /Sign in with a plan/,
  plan_usage_credits: undefined,
  plan_pays_by_key: /Sign in with a plan/,
  plan_paid_by_key: /Sign in with a plan/,
  plan_tool_not_clean: /update/,
  plan_tool_not_allowed: /Choose another model/,
  plan_tool_unfit: /update/,
  // No other version helps with that.
  plan_call_unreadable: undefined,
};
const CODES = Object.keys(WAYS) as PlanTrouble[];

describe("an agent on a plan that can't answer", () => {
  test.each(CODES)("%s says what happened and what to do", (code) => {
    expect(isAboutPlan(asked(code, {}))).toBe(true);
    expect(explainCode(code)).not.toMatch(/^That didn't work/);
    const { title, text, yes, link } = ask(code);
    expect(title).not.toMatch(/can't be asked right now/);
    expect(text).toMatch(/^[A-Z].{20,}\.$/);
    // Whoever says yes to a cost reads all of it first.
    if (code !== "plan_usage_credits")
      expect(text.length).toBeLessThanOrEqual(ONE_LINE);
    expect(yes).not.toBe("");
    const label = link && ("maker" in link ? link.maker : link.label);
    if (WAYS[code] === undefined) expect(label).toBeUndefined();
    else expect(label).toMatch(WAYS[code]);
  });

  test("no sentence promises something or has a word of the trade", () => {
    const all = CODES.flatMap((code) => {
      const { title, text } = ask(code);
      return [title, text, explainCode(code)];
    }).join("\n");
    expect(all).not.toMatch(
      /\bfree\b|no extra|provider|OAuth|\bCLI\b|headless|quota|token/i,
    );
  });

  test("each has a sentence of its own", () => {
    const texts = CODES.map(explainCode);
    expect(new Set(texts).size).toBe(CODES.length);
  });

  test("a yes to usage credits says that they cost money, and how far it reaches", () => {
    const HOUR = 3_600_000;
    const { title, text, yes, other } = ask("plan_usage_credits", {
      resets_at: Date.now() + HOUR,
    });
    expect(title).toContain("They cost money");
    expect(text).toMatch(
      /used up until .* A yes is for this session only, until then\. Goober can't see what these replies cost, so no limit in dollars counts them\.$/,
    );
    // It never holds for longer than a day, whatever is known about the plan.
    for (const resets_at of [Date.now() + 70 * HOUR, null, Date.now() - HOUR])
      expect(ask("plan_usage_credits", { resets_at }).text).toContain(
        "A yes is for this session only, for 24 hours at most.",
      );
    expect(yes).toBe("Use credits");
    // Nobody has to say yes to go on.
    expect(other).toMatchObject({ label: "Choose another model" });
    // This one can never look like a plan that is back.
    const late = ask(
      "plan_usage_credits",
      { resets_at: Date.now() - 60_000 },
      { isBack: true, isRenewed: true, isOnly: false },
    );
    expect(late.title).toBe(title);
    expect(late.text).toContain("used up for now");
  });
});

describe("a plan that is used up", () => {
  test("has a time only if one came with it, and two ways on", () => {
    const { title, text, link, yes } = ask("plan_used_up", {});
    expect(title).toBe("Your Claude plan is used up for now.");
    expect(text).toBe("You can wait, or give Margo another model.");
    expect(link).toMatchObject({ label: "Choose another model" });
    expect(yes).toBe("Try again");
    const later = ask("plan_used_up", { resets_at: Date.now() + 60_000 });
    expect(later.title).toMatch(
      /^Your Claude plan is used up until .*\d:\d\d [AP]M\.$/,
    );
    expect(later.text).toBe(text);
  });

  test.each(["plan_used_up", "plan_usage_credits", "plan_tool_not_allowed"])(
    "%s doesn't lead to a list where no model can answer",
    (code) => {
      const only = { ...NOT_YET, isOnly: true };
      const { text, link, other } = ask(code, {}, only);
      expect(link ?? other).toMatchObject({
        label: "Open Models and keys",
        href: expect.stringContaining("settings/keys"),
      });
      expect(text).not.toContain("another model");
    },
  );

  test("says that it has usage again once that time has come", () => {
    const { title, link } = ask(
      "plan_used_up",
      { resets_at: Date.now() - 60_000 },
      { ...NOT_YET, isRenewed: true },
    );
    expect(title).toBe("Your Claude plan has usage again.");
    expect(link).toBeUndefined();
  });
});

describe("what has changed since the question", () => {
  const back = { ...NOT_YET, isBack: true };

  test("a plan that can be used again asks only for one more try", () => {
    const { title, yes, link } = ask("plan_signed_out", undefined, back);
    expect(title).toBe("Margo can answer now.");
    expect(link).toBeUndefined();
    expect(yes).toBe("Try again");
  });

  test("an agent that has another model now needs nothing of the plan", () => {
    const { title, text, link } = ask("plan_used_up", {}, NOT_YET, {
      ...MARGO,
      provider: "openai",
    });
    expect(title).toBe("Margo answers with another model now.");
    expect(text).toContain("OpenAI");
    expect(link).toBeUndefined();
  });

  test("an agent that isn't there any more has no page to open", () => {
    const { title, link } = askAboutPlan(
      asked("plan_used_up", {}),
      undefined,
      NOT_YET,
    );
    expect(title).toBe("Your plan is used up for now.");
    expect(link).toBeUndefined();
  });
});

test("ChatGPT that has nothing left says so in its own way, and no time", () => {
  const held = { ...MARGO, provider: "chatgpt" };
  const { title, text, yes, link } = ask("plan_used_up", {}, NOT_YET, held);
  expect(title).toBe(
    "ChatGPT says that there's no usage left for this right now.",
  );
  expect(text).toBe("You can wait, or give Margo another model.");
  expect(yes).toBe("Try again");
  expect(link).toMatchObject({ label: "Choose another model" });
});

describe("an agent on a ChatGPT plan that can't answer", () => {
  const HELD = { ...MARGO, provider: "chatgpt" };
  const SIGN_IN = /^Margo waits until you sign in and try again\.$/;
  const AGAIN = /^Margo waits until you try again\.$/;
  const OR_ELSE = /^Margo waits until you try again or choose another model\.$/;
  /**
   * Where the first button leads, and what the agent waits for if the inbox can't
   * say it. Null for what only the end of a reply says. A new code fails here first.
   */
  const REASONS: Readonly<
    Record<ChatGptTrouble, readonly [way?: RegExp, waits?: RegExp] | null>
  > = {
    chatgpt_off: [
      /^Open Models and keys$/,
      /^Margo waits until you use that plan again\.$/,
    ],
    chatgpt_signed_out: [/^Continue with ChatGPT$/, SIGN_IN],
    chatgpt_sign_in_again: [/^Continue with ChatGPT$/, SIGN_IN],
    chatgpt_unreachable: [undefined, AGAIN],
    chatgpt_keychain: [undefined, AGAIN],
    chatgpt_setting_unread: [undefined, AGAIN],
    chatgpt_usage_unknown: [undefined, AGAIN],
    chatgpt_not_eligible: [/^Choose another model$/, OR_ELSE],
    chatgpt_not_allowed: [/^Choose another model$/, OR_ELSE],
    chatgpt_unsupported: [/^Choose another model$/, OR_ELSE],
    chatgpt_unavailable: [/^Choose another model$/, OR_ELSE],
    chatgpt_failed: null,
    chatgpt_incomplete: null,
  };
  const ALL = Object.keys(REASONS) as ChatGptTrouble[];
  const HOLDING = ALL.filter((code) => REASONS[code] !== null);
  /** Why there is no list of its models. */
  const MISSING: Readonly<Record<ModelsMissing, "again" | "limits" | "row">> = {
    chatgpt_not_asked: "again",
    plan_limits_not_set: "limits",
    chatgpt_off: "row",
    chatgpt_signed_out: "row",
    chatgpt_sign_in_again: "row",
    chatgpt_unreachable: "again",
    chatgpt_keychain: "again",
    chatgpt_setting_unread: "again",
    chatgpt_not_eligible: "row",
    chatgpt_not_allowed: "row",
    chatgpt_unavailable: "again",
    chatgpt_failed: "again",
  };
  const LISTS = Object.keys(MISSING) as ModelsMissing[];

  test.each(ALL)("each_code_has_words: %s at the end of a reply", (code) => {
    expect(explainCode(code)).toMatch(/^[A-Z].*\.$/);
    expect(explainCode(code)).not.toMatch(/^That didn't work/);
  });

  test.each(HOLDING)("each_code_has_words: %s as a question", (code) => {
    const [way, waits] = REASONS[code] ?? [];
    expect(isAboutPlan(asked(code))).toBe(true);
    const said = ask(code, undefined, NOT_YET, HELD);
    expect(said.title).toMatch(/^[A-Z].*\.$/);
    expect(said.title).not.toMatch(/can't be asked right now/);
    expect(said.text).toMatch(/^[A-Z].{20,}\.$/);
    expect(said.text.length).toBeLessThanOrEqual(ONE_LINE);
    expect(said.yes).toBe("Try again");
    const label = said.link && "label" in said.link && said.link.label;
    if (way) expect(label).toMatch(way);
    else expect(said.link).toBeUndefined();
    if (waits) expect(said.waits).toMatch(waits);
    else expect(said.waits).toBeUndefined();
  });

  test.each(HOLDING)("%s names no other model where there is none", (code) => {
    const only = { ...NOT_YET, isOnly: true };
    const { text, link, waits } = ask(code, undefined, only, HELD);
    expect(text).not.toMatch(/another model/);
    expect(waits ?? "").not.toMatch(/another model/);
    expect(JSON.stringify(link ?? "")).not.toMatch(/another model/);
  });

  test("each has a sentence of its own", () => {
    expect(new Set(ALL.map(explainCode)).size).toBe(ALL.length);
    const lists = LISTS.map((code) => unlistedWords(code).text);
    expect(new Set(lists).size).toBe(LISTS.length);
  });

  test.each(LISTS)("empty_list_says_why: %s", (code) => {
    expect(unlistedWords(code).text).toMatch(/^[A-Z].*list.*\.$/);
    expect(unlistedWords(code).next).toBe(MISSING[code]);
  });

  test("no_name_no_promise: no tool, no word of the trade and no promise", () => {
    const both = [NOT_YET, { ...NOT_YET, isOnly: true }];
    const questions = HOLDING.flatMap((code) =>
      both.flatMap((since) => {
        const it = ask(code, undefined, since, HELD);
        return [it.title, it.text, it.waits ?? ""];
      }),
    );
    const all = [
      ...questions,
      ...ALL.map(explainCode),
      ...LISTS.map((code) => unlistedWords(code).text),
    ].join("\n");
    expect(all).not.toMatch(/Codex|Claude/);
    expect(all).not.toMatch(
      /\bfree\b|no extra|provider|OAuth|\bCLI\b|headless|quota|token|chatgpt_/,
    );
    // It says of OpenAI only what it did not do.
    expect(all).not.toMatch(/OpenAI (allows|lets|supports|permits)/);
  });
});

test("the inbox says that it waits for a yes, and not for something to come", () => {
  expect(ask("plan_usage_credits", {}).waits).toBe(
    "Margo waits for your answer about usage credits.",
  );
  // There the engine's own sentence is right.
  expect(ask("plan_used_up", {}).waits).toBeUndefined();
  expect(ask("plan_tool_missing").waits).toBeUndefined();
  expect(ask("plan_tool_silent").waits).toBe(
    "Margo waits until you try again.",
  );
});

test("a plan with ChatGPT leads to its own row", () => {
  const held = { ...MARGO, provider: "chatgpt" };
  const { link } = ask("chatgpt_signed_out", undefined, NOT_YET, held);
  expect(link).toMatchObject({
    label: "Continue with ChatGPT",
    href: expect.stringContaining("chatgpt"),
  });
  expect(isAboutPlan(asked("no_key"))).toBe(false);
  expect(isAboutPlan(asked("keychain_denied"))).toBe(false);
});
