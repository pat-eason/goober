import type { ContextReading } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  fullness,
  glance,
  levelOf,
  PARTS,
  shareOf,
  source,
  spoken,
  total,
} from "./words.ts";

const THREE = new Date(2026, 4, 7, 15, 2).getTime();
const TWO = new Date(2026, 4, 7, 14, 0).getTime();
const NOW = new Date(2026, 4, 7, 18, 0).getTime();
const TOMORROW = new Date(2026, 4, 8, 9, 0).getTime();

const reading = (change: Partial<ContextReading> = {}): ContextReading => {
  const { window = 200_000, tokens = 124_000 } = change;
  return {
    agent_id: "margo",
    provider: "anthropic",
    model: "claude-opus-5-5",
    window,
    tokens,
    basis: "counted",
    count: { tokens, at: THREE },
    last_reply: { at: THREE, counted: true },
    nearly_full: window !== null && tokens * 100 >= window * 80,
    parts: {
      instructions: 0,
      profile: 0,
      conversation: tokens,
      threads: 0,
      plan: 0,
    },
    ...change,
  };
};

test("a share is never rounded up to a line that it hasn't crossed", () => {
  const share = (tokens: number) => shareOf({ tokens, window: 200_000 });
  expect(share(124_000)).toBe(62);
  expect(share(159_999)).toBe(79);
  expect(share(160_000)).toBe(80);
  expect(share(200_000)).toBe(100);
  expect(share(900_000)).toBe(100);
  // Not 28, which a division would make of it before it is rounded.
  expect(shareOf({ tokens: 29, window: 100 })).toBe(29);
  expect(shareOf({ tokens: 10, window: null })).toBeUndefined();
});

test("the color and the number change at the same moment", () => {
  for (const tokens of [1, 159_999, 160_000, 200_000]) {
    const it = reading({ tokens });
    expect(levelOf(it)).toBe((shareOf(it) ?? 0) >= 80 ? "nearly" : "calm");
  }
  // From here on the engine sends nothing to this agent.
  expect(levelOf(reading({ tokens: 200_001 }))).toBe("over");
  expect(levelOf(reading({ window: null, tokens: 9e9 }))).toBe("calm");
});

test("it fits beside a name", () => {
  expect(glance(reading())).toBe("62%");
  expect(glance(reading({ tokens: 12 }))).toBe("<1%");
  expect(glance(reading({ window: null, tokens: 812 }))).toBe("812 tokens");
  expect(glance(reading({ window: null, tokens: 135_420 }))).toBe(
    "135K tokens",
  );
});

test("a screen reader hears all of it", () => {
  const says = (change: Partial<ContextReading>) =>
    glance(reading(change)) + spoken(reading(change));
  expect(says({})).toBe("62% of what it can read. Show details");
  expect(says({ tokens: 172_000 })).toBe(
    "86% of what it can read, nearly full. Show details",
  );
  expect(says({ tokens: 230_000 })).toBe(
    "100% of what it can read, too full. Show details",
  );
  expect(says({ window: null, tokens: 135_420 })).toBe(
    "135K tokens to read. Show details",
  );
});

test("the details say it in words", () => {
  const says = (change: Partial<ContextReading>) => fullness(reading(change));
  expect(says({})).toBe("62% of what it can read");
  expect(says({ tokens: 3 })).toBe("less than 1% of what it can read");
  expect(says({ tokens: 230_000 })).toBe("more to read than it can");
  expect(says({ window: null, tokens: 135_420 })).toBe(
    "135,420 tokens to read",
  );
});

test("an estimate says so wherever there are tokens", () => {
  expect(total(reading())).toEqual({
    label: "In all, counted",
    value: "124,000 of 200,000",
  });
  const estimate = { window: null, basis: "estimate", tokens: 812 } as const;
  expect(total(reading(estimate))).toEqual({
    label: "In all, estimated",
    value: "812",
  });
  expect(fullness(reading(estimate))).toBe("about 810 tokens to read");
});

test("each source is told apart", () => {
  const says = (change: Partial<ContextReading>, now = NOW) =>
    source("Margo", reading(change), now).replaceAll("\u202f", " ");
  const estimate = { basis: "estimate" } as const;
  expect(says({})).toBe(
    "Anthropic counted this for Margo's last reply, at 3:02 PM. How it splits up is Goober's estimate.",
  );
  expect(says({}, TOMORROW)).toContain("last reply, on May 7, 2026, 3:02 PM.");
  expect(says({ ...estimate, count: null, last_reply: null })).toBe(
    "This is Goober's estimate, because Margo hasn't replied here yet.",
  );
  expect(says(estimate)).toBe(
    "This is Goober's estimate. It starts from what Anthropic counted for Margo's last reply, at 3:02 PM, and adds what is new since.",
  );
  const silent = { last_reply: { at: THREE, counted: false } };
  expect(says({ ...estimate, ...silent, count: { tokens: 1, at: TWO } })).toBe(
    "This is Goober's estimate. It starts from what Anthropic counted for a reply, at 2:00 PM, and adds what is new since.",
  );
  expect(says({ ...estimate, ...silent, count: null })).toBe(
    "This is Goober's estimate. No count was reported for Margo's last reply.",
  );
  expect(says({ ...estimate, count: null })).toBe(
    "This is Goober's estimate, because Margo or what it reads has changed since its last reply. Anthropic counts it again with the next one.",
  );
  // A plan counts nothing. Who made the model does.
  expect(says({ provider: "claude_plan" })).toMatch(/^Anthropic counted this/);
  expect(says({ provider: "chatgpt" })).toMatch(/^OpenAI counted this/);
  // Nobody but the provider is said to have counted.
  for (const count of [null, { tokens: 1, at: THREE }])
    expect(says({ ...estimate, count })).toMatch(/^This is Goober's estimate/);
});

test("every part has a row", () => {
  expect(PARTS.map(({ part }) => part).sort()).toEqual(
    Object.keys(reading().parts).sort(),
  );
});
