import type { InboxItem, InboxKind } from "@goober/protocol";
import { expect, test } from "vitest";
import type { DrawnItem } from "./data/drawn.ts";
import { entriesOf } from "./together.ts";

const item = (id: string, kind: InboxKind, isOver = false): DrawnItem => ({
  item: { id, kind } as InboxItem,
  isOver,
});
const ids = (items: readonly DrawnItem[], alone?: string) =>
  entriesOf(items, alone).map((entry) =>
    entry.items.map(({ item }) => item.id),
  );

test("three or more tools that were cut off are one line, where the first was", () => {
  const [a, b, c] = ["a", "b", "c"].map((id) => item(id, "run_cut_off"));
  const asks = item("asks", "run_asks");
  const done = item("done", "run_finished");
  if (!a || !b || !c) throw new Error();
  expect(ids([asks, a, b, done])).toEqual([["asks"], ["a"], ["b"], ["done"]]);
  expect(ids([asks, a, done, b, c])).toEqual([
    ["asks"],
    ["a", "b", "c"],
    ["done"],
  ]);
  // The one that is open stands by itself, first or not.
  expect(ids([a, b, done, c], "a")).toEqual([["a"], ["b", "c"], ["done"]]);
  expect(ids([a, b, done, c], "c")).toEqual([["a", "b"], ["done"], ["c"]]);
  expect(entriesOf([a, b, c], "b").map(({ isMore }) => isMore)).toEqual([
    true,
    false,
  ]);
  // One that was answered elsewhere says so on a line of its own.
  const over = item("over", "run_cut_off", true);
  expect(ids([a, over, b])).toEqual([["a"], ["over"], ["b"]]);
});

test("they stay one line while the user goes on with all of them", () => {
  const each = ["a", "b", "c"].map((id, at) => item(id, "run_cut_off", at < 2));
  const entries = entriesOf(each, undefined, new Set(["a", "b", "c"]));
  expect(entries.map(({ items }) => items.length)).toEqual([3]);
  // Without that, each that is over has a line of its own.
  expect(entriesOf(each, undefined).length).toBe(3);
});
