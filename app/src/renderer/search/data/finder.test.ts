import type { SearchQuery, SearchResults } from "@goober/protocol";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { Finder, LATE, PAUSE } from "./finder.ts";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

/** An engine that answers when the test says so. */
function start({ connected = true } = {}) {
  const asked: SearchQuery[] = [];
  const open: {
    yes: (it: SearchResults) => void;
    no: (it: unknown) => void;
  }[] = [];
  const finder = new Finder((query) => {
    asked.push(query);
    return new Promise((yes, no) => void open.push({ yes, no }));
  });
  finder.connected(connected);
  const settle = () => vi.advanceTimersByTimeAsync(0);
  const shown: string[] = [];
  finder.watch(() => {
    const { text, results, missing } = finder.found();
    shown.push(`${text}: ${results?.seq ?? missing ?? "nothing"}`);
  });
  return {
    finder,
    asked,
    shown,
    texts: () => asked.map(({ text }) => text),
    async answer(seq: number) {
      open.shift()?.yes({ seq, groups: [], rebuilding: false });
      await settle();
    },
    async fail(code: string) {
      open.shift()?.no(Object.assign(new Error(code), { code }));
      await settle();
    },
  };
}

test("one search at a time, and of those that wait the newest", async () => {
  const { finder, texts, shown, answer } = start();
  for (const text of ["p", "pa", "pay"]) finder.want({ text });
  expect(texts()).toEqual(["p"]);
  await answer(1);
  // It is newer than what was there before, so the list follows the keys.
  expect(shown).toEqual(["p: 1"]);
  expect(texts()).toEqual(["p", "pay"]);
  await answer(2);
  expect(shown).toEqual(["p: 1", "pay: 2"]);
  expect(texts()).toHaveLength(2);
});

test("an answer to older words never takes the place of a newer list", async () => {
  const { finder, shown, answer } = start();
  finder.want({ text: "pay" });
  await answer(1);
  finder.want({ text: "payment" });
  finder.want({ text: "pay" });
  await answer(2);
  expect(shown).toEqual(["pay: 1"]);
  await answer(3);
  expect(shown).toEqual(["pay: 1", "pay: 3"]);
});

test("an answer about one kind is not shown for another", async () => {
  const { finder, shown, answer, asked } = start();
  finder.want({ text: "pay", only: "message" });
  finder.want({ text: "pay", only: "agent" });
  await answer(1);
  expect(shown).toEqual([]);
  // Not even if there was something in between that the engine doesn't have.
  finder.want({ text: "pay", only: "setting" });
  finder.want({ text: "paym", only: "agent" });
  await answer(2);
  expect(shown).toEqual(["pay: nothing"]);
  await answer(3);
  expect(shown.at(-1)).toBe("paym: 3");
  expect(asked.map(({ kinds }) => kinds?.[0])).toEqual([
    "message",
    "agent",
    "agent",
  ]);
});

test("somebody who goes back to the same words gets their own answer", async () => {
  const { finder, texts, shown, answer } = start();
  for (const text of ["pay", "payment", "pay"]) finder.want({ text });
  await answer(1);
  await answer(2);
  expect(texts()).toEqual(["pay", "pay"]);
  expect(shown).toEqual(["pay: 1", "pay: 2"]);
});

test("what was found before stays until there is an answer", async () => {
  const { finder, shown, answer } = start();
  finder.want({ text: "pay" });
  await answer(1);
  finder.want({ text: "payment" });
  await vi.advanceTimersByTimeAsync(LATE - 1);
  expect(finder.found().text).toBe("pay");
  // Then the app shows what it finds by itself, and says that more may come.
  await vi.advanceTimersByTimeAsync(1);
  expect(shown).toEqual(["pay: 1", "payment: late"]);
  await answer(2);
  expect(shown.at(-1)).toBe("payment: 2");
});

test("somebody who types without a pause doesn't look at an old list", async () => {
  const { finder, shown, answer, texts } = start();
  finder.want({ text: "p" });
  await vi.advanceTimersByTimeAsync(LATE / 2);
  finder.want({ text: "pa" });
  await vi.advanceTimersByTimeAsync(LATE / 2);
  expect(shown).toEqual(["pa: late"]);
  // From here on each key counts at once.
  finder.want({ text: "pay" });
  expect(shown).toEqual(["pa: late", "pay: late"]);
  await answer(1);
  expect(shown).toHaveLength(2);
  await answer(2);
  expect(shown.at(-1)).toBe("pay: 2");
  expect(texts()).toEqual(["p", "pay"]);
  // And once the engine has answered, the list waits for it again.
  finder.want({ text: "paym" });
  await vi.advanceTimersByTimeAsync(LATE - 1);
  expect(shown).toHaveLength(3);
});

test("only the engine is asked for what it has", async () => {
  const { finder, asked, shown, answer } = start();
  finder.want({ text: "?!" });
  finder.want({ text: "size", only: "setting" });
  expect(asked).toEqual([]);
  expect(shown).toEqual(["?!: nothing", "size: nothing"]);
  finder.want({ text: "size", only: "message" });
  expect(asked).toEqual([{ text: "size", kinds: ["message"], limit: 50 }]);
  await answer(1);
  expect(finder.found()).toMatchObject({ text: "size", only: "message" });
});

test("the engine is asked for what there is a row for, and no more", async () => {
  const { finder, asked } = start();
  finder.want({ text: "size" });
  // Without `limit`, so that there are as many of each as before.
  expect(asked).toEqual([
    {
      text: "size",
      kinds: [
        "session",
        "message",
        "thread",
        "plan_document",
        "project",
        "channel",
        "agent",
        "file",
      ],
    },
  ]);
});

describe("search_local_only", () => {
  test("without an engine it says so at once, and asks when it is back", async () => {
    const { finder, asked, shown, answer } = start({ connected: false });
    finder.want({ text: "size" });
    expect(shown).toEqual(["size: offline"]);
    expect(asked).toEqual([]);
    finder.connected(true);
    await answer(1);
    expect(shown.at(-1)).toBe("size: 1");
  });

  test("an engine that goes away in the middle of it is the same", async () => {
    const { finder, shown, fail, answer, texts } = start();
    finder.want({ text: "size" });
    await fail("connection_lost");
    expect(shown).toEqual(["size: offline"]);
    await vi.advanceTimersByTimeAsync(PAUSE);
    await answer(1);
    expect(shown.at(-1)).toBe("size: 1");
    expect(texts()).toEqual(["size", "size"]);
  });
});

test("it says why when it fails, and tries again until somebody leaves", async () => {
  const { finder, asked, fail } = start();
  finder.want({ text: "size" });
  await fail("internal");
  expect(finder.found()).toMatchObject({
    missing: "failed",
    error: { code: "internal" },
  });
  await vi.advanceTimersByTimeAsync(PAUSE);
  expect(asked).toHaveLength(2);
  await fail("internal");
  finder.forget();
  await vi.advanceTimersByTimeAsync(10 * PAUSE);
  expect(asked).toHaveLength(2);
  expect(finder.found()).toEqual({ text: "" });
});

test("nothing comes back after it was closed", async () => {
  const { finder, shown, answer } = start();
  finder.want({ text: "secret plan" });
  finder.forget();
  await answer(1);
  expect(shown).toEqual([": nothing"]);
});
