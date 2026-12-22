import type { PrRead, PrStatus } from "@goober/protocol";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { Known } from "./data/status.ts";
import { glanceOf, readingOf } from "./glance.ts";
import { DRAWN } from "./marks.tsx";

const MINUTE = 60_000;
const NOW = new Date(2026, 11, 22, 12, 0).getTime();
const ASKED = { folder_id: "f", owner: "acme", name: "shop", branch: "b" };

const read = (freshness: Partial<PrRead["freshness"]> = {}) =>
  ({
    state: "read",
    summary: "All 2 checks passed",
    pull_request: {
      state: "open",
      mergeable: "yes",
      merge_state: "clean",
      review: "approved",
      holds: ["Approved"],
    },
    checks: {
      list: [],
      more: null,
      counts: {
        fail: 0,
        unknown: 0,
        pending: 0,
        cancel: 0,
        pass: 2,
        skipping: 0,
      },
      read_at: NOW - 3 * MINUTE,
    },
    checks_problem: null,
    freshness: {
      is_current: true,
      commit: "same",
      note: null,
      read_at: NOW - 3 * MINUTE,
      is_old: false,
      is_from_before: false,
      ...freshness,
    },
  }) as unknown as PrStatus;
const known = (status: PrStatus | undefined, more: Partial<Known> = {}) => ({
  status,
  problem: undefined,
  doubt: undefined,
  isLooking: false,
  freeAt: undefined,
  ...more,
});
const problem = (asked: typeof ASKED | null): PrStatus => ({
  state: "problem",
  problem: { code: "gh_not_signed_in", message: "Sign in." },
  asked,
});

test("the button is only there where there is something to look for", () => {
  const off: PrStatus = { state: "off", notice: "", asks: [ASKED] };
  for (const status of [undefined, off, problem(null)])
    expect(glanceOf(known(status), NOW)).toBeUndefined();
  expect(glanceOf(known(problem(ASKED)), NOW)).toEqual({
    mark: "unknown",
    word: "Unknown",
    said: "Sign in.",
    name: "Unknown. Sign in.",
    isSure: false,
  });
  const looking = glanceOf(known({ state: "not_read", asked: ASKED }), NOW);
  expect(looking).toMatchObject({ mark: "looking", isSure: false });
});

test("it is sure of what was read a short time ago, and says when that was", () => {
  expect(glanceOf(known(read()), NOW)).toEqual({
    mark: "passed",
    word: "Passed",
    said: "All 2 checks passed. Approved. Read 3 min ago",
    name: "Passed. All 2 checks passed. Approved. Read 3 min ago",
    isSure: true,
  });
});

test("stale_never_fresh: whatever speaks against it takes the mark and the color away", () => {
  const old = { mark: "old", word: "Passed at 11:57 AM", isSure: false };
  for (const [why, it] of Object.entries({
    "the engine says so": known(read({ is_current: false })),
    "there is no newer answer": known(read(), { problem: new Error("lost") }),
    "it is in doubt for long": known(read(), { doubt: "long" }),
  }))
    expect(glanceOf(it, NOW), why).toMatchObject(old);
  expect(glanceOf(known(read()), NOW + 8 * MINUTE)).toMatchObject(old);

  const note = "These checks are for an earlier commit.";
  const other = read({ is_current: false, commit: "ahead", note });
  expect(glanceOf(known(other), NOW)).toEqual({
    mark: "old",
    word: "Passed, earlier commit",
    said: `All 2 checks passed. Approved. As of 11:57 AM. ${note}`,
    name: `Passed, earlier commit. All 2 checks passed. Approved. As of 11:57 AM. ${note}`,
    isSure: false,
  });
});

test("what is seen on it is in its name, and no sentence is there twice", () => {
  const nameOf = (some: object) => {
    const status = read() as unknown as { pull_request: object };
    const pull_request = { ...status.pull_request, holds: [], ...some };
    const all = { ...status, pull_request } as unknown as PrStatus;
    return glanceOf(known(all), NOW)?.name;
  };
  expect(nameOf({ mergeable: "no", holds: ["Has conflicts"] })).toBe(
    "Has conflicts. All 2 checks passed. Read 3 min ago",
  );
  const none = { ...(read() as object), summary: "No pull request for this" };
  const without = { ...none, pull_request: null } as unknown as PrStatus;
  expect(glanceOf(known(without), NOW)?.name).toBe(
    "No pull request for this. Read 3 min ago",
  );
});

test("a doubt that can be over in a moment only takes the color away", () => {
  const glance = glanceOf(known(read(), { doubt: "new" }), NOW);
  expect(glance).toMatchObject({ mark: "passed", isSure: false });
});

test("no two marks have the same form, so nobody needs the color", () => {
  const drawn = Object.values(DRAWN).map((it) => renderToStaticMarkup(it));
  expect(new Set(drawn).size).toBe(drawn.length);
});

test("a result without a time is not there at all", () => {
  const without = read({ read_at: 0 });
  expect(readingOf(known(without), NOW)).toBeUndefined();
  expect(glanceOf(known(without), NOW)).toMatchObject({ mark: "looking" });
});
