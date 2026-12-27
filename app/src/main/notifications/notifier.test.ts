import type { Outcome } from "@goober/protocol";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { nameOf } from "../../renderer/tools/names.ts";
import { type Desktop, Notifier, TOGETHER_MS } from "./notifier.ts";
import type { Waiting } from "./watch.ts";

const TITLE = `${nameOf("claude")} waits for your answer`;

interface Shown {
  title: string;
  body: string;
  silent: boolean;
  click(): void;
  fail(reason: string): void;
  isClosed: boolean;
}

let shown: Shown[];
let counts: number[];
let isInFront: boolean;
let settings: Record<string, boolean>;
let went: string[];
let failed: number;
let answer: ((params: object) => Outcome) | undefined;
let notifier: Notifier;

beforeEach(() => {
  vi.useFakeTimers();
  [shown, counts, went, settings] = [[], [], [], {}];
  [isInFront, failed, answer] = [false, 0, undefined];
  const desktop: Desktop = {
    isInFront: () => isInFront,
    count: (open) => counts.push(open),
    show(words, on) {
      const each: Shown = { ...words, ...on, isClosed: false };
      shown.push(each);
      return {
        close() {
          each.isClosed = true;
        },
      };
    },
  };
  notifier = new Notifier({
    desktop,
    invoke: async (_method, params) =>
      answer?.(params) ?? { result: { seq: 1, value: settings } },
    goTo: (id) => went.push(id),
    failed: () => {
      failed += 1;
    },
    log: () => {},
  });
  notifier.take({ open: 0, items: [] });
});
afterEach(() => vi.useRealTimers());

const item = (id: string, more: Partial<Waiting> = {}): Waiting => ({
  id,
  version: "1",
  kind: "run_asks",
  title: TITLE,
  project: id,
  session: null,
  ...more,
});
const there = async (...items: Waiting[]) => {
  notifier.take({ open: items.length, items });
  await vi.advanceTimersByTimeAsync(0);
};
const pause = () => vi.advanceTimersByTimeAsync(TOGETHER_MS);

test("the first comes at once, and what follows within five seconds in one", async () => {
  await there(item("a"));
  expect(shown).toMatchObject([{ title: TITLE, body: "a", silent: true }]);
  const items = [item("a")];
  for (const id of "bcdefghij") {
    items.push(item(id));
    await there(...items);
  }
  expect(shown).toHaveLength(1);
  await pause();
  expect(shown.map(({ title }) => title)).toEqual([
    TITLE,
    "9 things wait for you",
  ]);
  await pause();
  expect(shown).toHaveLength(2);
  expect(counts.at(-1)).toBe(10);
});

test("each switch is for its own kinds, and the last for the sound", async () => {
  const all = [
    item("need"),
    item("done", { kind: "run_finished" }),
    item("limit", { kind: "day_limit" }),
  ];
  for (const off of ["need", "done", "limit"]) {
    shown.length = 0;
    settings = { [`notify.${off}`]: false, "notify.sound": true };
    await there();
    await pause();
    await there(...all);
    expect(shown).toMatchObject([{ silent: false }]);
    expect(shown[0]?.body.split(", ")).toEqual(
      ["need", "done", "limit"].filter((name) => name !== off),
    );
    await pause();
  }
});

test("nothing comes while Goober is in front, and nothing later for that", async () => {
  isInFront = true;
  await there(item("a"));
  isInFront = false;
  await there(item("a"));
  await pause();
  expect(shown).toEqual([]);
  // The number is on the Dock all the same.
  expect(counts.at(-1)).toBe(1);
  await there(item("a"), item("b"));
  expect(shown).toHaveLength(1);
});

test("one that is over goes away again, and all of them once the user is there", async () => {
  await there(item("a"));
  await pause();
  await there(item("a"), item("b"));
  await there(item("b"));
  expect(shown.map(({ isClosed }) => isClosed)).toEqual([true, false]);
  notifier.inFront();
  expect(shown.map(({ isClosed }) => isClosed)).toEqual([true, true]);
});

test("another question of the same run takes the place of the one before", async () => {
  await there(item("a"));
  await pause();
  await there(item("a", { version: "2" }));
  expect(shown.map(({ isClosed }) => isClosed)).toEqual([true, false]);
});

test("what is answered before anybody was told is not told", async () => {
  await there(item("a"));
  await there(item("a"), item("b"));
  await there(item("a"));
  await pause();
  expect(shown).toHaveLength(1);
});

test("a click leads to the first of them that still waits", async () => {
  await there(item("a"));
  await there(item("a"), item("b"), item("c"));
  await pause();
  shown[0]?.click();
  await there(item("a"), item("c"));
  shown[1]?.click();
  expect(went).toEqual(["a", "c"]);
  await there();
  shown[1]?.click();
  expect(went.at(-1)).toBe("b");
});

test("that macOS shows none is said once", async () => {
  await there(item("a"));
  shown[0]?.fail("not allowed");
  await pause();
  await there(item("a"), item("b"));
  shown[1]?.fail("not allowed");
  expect(failed).toBe(1);
});

test("without an engine nobody is told against a switch, and later they are", async () => {
  answer = () => ({ error: { code: "connection_lost", message: "" } });
  await there(item("a"));
  expect(shown).toEqual([]);
  answer = undefined;
  await there(item("a"));
  expect(shown).toHaveLength(1);
});
