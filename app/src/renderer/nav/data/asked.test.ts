import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Delivery } from "../../../preload/api.ts";

const listeners = new Set<(message: Delivery) => void>();
vi.mock("./workspace.ts", () => ({
  listen(listener: (message: Delivery) => void) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
}));
const { Asked } = await import("./asked.ts");

const TOGETHER_MS = 50;
const event = (entity_type: string) =>
  ({ push: "event", entity_type }) as unknown as Delivery;
const hear = (message: Delivery) => {
  for (const listener of [...listeners]) listener(message);
};

/** An engine that answers when the test says so, with 1, 2, 3 and so on. */
function engine() {
  const waiting: { answer(): void; refuse(): void }[] = [];
  let asked = 0;
  const thing = new Asked(
    () =>
      new Promise<number>((resolve, reject) => {
        asked += 1;
        const mine = asked;
        waiting.push({
          answer: () => resolve(mine),
          refuse: () => reject(new Error("no connection")),
        });
      }),
    (message) => message.push === "event" && message.entity_type === "burst",
    TOGETHER_MS,
  );
  const settle = async (how: "answer" | "refuse" = "answer") => {
    waiting.shift()?.[how]();
    await vi.advanceTimersByTimeAsync(0);
  };
  return { thing, settle, asked: () => asked };
}

beforeEach(() => {
  vi.useFakeTimers();
  listeners.clear();
});
afterEach(() => vi.useRealTimers());

test("nothing is asked before somebody looks, and nothing after", async () => {
  const { thing, settle, asked } = engine();
  expect([asked(), listeners.size]).toEqual([0, 0]);
  const stop = thing.watch(() => {});
  await settle();
  expect([asked(), thing.now()]).toEqual([1, 1]);
  hear(event("burst"));
  stop();
  await vi.advanceTimersByTimeAsync(TOGETHER_MS * 2);
  expect([asked(), listeners.size]).toEqual([1, 0]);
  // What was known stays until it is known better.
  expect(thing.now()).toBe(1);
});

test("many events are one question, and others are none", async () => {
  const { thing, settle, asked } = engine();
  const changed = vi.fn();
  thing.watch(changed);
  await settle();
  hear(event("channel"));
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  expect(asked()).toBe(1);
  for (let at = 0; at < 5; at++) hear(event("burst"));
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  await settle();
  expect([asked(), thing.now()]).toEqual([2, 2]);
  expect(changed).toHaveBeenCalledTimes(2);
});

test("what changes while the engine answers is asked about once more", async () => {
  const { thing, settle, asked } = engine();
  thing.watch(() => {});
  hear(event("burst"));
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  expect(asked()).toBe(1);
  await settle();
  expect(asked()).toBe(2);
  await settle();
  expect([asked(), thing.now()]).toEqual([2, 2]);
});

test("without a connection it stays as it was, until there is one again", async () => {
  const { thing, settle } = engine();
  thing.watch(() => {});
  await settle();
  hear(event("burst"));
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  await settle("refuse");
  expect(thing.now()).toBe(1);
  hear({ push: "subscribed" } as unknown as Delivery);
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  await settle();
  expect(thing.now()).toBe(3);
});

test("an answer that came another way is told to everybody who watches", async () => {
  const { thing, settle, asked } = engine();
  const changed = vi.fn();
  thing.watch(changed);
  await settle();
  thing.put(7);
  expect([asked(), thing.now()]).toEqual([1, 7]);
  expect(changed).toHaveBeenCalledTimes(2);
});

test("an answer is fresh for as long as nothing can have changed it", async () => {
  const { thing, settle } = engine();
  expect(thing.isFresh()).toBe(false);
  const stop = thing.watch(() => {});
  expect(thing.isFresh()).toBe(false);
  await settle();
  expect(thing.isFresh()).toBe(true);
  hear(event("burst"));
  expect(thing.isFresh()).toBe(false);
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  expect(thing.isFresh()).toBe(false);
  await settle();
  expect(thing.isFresh()).toBe(true);
  // From then on nobody hears of a change.
  stop();
  expect(thing.isFresh()).toBe(false);
});

// Home decides then whether it is a quiet day, and is not told a second time.
test("an answer is fresh by the time that a screen has drawn it", async () => {
  const { thing, settle } = engine();
  const drawn: boolean[] = [];
  thing.watch(() => queueMicrotask(() => drawn.push(thing.isFresh())));
  await settle();
  hear(event("burst"));
  await vi.advanceTimersByTimeAsync(TOGETHER_MS);
  await settle();
  expect(drawn).toEqual([true, true]);
});
