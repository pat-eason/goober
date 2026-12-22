import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutTab,
} from "@goober/protocol";
import { expect, test } from "vitest";
import { counted, countedIds } from "../testing/layouts.ts";
import { openIn, type Where } from "./open.ts";
import { shownPanes } from "./shown.ts";
import { stackOf, stacksOf, tabsOf } from "./tree.ts";

const tab = (id: string): LayoutTab => ({
  id,
  kind: "terminal",
  ref: `of-${id}`,
  flags: null,
});
/** Such as `pane("p", "a b", "b")`: two tabs, and the second one is shown. */
const pane = (id: string, tabs: string, active?: string): LayoutNode => {
  const all = tabs.split(" ").filter((each) => each !== "");
  return {
    stack: { id, tabs: all.map(tab), active: active ?? all[0] ?? null },
  };
};
const beside = (id: string, a: LayoutNode, b: LayoutNode): LayoutNode => ({
  split: { id, direction: "row", ratio: 0.5, a, b },
});
const TWO = beside("s", pane("p", "a b"), pane("q", "c d", "d"));

const drawn = (layout: LayoutNode) =>
  stacksOf(layout)
    .map(({ tabs, active }) =>
      tabs.map(({ id }) => (id === active ? `[${id}]` : id)).join(" "),
    )
    .join(" | ");

const ids = countedIds(counted());
const open = (layout: LayoutNode, where: Where, id = "new") => {
  const made = openIn(layout, tab(id), where, ids);
  if ("refused" in made) throw new Error(made.refused);
  return made;
};

test("open_tab_places: a new one is the last in the pane in use, and in front", () => {
  const { layout, stack } = open(TWO, { in: "pane", stack: "q" });
  expect(drawn(layout)).toBe("[a] b | c d [new]");
  expect(stack).toBe("q");
  // Another window has closed that pane meanwhile.
  expect(drawn(open(TWO, { in: "pane", stack: "gone" }).layout)).toBe(
    "a b [new] | c [d]",
  );
});

test("open_tab_places: one that is open is shown where it is, and nothing moves", () => {
  const places: Where[] = [
    { in: "pane", stack: "p" },
    { in: "beside", tab: "a" },
    { in: "place_of", tab: "a" },
    { in: "split", stack: "p", side: "right" },
  ];
  for (const where of places) {
    const again = openIn(TWO, { ...tab("c"), id: "other" }, where, ids);
    expect(again).toMatchObject({ stack: "q", tab: { id: "c" } });
    if ("layout" in again) expect(drawn(again.layout)).toBe("[a] b | [c] d");
  }
});

test("open_tab_places: beside a tab, and never over one that is seen", () => {
  // There is a pane to the right already, whose tab stays in front.
  const there = open(TWO, { in: "beside", tab: "a" });
  expect(drawn(there.layout)).toBe("[a] b | c [d] new");
  // To the right of the last one there is none yet.
  const next = open(TWO, { in: "beside", tab: "c" });
  expect(drawn(next.layout)).toBe("[a] b | c [d] | [new]");
  expect(next.stack).toBe(ids.stack);
});

test("open_tab_places: as deep as it goes, it comes behind the tab beside it", () => {
  let deep: LayoutNode = pane("p0", "a0");
  for (let depth = 1; depth < LAYOUT_LIMITS.depth; depth++)
    deep = beside(`s${depth}`, pane(`p${depth}`, `a${depth}`), deep);
  const { layout } = open(deep, { in: "beside", tab: "a0" });
  expect(drawn(layout)).toMatch(/\| \[a0\] new$/);
  const refused = openIn(
    deep,
    tab("new"),
    { in: "split", stack: "p0", side: "bottom" },
    ids,
  );
  expect(refused).toEqual({ refused: "layout_too_deep" });
});

test("ended_tab_start_another: in the same place, and in front only if that was", () => {
  const inFront = open(TWO, { in: "place_of", tab: "d" });
  expect(drawn(inFront.layout)).toBe("[a] b | c [new]");
  const behind = open(TWO, { in: "place_of", tab: "c" });
  expect(drawn(behind.layout)).toBe("[a] b | new [d]");
});

test("an empty area has nothing to split, so the first one gets all of it", () => {
  const none = pane("p", "");
  const first = open(none, { in: "split", stack: "p", side: "right" });
  expect(first.layout).toEqual(pane("p", "new"));
});

const AREA = { x: 0, y: 0, width: 1000, height: 600 };
const show = (how: { filled?: string; isNarrow?: boolean; inUse?: string }) =>
  shownPanes(
    TWO,
    {
      inUse: how.inUse ?? "p",
      filled: how.filled,
      isNarrow: how.isNarrow ?? false,
    },
    AREA,
  );

test("narrow_window_one_stack: all tabs in one row, with the one in use in front", () => {
  const { panes, dividers } = show({ isNarrow: true, inUse: "q" });
  expect(dividers).toEqual([]);
  expect(panes).toHaveLength(1);
  expect(panes[0]).toMatchObject({ rect: AREA, stack: { active: "d" } });
  expect(panes[0]?.stack.tabs).toEqual(tabsOf(TWO));
  // Nothing of it is in the arrangement.
  expect(show({}).panes.map(({ stack }) => stack)).toEqual(stacksOf(TWO));
});

test("resize_and_fill: one pane fills the area, and it is the one in use", () => {
  const { panes, dividers } = show({ filled: "p", inUse: "q" });
  expect(dividers).toEqual([]);
  expect(panes).toEqual([{ stack: stackOf(TWO, "q"), rect: AREA }]);
});
