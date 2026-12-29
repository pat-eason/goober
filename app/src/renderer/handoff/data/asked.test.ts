import type { RunDecision, RunKickoff } from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";
import { build } from "./for-tests.ts";

const { listeners } = vi.hoisted(() => ({
  listeners: new Set<(message: Delivery) => void>(),
}));
vi.stubGlobal("window", { goober: { onStatus() {}, onDelivery() {} } });
vi.mock("../../nav/data/workspace.ts", () => ({
  listen: (listener: (message: Delivery) => void) => {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
}));
vi.mock("../../shell/engine.ts", () => ({
  call: async (name: string) => ({
    value:
      name === "tasks.of_run"
        ? {
            kickoff: { start: "started", tasks: [], text: "Not for gifts." },
            sent: [
              { send_id: "x", session_id: "other", sent_at: 9, kickoff: {} },
            ],
          }
        : { decisions: [], sent: [] },
  }),
}));
vi.mock("../../workarea/data/runs.ts", () => ({
  useRuns: () => new Map(),
  readRuns: () => new Map(),
}));
const { askedIn, buildsOf, canChange, MOST_RUNS } = await import("./asked.ts");
type Handed = import("./asked.ts").Handed;
type KnownRun = NonNullable<Parameters<typeof canChange>[1]>;

const event = (kind: string, entity_id: string) =>
  ({ push: "event", kind, entity_id, data: {} }) as unknown as Delivery;

const text = (change: Partial<Handed>): Handed => ({
  send: undefined,
  session: undefined,
  at: undefined,
  kickoff: { start: "started", tasks: [] } as unknown as RunKickoff,
  decisions: [],
  ...change,
});

const asked = (start: RunKickoff["start"]): KnownRun => ({
  is: "asked",
  run: "r",
  texts: [
    text({ kickoff: { start, tasks: [{ task_id: "t" }] } as never }),
    text({ decisions: [{ id: "d" }] as unknown as RunDecision[] }),
  ],
});

test("asked_again: what a build does later on is no reason to ask", () => {
  const began = asked("started");
  expect(canChange("r", began, event("coding_run.changed", "r"))).toBe(false);
  expect(canChange("r", began, event("task.done", "t"))).toBe(true);
  expect(canChange("r", began, event("task.done", "another"))).toBe(false);
  expect(canChange("r", began, event("decision.decided", "d"))).toBe(true);
  // Something in it can be gone for good, wherever that was deleted.
  expect(canChange("r", began, event("message.purged", "m"))).toBe(true);
});

test("asked_again: until it has begun, or is known at all, its own events count", () => {
  const change = event("coding_run.changed", "r");
  expect(canChange("r", asked("starting"), change)).toBe(true);
  // Nothing was handed to it, and what it does changes nothing about that.
  expect(canChange("r", { is: "nothing" }, change)).toBe(false);
  // It was open and has got a plan. The event has the name of that, and not of the run.
  for (const known of [{ is: "nothing" }, asked("started")] as const)
    expect(canChange("r", known, event("review_send.sent", "x"))).toBe(true);
  expect(canChange("r", undefined, event("tasks.kickoff", "r"))).toBe(true);
  expect(canChange("r", undefined, event("tasks.kickoff", "other"))).toBe(
    false,
  );
});

test("asked_again: no copy stays of what was deleted while nobody looked at it", async () => {
  const { watch, now } = askedIn("r");
  const leave = watch(() => {});
  // The last one that it got says in whose plan that is.
  await vi.waitFor(() => expect(now()).toBe("other"));
  leave();
  const tell = (kind: string) => {
    for (const listener of [...listeners]) listener(event(kind, "m"));
  };
  // Whoever comes back sees it at once.
  tell("message.posted");
  expect(now()).toBe("other");
  tell("message.purged");
  expect(now()).toBeUndefined();
});

test("the builds of a session come with the newest first, and not all there ever were", () => {
  const all = Array.from({ length: MOST_RUNS + 5 }, (_, at) =>
    build(`r${at}`, { created_at: at }),
  );
  all.push(build("other", { session_id: "another", created_at: 1_000 }));
  const found = buildsOf(all, "s");
  expect(found).toHaveLength(MOST_RUNS);
  expect(found[0]?.id).toBe(`r${MOST_RUNS + 4}`);
});
