import type { CheckTasks, TaskCheck, TaskCheckPreview } from "@goober/protocol";
import { beforeEach, expect, test } from "vitest";
import { Checks } from "./checking.ts";

const HERE = "a session";
const RESULT: TaskCheck = {
  agent_id: "margo",
  complete: true,
  counts: { suggested: 1, repeated: 0, skipped: 0, over: 0 },
  problem: null,
};

/** The price, and what was asked for with which amount. */
let price: TaskCheckPreview;
let refuses: string | undefined;
let asked: CheckTasks[];
let checks: Checks;

beforeEach(() => {
  price = { agent_id: "margo", micro_usd: 30_000, on_plan: false };
  refuses = undefined;
  asked = [];
  checks = new Checks({
    preview: async () => ({ seq: 1, value: price }),
    check: async (params) => {
      asked.push(params);
      if (refuses !== undefined) throw { code: refuses };
      return { seq: 2, value: RESULT };
    },
    codeOf: (error) => (error as { code?: string }).code,
  });
});

test("nothing is asked of an agent before the user has seen the amount", async () => {
  await checks.go(HERE);
  const looking = checks.look(HERE);
  await checks.go(HERE);
  expect(asked).toEqual([]);
  await looking;
  expect(checks.of(HERE)).toEqual({
    step: "asking",
    preview: price,
    isDearer: false,
  });
  await checks.go(HERE);
  const here = { session_id: HERE, thread_id: null };
  expect(asked).toEqual([
    { ...here, shown_micro_usd: 30_000, shown_on_plan: false },
  ]);
  expect(checks.of(HERE)).toEqual({ step: "over", result: RESULT });
});

test("what a plan pays for has no amount, and is asked for as that", async () => {
  price = { agent_id: "margo", micro_usd: null, on_plan: true };
  await checks.look(HERE);
  await checks.go(HERE);
  const here = { session_id: HERE, thread_id: null };
  expect(asked).toEqual([
    { ...here, shown_micro_usd: null, shown_on_plan: true },
  ]);
});

test("with another amount nothing is done, and it takes another yes", async () => {
  await checks.look(HERE);
  refuses = "price_changed";
  price = { agent_id: "margo", micro_usd: 50_000, on_plan: false };
  await checks.go(HERE);
  expect(checks.of(HERE)).toEqual({
    step: "asking",
    preview: price,
    isDearer: true,
  });
  refuses = undefined;
  await checks.go(HERE);
  expect(asked.map((it) => it.shown_micro_usd)).toEqual([30_000, 50_000]);
});

test("a second click asks no second time", async () => {
  await checks.look(HERE);
  await Promise.all([checks.go(HERE), checks.go(HERE)]);
  expect(asked).toHaveLength(1);
});

test("nobody can do it, and nobody is asked", async () => {
  price = { agent_id: null, micro_usd: null, on_plan: false };
  await checks.look(HERE);
  await checks.go(HERE);
  expect(asked).toEqual([]);
  expect(checks.of(HERE)?.step).toBe("asking");
});

test("what went wrong stays until the user has read it", async () => {
  await checks.look(HERE);
  refuses = "check_stale";
  await checks.go(HERE);
  expect(checks.of(HERE)).toEqual({
    step: "failed",
    agent: "margo",
    error: { code: "check_stale" },
  });
  checks.close(HERE);
  expect(checks.of(HERE)).toBeUndefined();
});

test("while an agent compares, it is not put away", async () => {
  await checks.look(HERE);
  const going = checks.go(HERE);
  checks.close(HERE);
  const looking = checks.look(HERE);
  expect(checks.of(HERE)).toEqual({ step: "comparing", agent: "margo" });
  await Promise.all([going, looking]);
  expect(checks.of(HERE)?.step).toBe("over");
});

test("each session has its own", async () => {
  await checks.look(HERE);
  expect(checks.of("another one")).toBeUndefined();
});
