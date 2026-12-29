import type {
  PrCheck,
  PrChecks,
  PrCounts,
  PrRead,
  PullRequest,
} from "@goober/protocol";
import { expect, test } from "vitest";
import { agoWords, atWords } from "../../home/when.ts";
import {
  durationOf,
  hasTime,
  inOrder,
  isFresh,
  linesOf,
  notNow,
  outcomeOf,
  resultOf,
  shortened,
  shortWords,
  updated,
  updatedAt,
} from "./words.ts";

const SECOND = 1_000;
const MINUTE = 60 * SECOND;
/** At noon, so that a few hours are the same day everywhere. */
const NOW = new Date(2026, 11, 22, 12, 0).getTime();

const counts = (some: Partial<PrCounts>): PrCounts => ({
  fail: 0,
  unknown: 0,
  pending: 0,
  cancel: 0,
  pass: 0,
  skipping: 0,
  ...some,
});

function read(
  some: Partial<PrCounts> | null,
  pull_request: Partial<PullRequest> | null = {},
  freshness: Partial<PrRead["freshness"]> = {},
): PrRead {
  const checks = some && {
    list: [],
    more: null,
    counts: counts(some),
    read_at: NOW,
  };
  return {
    summary: "The engine's sentence",
    pull_request: pull_request && {
      state: "open",
      mergeable: "yes",
      merge_state: "clean",
      review: "none",
      holds: [],
      ...pull_request,
    },
    checks,
    checks_problem: null,
    freshness: {
      is_current: true,
      commit: "same",
      note: null,
      read_at: NOW,
      is_old: false,
      is_from_before: false,
      ...freshness,
    },
  } as PrRead;
}

test("the button says the worst that is known, in this order", () => {
  const all = { fail: 2, unknown: 1, pending: 4, cancel: 1, pass: 3 };
  const held = { mergeable: "no", review: "changes_requested" } as const;
  const words = [
    shortWords(read({ ...all, skipping: 1 }, held)),
    shortWords(read({ ...all, fail: 0 }, held)),
    shortWords(read({ pending: 4, cancel: 1, pass: 4 }, held)),
    shortWords(read({ cancel: 1, pass: 3 }, held)),
    shortWords(read({ pass: 3 }, held)),
    shortWords(read({ pass: 3 }, { review: "changes_requested" })),
    shortWords(read({ pass: 3 }, { review: "approved" })),
    shortWords(read({ skipping: 2 })),
    shortWords(read({})),
  ];
  expect(words).toEqual([
    "2 failed",
    "Unknown",
    "5 of 9 done",
    "1 canceled",
    "Has conflicts",
    "Changes requested",
    "Passed",
    "Skipped",
    "No checks",
  ]);
});

test("conflicts are known from either of the two that GitHub says", () => {
  const states = { mergeable: "unknown", merge_state: "conflicts" } as const;
  expect(outcomeOf(read({ pass: 1 }, states))).toBe("conflicts");
});

test("checks that nobody could read are unknown, and never passed", () => {
  expect(shortWords(read(null))).toBe("Unknown");
  expect(outcomeOf(read(null, { mergeable: "no" }))).toBe("unknown");
  expect(outcomeOf(read({ pass: 9, unknown: 1 }))).toBe("unknown");
});

test("one that is over says that, whatever became of its checks", () => {
  expect(shortWords(read({ fail: 1 }, { state: "merged" }))).toBe("Merged");
  expect(shortWords(read(null, { state: "closed" }))).toBe("Closed");
  expect(shortWords(read({ pass: 1 }, { state: "unknown" }))).toBe("Unknown");
});

test("each line has its own mark, and the first one says what the button says", () => {
  const drawn = (it: PrRead) => {
    const lines = linesOf(it);
    expect(outcomeOf(it)).toBe(lines[0].mark);
    return lines.map(({ mark, words }) => `${mark}: ${words}`);
  };
  const both = {
    mergeable: "no",
    review: "changes_requested",
    holds: ["Draft", "Has conflicts", "Changes requested"],
  } as const;
  const some = { ...both, holds: [...both.holds] };
  const checks = "The engine's sentence";
  expect(drawn(read({ pass: 9 }, some))).toEqual([
    "conflicts: Has conflicts",
    "changes: Changes requested",
    `passed: ${checks}`,
    "other: Draft",
  ]);
  for (const [counts, mark] of [
    [{ fail: 1 }, "failed"],
    [{ pending: 1 }, "running"],
    [null, "unknown"],
  ] as const)
    expect(drawn(read(counts, some))).toEqual([
      `${mark}: ${checks}`,
      "conflicts: Has conflicts",
      "changes: Changes requested",
      "other: Draft",
    ]);
  const fine = { review: "approved", holds: ["Approved"] } as const;
  expect(drawn(read({ pass: 9 }, { ...fine, holds: ["Approved"] }))).toEqual([
    `passed: ${checks}`,
    "approved: Approved",
  ]);
  expect(drawn(read({ pass: 9 }, { state: "merged" }))).toEqual([
    `merged: ${checks}`,
  ]);
  expect(drawn(read(null, null))).toEqual(["none: No pull request yet"]);
});

test("nothing here calls a pull request ready", () => {
  for (const [review, merge_state] of [
    ["approved", "clean"],
    ["none", "hooks"],
  ] as const)
    expect(shortWords(read({ pass: 9 }, { review, merge_state }))).not.toMatch(
      /ready|merge/i,
    );
});

// How old it is ---------------------------------------------------------------------

test("only what the engine calls current is fresh, and only for ten minutes", () => {
  expect(isFresh(read({ pass: 1 }), NOW)).toBe(true);
  expect(isFresh(read({ pass: 1 }), NOW + 10 * MINUTE)).toBe(true);
  expect(isFresh(read({ pass: 1 }), NOW + 10 * MINUTE + 1)).toBe(false);
  expect(isFresh(read({ pass: 1 }, {}, { is_current: false }), NOW)).toBe(
    false,
  );
  // The clock of the Mac was put back since.
  expect(isFresh(read({ pass: 1 }), NOW - 2 * MINUTE)).toBe(false);
  // The rest is new, but not what is said about the checks.
  const { checks, ...rest } = read({ pass: 1 });
  const old = { ...(checks as PrChecks), read_at: NOW - 11 * MINUTE };
  expect(isFresh({ ...rest, checks: old }, NOW)).toBe(false);
});

test("the button has the time of what is old, and says when it is another commit", () => {
  const old = { is_current: false, is_old: true, read_at: NOW - 47 * MINUTE };
  expect(notNow(read({ pass: 1 }, {}, old), NOW)).toBe(" at 11:13 AM");
  const of = (commit: PrRead["freshness"]["commit"], more = {}) =>
    notNow(
      read({ pass: 1 }, {}, { is_current: false, commit, note: "x", ...more }),
      NOW,
    );
  expect(of("ahead")).toBe(", earlier commit");
  expect(of("other")).toBe(", other commit");
  expect(of("missing")).toBe(", other commit");
  // Both at once: then the time counts, because it could be about anything.
  expect(of("ahead", { is_from_before: true })).toBe(" at 12:00 PM");
});

test("what has no time cannot be shown", () => {
  expect(hasTime(read({ pass: 1 }))).toBe(true);
  expect(hasTime(read(null, null))).toBe(true);
  for (const read_at of [0, -1, Number.NaN, undefined, null, "now"]) {
    const freshness = { read_at } as unknown as PrRead["freshness"];
    expect(hasTime(read({ pass: 1 }, {}, freshness)), String(read_at)).toBe(
      false,
    );
    const { checks, ...rest } = read({ pass: 1 });
    const without = { ...checks, read_at } as unknown as PrChecks;
    expect(hasTime({ ...rest, checks: without }), String(read_at)).toBe(false);
  }
});

test("times are in words, with the day when it was not today", () => {
  expect(agoWords(NOW - 59 * SECOND, NOW)).toBe("just now");
  // Clocks don't agree to the second.
  expect(agoWords(NOW + 5 * SECOND, NOW)).toBe("just now");
  expect(agoWords(NOW - 47 * MINUTE, NOW)).toBe("47 min ago");
  expect(agoWords(NOW - 120 * MINUTE, NOW)).toBe("at 10:00 AM");
  expect(updated(NOW - 47 * MINUTE, NOW)).toBe("Updated 47 min ago");
  expect(updatedAt(NOW - 47 * MINUTE, NOW)).toBe("Updated at 11:13 AM");
  expect(atWords(NOW - 24 * 60 * MINUTE, NOW)).toMatch(/^yesterday at /);
});

test("how long something took", () => {
  expect(durationOf(400)).toBe("1 s");
  expect(durationOf(45 * SECOND)).toBe("45 s");
  expect(durationOf(130 * SECOND)).toBe("2 min 10 s");
  expect(durationOf(3 * MINUTE)).toBe("3 min");
  expect(durationOf(125 * MINUTE)).toBe("2 h 5 min");
  // This one does not round up to a minute with sixty seconds.
  expect(durationOf(119.7 * SECOND)).toBe("1 min 59 s");
});

// The checks ------------------------------------------------------------------------

const check = (bucket: string, more: Partial<PrCheck> = {}): PrCheck => ({
  bucket: bucket as PrCheck["bucket"],
  name: "",
  workflow: "",
  description: "",
  started_at: null,
  completed_at: null,
  duration_ms: null,
  required: "unknown",
  link: null,
  ...more,
});

test("each result is a word, with how long it took where that is known", () => {
  const took = { duration_ms: 130 * SECOND };
  const said = (bucket: string, more = {}) =>
    resultOf(check(bucket, more), NOW);
  expect(said("fail", took)).toBe("Failed after 2 min 10 s");
  expect(said("fail")).toBe("Failed");
  expect(said("pass", took)).toBe("Passed in 2 min 10 s");
  expect(said("cancel", took)).toBe("Canceled after 2 min 10 s");
  expect(said("skipping", took)).toBe("Skipped");
  expect(said("unknown", took)).toBe("Unknown");
  // A word that a later engine may have.
  expect(said("neutral", took)).toBe("Unknown");
  expect(said("pending")).toBe("Not done yet");
  const since = (ago: number) => said("pending", { started_at: NOW - ago });
  expect(since(3 * MINUTE + 12 * SECOND)).toBe("Running for 3 min");
  expect(since(20 * SECOND)).toBe("Running, just started");
  // GitHub's clock is ahead of the Mac's.
  expect(since(-20 * SECOND)).toBe("Running, just started");
});

test("those that hold up the merge come first among the failed and the running", () => {
  const all = [
    check("fail", { name: "a", required: "no" }),
    check("fail", { name: "b", required: "unknown" }),
    check("fail", { name: "c", required: "yes" }),
    check("fail", { name: "d", required: "yes" }),
    check("unknown", { name: "e", required: "no" }),
    check("unknown", { name: "f", required: "yes" }),
    check("pending", { name: "g", required: "no" }),
    check("pending", { name: "h", required: "yes" }),
    check("cancel", { name: "i", required: "no" }),
    check("cancel", { name: "j", required: "yes" }),
  ];
  const order = inOrder(all).map(({ name }) => name);
  expect(order.join("")).toBe("cdabefhgij");
  expect(inOrder([])).toEqual([]);
});

test("a long title keeps its end", () => {
  expect(shortened("Short")).toBe("Short");
  const long = `Begin ${"x".repeat(400)} the end of it`;
  const cut = shortened(long);
  expect(cut.length).toBeLessThanOrEqual(121);
  expect(cut).toMatch(/^Begin x+…x+ the end of it$/);
  // No letter is taken apart.
  expect(shortened("👩‍👩‍👧".repeat(60))).not.toMatch(
    /[\ud800-\udbff](?![\udc00-\udfff])/,
  );
});
