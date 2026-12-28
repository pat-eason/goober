import type { ClaudePlanState } from "@goober/protocol";
import { beforeEach, describe, expect, test, vi } from "vitest";

// Nothing here asks the engine. What it is asked through is there all the same.
const heard = vi.hoisted(() => ({
  tell: (_: { push: string; kind?: string; entity_id?: string }) => {},
}));
vi.mock("../nav/data/workspace.ts", () => ({
  listen: (listener: typeof heard.tell) => {
    heard.tell = listener;
  },
}));
vi.stubGlobal("window", { goober: { onStatus() {} } });
const { agree, agreedUntil, askedAgain, LONGEST_YES, planUse } = await import(
  "./plan-use.ts"
);

const NOW = 1_800_000_000_000;
const HOUR = 3_600_000;
const LATER = NOW + 3 * HOUR;

/** A reply on that plan which began so long ago, and how it ended. */
const reply = (
  ago: number,
  basis: string | null,
  code?: string,
  retry_at: number | null = null,
) => ({
  created_at: NOW - ago,
  cost: basis === null ? null : { micro_usd: null, basis },
  end: code === undefined ? null : { code, status: null, retry_at },
});
const found = (resets_at: number | null | "not") =>
  ({
    used_up: resets_at === "not" ? null : { resets_at, credits: "asks" },
  }) as ClaudePlanState;
const question = (code: string, resets_at: number | null) => ({
  code,
  plan: { used: null, limit: null, more: null, resets_at },
});
const use = (known: Parameters<typeof planUse>[1]) =>
  planUse("claude_plan", known, NOW);

const PLAN = { by: "plan", isDoubtful: false };
const usedUp = (until: number | null, isDoubtful = true) => ({
  by: "nobody",
  until,
  isDoubtful,
});

describe("what pays for the next reply on a Claude plan", () => {
  test("the plan, as long as nothing says otherwise, and nobody is asked", () => {
    expect(use({})).toEqual(PLAN);
    expect(use({ last: reply(HOUR, "plan") })).toEqual(PLAN);
    expect(use({ found: found("not"), at: NOW })).toEqual(PLAN);
    // Any other question is not about what is left.
    expect(
      use({ question: question("plan_ask_to_continue", null) }),
    ).toMatchObject({ by: "plan" });
  });

  test("nobody, while the engine asks because of it", () => {
    for (const code of ["plan_used_up", "plan_usage_credits"])
      expect(use({ question: question(code, LATER) })).toEqual(
        usedUp(LATER, false),
      );
    // It asks once more after a yes, so that one is over.
    expect(
      use({ question: question("plan_usage_credits", null), yes: LATER }),
    ).toEqual(usedUp(null, false));
  });

  test("usage credits after a yes there, until it ends", () => {
    const known = { found: found(LATER), at: NOW };
    expect(use({ ...known, yes: LATER })).toMatchObject({ by: "credits" });
    expect(use({ ...known, yes: NOW - 1 })).toEqual(usedUp(LATER));
  });

  test("a reply that was refused says until when, before the plan is asked", () => {
    const last = reply(HOUR, null, "plan_used_up", LATER);
    expect(use({ last })).toEqual(usedUp(LATER));
    // What was found before that knows nothing of it.
    expect(use({ last, found: found("not"), at: NOW - 2 * HOUR })).toEqual(
      usedUp(LATER),
    );
    expect(use({ last, found: found("not"), at: NOW })).toMatchObject({
      by: "plan",
    });
    expect(
      use({ last: reply(HOUR, null, "plan_used_up", NOW - 1) }),
    ).toMatchObject({ by: "plan" });
  });

  test("a reply that something else may have paid for is a reason to ask", () => {
    const last = reply(HOUR, "unknown");
    expect(use({ last })).toEqual({ by: "plan", isDoubtful: true });
    expect(use({ last, found: found(LATER), at: NOW })).toEqual(usedUp(LATER));
  });

  test("it has usage again when its time comes, or when it has paid since", () => {
    expect(use({ found: found(NOW - 1), at: NOW - HOUR })).toEqual(PLAN);
    const old = { found: found(null), at: NOW - 2 * HOUR };
    expect(use(old)).toEqual(usedUp(null));
    expect(use({ ...old, last: reply(HOUR, "plan") })).toMatchObject({
      by: "plan",
    });
    expect(use({ ...old, last: reply(3 * HOUR, "plan") })).toEqual(
      usedUp(null),
    );
  });
});

test("ChatGPT says no time, so only an open question says that nothing is left", () => {
  const chatgpt = (known: Parameters<typeof planUse>[1]) =>
    planUse("chatgpt", known, NOW);
  expect(chatgpt({ question: question("plan_used_up", null) })).toEqual(
    usedUp(null, false),
  );
  expect(chatgpt({ last: reply(HOUR, null, "plan_used_up") })).toEqual(PLAN);
  // What is known of the other plan says nothing about this one.
  expect(chatgpt({ found: found(LATER), at: NOW, yes: LATER })).toEqual(PLAN);
});

describe("a yes to usage credits", () => {
  beforeEach(() => heard.tell({ push: "subscribed" }));

  test("is for one session, until the plan has usage again and a day at most", () => {
    agree("s1", LATER, NOW);
    expect(agreedUntil("s1")).toBe(LATER);
    expect(agreedUntil("s2")).toBeUndefined();
    for (const resetsAt of [null, NOW - 1, NOW + 70 * HOUR]) {
      agree("s2", resetsAt, NOW);
      expect(agreedUntil("s2")).toBe(NOW + LONGEST_YES);
    }
  });

  test("is over when the engine asks there again, or may have ended", () => {
    agree("s1", LATER, NOW);
    agree("s2", LATER, NOW);
    askedAgain("s1");
    expect(agreedUntil("s1")).toBeUndefined();
    expect(agreedUntil("s2")).toBe(LATER);
    heard.tell({ push: "event" });
    expect(agreedUntil("s2")).toBe(LATER);
    heard.tell({ push: "subscribed" });
    expect(agreedUntil("s2")).toBeUndefined();
  });

  test("is over when everything in its session is deleted", () => {
    agree("s1", LATER, NOW);
    agree("s2", LATER, NOW);
    // One message is not all of it.
    heard.tell({ push: "event", kind: "message.purged", entity_id: "s1" });
    expect(agreedUntil("s1")).toBe(LATER);
    heard.tell({ push: "event", kind: "session.purged", entity_id: "s1" });
    expect(agreedUntil("s1")).toBeUndefined();
    expect(agreedUntil("s2")).toBe(LATER);
  });
});
