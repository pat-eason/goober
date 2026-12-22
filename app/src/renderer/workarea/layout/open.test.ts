import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutTab,
} from "@goober/protocol";
import { expect, test } from "vitest";
import { counted, countedIds } from "../testing/layouts.ts";
import { keepFile, openIn, type Where } from "./open.ts";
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

/** A file as it is asked for: `diff` or `whole`, and only to look or to keep. */
const file = (
  ref: string,
  keep: boolean,
  view: "diff" | "whole" = "whole",
): LayoutTab => ({
  id: `new-${ref}`,
  kind: "file",
  ref,
  flags: { folder: "f", preview: !keep, view },
});
const files = (layout: LayoutNode) =>
  stacksOf(layout)
    .map(({ tabs, active }) =>
      tabs
        .map(({ id, kind, ref, flags }) => {
          const name = kind === "file" ? ref : id;
          const how = flags && ` ${flags.preview ? "look" : "keep"}`;
          const all = `${name}${how ?? ""}${flags?.view === "diff" ? " diff" : ""}`;
          return id === active ? `[${all}]` : all;
        })
        .join(", "),
    )
    .join(" | ");
const look = (
  layout: LayoutNode,
  tab: LayoutTab,
  stack = "q",
  in_: "pane" | "split" = "pane",
) => {
  const where: Where =
    in_ === "pane" ? { in: in_, stack } : { in: in_, stack, side: "right" };
  const made = openIn(layout, tab, where, ids);
  if ("refused" in made) throw new Error(made.refused);
  return made;
};

test("file_opens_as_preview_tab: the next one takes its place, wherever that is", () => {
  const one = look(TWO, file("x", false));
  expect(files(one.layout)).toBe("[a], b | c, d, [x look]");
  // The user is in the other pane now. There is still one, and it is the same.
  const two = look(one.layout, file("y", false), "p");
  expect(files(two.layout)).toBe("[a], b | c, d, [y look]");
  expect(two).toMatchObject({ stack: "q", tab: { id: "new-x", ref: "y" } });
  // Also when a pane of its own was asked for.
  const three = look(two.layout, file("z", false), "p", "split");
  expect(files(three.layout)).toBe("[a], b | c, d, [z look]");
});

test("file_opens_as_preview_tab: one that is kept stays, and none is there twice", () => {
  const { layout: one } = look(TWO, file("x", false));
  const { layout: kept } = look(one, file("x", true));
  expect(files(kept)).toBe("[a], b | c, d, [x keep]");
  const { layout: two } = look(kept, file("y", false));
  expect(files(two)).toBe("[a], b | c, d, x keep, [y look]");
  // To look at it again doesn't give it away.
  const again = look(two, file("x", false), "p");
  expect(files(again.layout)).toBe("[a], b | c, d, [x keep], y look");
  // Another view is no other tab.
  const { layout: turned } = look(again.layout, file("y", false, "diff"));
  expect(files(turned)).toBe("[a], b | c, d, x keep, [y look diff]");
  // A double click keeps one, whether or not its first half has shown it yet.
  const { layout: kept2 } = look(turned, file("z", true), "p");
  expect(files(kept2)).toBe("[a], b | c, d, x keep, [z keep]");
  const { layout: shown } = look(turned, file("z", false), "p");
  expect(files(look(shown, file("z", true)).layout)).toBe(files(kept2));
  // Without a preview the next one is a tab of its own, where the user is.
  const { layout: more } = look(kept2, file("y", false), "p");
  expect(files(more)).toBe("a, b, [y look] | c, d, x keep, [z keep]");
  // Nothing is new, so nothing has to be stored.
  expect(look(more, file("y", false)).layout).toBe(more);
});

test("file_opens_as_preview_tab: its tab can keep it, and nothing else moves", () => {
  const { layout, tab } = look(TWO, file("x", false));
  const other = look(layout, file("y", false), "p");
  const stays = keepFile(layout, tab);
  expect(files(stays)).toBe("[a], b | c, d, [x keep]");
  expect(keepFile(stays, tab)).toBe(stays);
  // Another file is there by now. Nobody has asked for that one to stay.
  expect(keepFile(other.layout, tab)).toBe(other.layout);
  expect(keepFile(TWO, tab)).toBe(TWO);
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
