import type { LayoutNode, LayoutTab } from "@goober/protocol";
import { expect, test } from "vitest";
import {
  bringBack,
  isSameSight,
  type Seen,
  seenIn,
  showInTab,
} from "./seen.ts";
import { stacksOf, tabsOf } from "./tree.ts";

/** Such as `thread:T`: the tab `T` with the thread `T`. */
const tab = (text: string): LayoutTab => {
  const [kind = "", id = ""] = text.split(":");
  return { id, kind: kind as LayoutTab["kind"], ref: id, flags: null };
};
const pane = (id: string, tabs: string, active: string): LayoutNode => ({
  stack: { id, tabs: tabs.split(" ").map(tab), active },
});
const beside = (a: LayoutNode, b: LayoutNode): LayoutNode => ({
  split: { id: "s", direction: "row", ratio: 0.5, a, b },
});
const TWO = beside(
  pane("p", "session:S terminal:T", "S"),
  pane("q", "thread:A coding_run:R", "A"),
);

/** What is in front in each pane, by what it shows. */
const fronts = (layout: LayoutNode | undefined) =>
  layout &&
  stacksOf(layout).map(
    ({ tabs, active }) => tabs.find(({ id }) => id === active)?.ref,
  );
/** Which tabs there are, and where. */
const places = (layout: LayoutNode) =>
  stacksOf(layout).map(({ id, tabs }) => [id, ...tabs.map(({ id }) => id)]);

const see = (
  layout: LayoutNode,
  inUse: string,
  { filled, isNarrow = false }: { filled?: string; isNarrow?: boolean } = {},
): Seen => {
  const seen = seenIn({ layout, inUse, filled, isNarrow });
  if (seen === undefined) throw new Error("nothing is open");
  return seen;
};
const refs = ({ tabs, use }: Seen) => [tabs.map(({ ref }) => ref), use.ref];

test("address_steps: what is seen is the front of each pane that is on display", () => {
  expect(refs(see(TWO, "q"))).toEqual([["S", "A"], "A"]);
  // Where one pane covers the others, only that one is seen.
  expect(refs(see(TWO, "q", { filled: "q" }))).toEqual([["A"], "A"]);
  expect(refs(see(TWO, "p", { isNarrow: true }))).toEqual([["S"], "S"]);
});

test("address_steps: nothing is seen before there is something", () => {
  const empty: LayoutNode = { stack: { id: "p", tabs: [], active: null } };
  const rest = { inUse: "p", filled: undefined, isNarrow: false };
  expect(seenIn({ layout: undefined, ...rest })).toBeUndefined();
  expect(seenIn({ layout: empty, ...rest })).toBeUndefined();
});

test("address_steps: the same tabs somewhere else are no other sight", () => {
  const moved = beside(
    pane("x", "thread:A", "A"),
    pane("y", "coding_run:R terminal:T session:S", "S"),
  );
  expect(isSameSight(see(TWO, "p"), see(moved, "x"))).toBe(true);
  const other = pane("p", "session:S thread:A", "S");
  expect(isSameSight(see(TWO, "p"), see(other, "p"))).toBe(false);
});

test("address_steps: another document in the same tab is another sight", () => {
  const one = { ...see(TWO, "p"), opened: "doc/d" } as const;
  expect(isSameSight(one, { ...one })).toBe(true);
  expect(isSameSight(one, { ...one, opened: "doc/e" })).toBe(false);
  expect(isSameSight(one, see(TWO, "p"))).toBe(false);
});

test("address_steps: going back brings to the front, and does nothing else", () => {
  const seen = see(TWO, "q");
  const later = beside(
    pane("p", "session:S terminal:T", "T"),
    pane("q", "thread:A coding_run:R", "R"),
  );
  const back = bringBack(later, seen);
  expect(fronts(back)).toEqual(["S", "A"]);
  expect(back && places(back)).toEqual(places(later));
});

test("address_steps: what the user was in is in front, also when both are in one pane now", () => {
  const joined = pane("p", "session:S terminal:T thread:A", "T");
  expect(fronts(bringBack(joined, see(TWO, "q")))).toEqual(["A"]);
  expect(fronts(bringBack(joined, see(TWO, "p")))).toEqual(["S"]);
});

test("address_steps: a tab that was closed is not opened again", () => {
  const closed = pane("p", "session:S terminal:T", "T");
  // The one that they were in is gone, so there is no way back to it.
  expect(bringBack(closed, see(TWO, "q"))).toBeUndefined();
  // Another one is gone, and the rest of it is still there.
  const back = bringBack(closed, see(TWO, "p"));
  expect(fronts(back)).toEqual(["S"]);
  expect(back && tabsOf(back)).toHaveLength(2);
});

test("address_steps: a thread tab shows again which thread it showed", () => {
  const inA = pane("p", "session:S thread:A", "A");
  const turned = showInTab(inA, "A", { kind: "thread", ref: "B" });
  expect(fronts(turned)).toEqual(["B"]);
  expect(bringBack(turned, see(inA, "p"))).toEqual(inA);
});

test("turn_a_thread_tab: it stays the same tab, in the same place", () => {
  const turned = showInTab(TWO, "A", { kind: "thread", ref: "B" });
  expect(places(turned)).toEqual(places(TWO));
  expect(fronts(turned)).toEqual(["S", "B"]);
  expect(tabsOf(turned).map(({ ref }) => ref)).not.toContain("A");
});

test("turn_a_thread_tab: one that has a tab comes to the front, and none is lost", () => {
  const both = beside(
    pane("p", "session:S thread:B", "S"),
    pane("q", "thread:A", "A"),
  );
  const turned = showInTab(both, "A", { kind: "thread", ref: "B" });
  expect(places(turned)).toEqual(places(both));
  expect(fronts(turned)).toEqual(["B", "A"]);
});
