import type { Inbox, InboxItem } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";

const listeners = new Set<(message: Delivery) => void>();
vi.mock("../../nav/data/workspace.ts", () => ({
  listen(listener: (message: Delivery) => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
}));
const { call, Refused } = vi.hoisted(() => ({
  call: vi.fn<(method: string, params: object) => Promise<unknown>>(),
  Refused: class extends Error {
    readonly code: string;
    constructor(code: string) {
      super(code);
      this.code = code;
    }
  },
}));
vi.mock("../../shell/engine.ts", () => ({ call, EngineError: Refused }));

const item = (id: string, change: object = {}) =>
  ({
    id,
    version: "1",
    kind: "decision_open",
    detail: { run: { question_lost: false } },
    ...change,
  }) as unknown as InboxItem;
const inbox = (...items: InboxItem[]): Inbox => ({
  count: { open: items.length, stopped: 0, later: 0 },
  items,
  later: [],
});
const [a, b] = [item("a"), item("b")];
const methods = () => call.mock.calls.map(([method]) => method);
const hear = (message: object) => {
  for (const listener of [...listeners]) listener(message as Delivery);
};
const NOW = new Date(2026, 4, 20, 15);
const HOUR = 60 * 60_000;

/** Each test has a list that nobody has asked for yet. */
async function fresh() {
  vi.resetModules();
  return import("./inbox.ts");
}

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
  listeners.clear();
  call.mockReset();
});
afterEach(() => vi.useRealTimers());

test("an answer goes once, with the version that was read", async () => {
  const { answerItem, readInbox } = await fresh();
  call.mockResolvedValue({ seq: 5, value: inbox(b) });
  const { isDone, inbox: now } = await answerItem(a, { choose: 2 });
  expect(isDone).toBe(true);
  expect(now.items).toEqual([b]);
  expect(readInbox()).toEqual(inbox(b));
  expect(call.mock.calls).toEqual([
    ["inbox.answer", { id: "a", version: "1", answer: { choose: 2 } }],
  ]);
});

test("one that has changed is looked at again, and never sent again", async () => {
  const { answerItem } = await fresh();
  let seq = 0;
  for (const code of ["item_stale", "decision_stale", "question_answered"]) {
    call.mockReset();
    call.mockRejectedValueOnce(new Refused(code));
    const changed = inbox(item("a", { version: code }));
    seq += 1;
    call.mockResolvedValueOnce({ seq, value: changed });
    const { isDone, inbox: now } = await answerItem(a, "go_on");
    expect(isDone).toBe(false);
    expect(now.items[0]?.version).toBe(code);
    expect(methods()).toEqual(["inbox.answer", "inbox.items"]);
  }
});

test("any other problem is one, and says so", async () => {
  const { answerItem } = await fresh();
  call.mockRejectedValueOnce(new Refused("connection_lost"));
  await expect(answerItem(a, "stop")).rejects.toThrow("connection_lost");
  expect(methods()).toEqual(["inbox.answer"]);
});

test("putting off and taking back go with the version as well", async () => {
  const { putOff, takeBack, readInbox } = await fresh();
  const later = { ...inbox(b), later: [a] };
  call.mockResolvedValueOnce({ seq: 5, value: later });
  expect(await putOff(a, 42)).toEqual({ isDone: true, inbox: later });
  expect(readInbox()).toEqual(later);
  call.mockResolvedValueOnce({ seq: 5, value: inbox(a, b) });
  expect((await takeBack(a)).inbox.items).toEqual([a, b]);
  call.mockRejectedValueOnce(new Refused("item_stale"));
  call.mockResolvedValueOnce({ seq: 6, value: inbox(b) });
  expect(await putOff(a, null)).toEqual({ isDone: false, inbox: inbox(b) });
  expect(call.mock.calls).toEqual([
    ["inbox.later", { id: "a", version: "1", until: 42 }],
    ["inbox.unlater", { id: "a", version: "1" }],
    ["inbox.later", { id: "a", version: "1", until: null }],
    ["inbox.items", {}],
  ]);
});

test("a list from before something was put off doesn't bring it back", async () => {
  const { putOff, readInbox, watchInbox } = await fresh();
  let arrive = (_: unknown): void => {};
  call.mockReturnValueOnce(new Promise((resolve) => (arrive = resolve)));
  const stop = watchInbox(() => {});
  const later = { ...inbox(b), later: [a] };
  call.mockResolvedValueOnce({ seq: 5, value: later });
  await putOff(a, 42);
  // Putting off is no event, so this one has the same number.
  arrive({ seq: 5, value: inbox(a, b) });
  await vi.advanceTimersByTimeAsync(0);
  expect(readInbox()).toEqual(later);
  stop();
});

test("an older answer that arrives late changes nothing", async () => {
  const { answerItem, readInbox } = await fresh();
  call.mockResolvedValueOnce({ seq: 9, value: inbox(b) });
  await answerItem(a, "stop");
  // This one is from before, when the first item still waited.
  call.mockResolvedValueOnce({ seq: 8, value: inbox(a, b) });
  await answerItem(b, "stop");
  expect(readInbox()?.items).toEqual([b]);
});

test("the same list again is the same object, so nobody is drawn for it", async () => {
  const { answerItem, readInbox } = await fresh();
  call.mockResolvedValueOnce({ seq: 1, value: inbox(a) });
  await answerItem(b, "stop");
  const before = readInbox();
  call.mockResolvedValueOnce({ seq: 2, value: inbox(item("a")) });
  await answerItem(b, "stop");
  expect(readInbox()).toBe(before);
});

test("time ends some of them, and no event says so", async () => {
  const until = NOW.getTime() + HOUR;
  const cases: [InboxItem, number][] = [
    [item("r", { detail: { request: { from: null, expires_at: until } } }), 1],
    // A new day has begun: at midnight, by the clock of this Mac.
    [item("d", { kind: "day_limit" }), 9],
    [item("l", { kind: "burst_day_limit" }), 9],
  ];
  for (const [ends, hours] of cases) {
    const { watchInbox } = await fresh();
    call.mockReset();
    call.mockResolvedValue({ seq: 1, value: inbox(a, ends) });
    const stop = watchInbox(() => {});
    vi.setSystemTime(NOW);
    await vi.advanceTimersByTimeAsync(hours * HOUR);
    expect(methods()).toEqual(["inbox.items"]);
    call.mockResolvedValue({ seq: 2, value: inbox(a) });
    await vi.advanceTimersByTimeAsync(1_000);
    expect(methods()).toHaveLength(2);
    // Nothing that is left has an end.
    await vi.advanceTimersByTimeAsync(48 * HOUR);
    expect(methods()).toHaveLength(2);
    stop();
  }
});

test("it is asked again after everything that can change it", async () => {
  const { watchInbox } = await fresh();
  call.mockResolvedValue({ seq: 1, value: inbox(a) });
  const stop = watchInbox(() => {});
  await vi.advanceTimersByTimeAsync(0);
  const event = (entity_type: string, kind = "any") => ({
    push: "event",
    entity_type,
    kind,
  });
  const live = (kind: string) => ({ push: "live", kind });
  const changes = [
    ...["burst", "coding_run", "workspace", "project", "session", "task"],
    ...["decision", "repository", "thread", "agent"],
  ].map((entity) => event(entity));
  const all = [
    ...changes,
    event("setting", "setting.changed"),
    live("coding_run.question"),
    live("inbox.changed"),
  ];
  for (const message of all) {
    call.mockClear();
    hear(message);
    await vi.advanceTimersByTimeAsync(1_000);
    expect([message, methods()]).toEqual([message, ["inbox.items"]]);
  }
  call.mockClear();
  // Many at once are asked for once, and what somebody writes is no reason.
  for (const message of changes) hear(message);
  await vi.advanceTimersByTimeAsync(1_000);
  expect(methods()).toHaveLength(1);
  hear(event("message"));
  hear(live("turn.delta"));
  await vi.advanceTimersByTimeAsync(1_000);
  expect(methods()).toHaveLength(1);
  stop();
});
