import { readFileSync } from "node:fs";
import type { LayoutNode, LayoutTab } from "@goober/protocol";
import { describe, expect, test } from "vitest";
import { placePanes, type Rect } from "../layout/panes.ts";
import { type Moved, planDrop, type Spot } from "../layout/plan-drop.ts";
import { shownPanes } from "../layout/shown.ts";
import {
  frontOf,
  shapeOf,
  stackOf,
  stacksOf,
  stackWith,
  tabsOf,
} from "../layout/tree.ts";
import {
  anyLayout,
  counted,
  countedIds,
  everyMove,
  seeded,
} from "../testing/layouts.ts";
import {
  type Ground,
  isSameSpot,
  nextSpot,
  type Point,
  panesAfter,
  planFor,
  sidesFor,
  spotAt,
  staysInRow,
} from "./places.ts";

const ROOM: Rect = { x: 0, y: 0, width: 1139, height: 835 };
const ROW = 40;
const IDS = { split: "new split", stack: "new pane" };

const tab = (id: string): LayoutTab => ({
  id,
  kind: "terminal",
  ref: id,
  flags: null,
});
const pane = (id: string, tabs: string): LayoutNode => {
  const all = tabs.split(" ").map(tab);
  return { stack: { id, tabs: all, active: all[0]?.id ?? null } };
};
const split = (
  id: string,
  direction: "row" | "column",
  a: LayoutNode,
  b: LayoutNode,
  ratio = 0.5,
): LayoutNode => ({ split: { id, direction, ratio, a, b } });

/** As the page has it, with every tab as wide as the others. */
const groundOf = (layout: LayoutNode, change: Partial<Ground> = {}): Ground => {
  const { panes } = placePanes(layout, ROOM);
  return {
    room: ROOM,
    // There is something on every side of the area.
    window: { x: -300, y: -50, width: 1800, height: 960 },
    row: ROW,
    isFilled: false,
    panes: stacksOf(layout).map(({ id, tabs }) => {
      const rect = panes.get(id) as Rect;
      const marks = tabs.map(({ id }, at) => ({
        id,
        start: rect.x + 6 + 100 * at,
        width: 100,
      }));
      return { id, rect, tabs: marks };
    }),
    ...change,
  };
};

/** Three panes: a large one, and two above each other beside it. */
const three = split(
  "s",
  "row",
  pane("p", "a b c"),
  split("t", "column", pane("q", "d e"), pane("r", "f")),
);

describe("the place at a point", () => {
  const ground = groundOf(three);
  const at = (x: number, y: number, what: Moved = { tab: "f" }) =>
    spotAt(ground, what, { x, y });

  test("each part of a pane, and every side of the area", () => {
    const edge = (stack: string, side: string) => ({ at: "edge", stack, side });
    expect(at(280, 400)).toEqual({ at: "middle", stack: "p" });
    expect(at(60, 400)).toEqual(edge("p", "left"));
    expect(at(530, 400)).toEqual(edge("p", "right"));
    expect(at(280, 60)).toEqual(edge("p", "top"));
    expect(at(280, 790)).toEqual(edge("p", "bottom"));
    expect(at(850, 230)).toEqual({ at: "middle", stack: "q" });
    // Down the middle, from one pane to the next.
    expect(at(850, 400)).toEqual(edge("q", "bottom"));
    expect(at(850, 480)).toEqual(edge("r", "top"));

    expect(at(5, 400)).toEqual({ at: "outside", side: "left" });
    expect(at(1130, 400)).toEqual({ at: "outside", side: "right" });
    expect(at(280, 830)).toEqual({ at: "outside", side: "bottom" });
    expect(at(280, 4)).toEqual({ at: "outside", side: "top" });
    // The row of the lower pane begins at the middle of this side.
    expect(at(1130, 430)).toEqual({ at: "outside", side: "right" });
    expect(at(1130, 30)).toEqual({ at: "outside", side: "right" });
    // A quick hand goes a little further than the side.
    expect(at(-10, 400)).toEqual({ at: "outside", side: "left" });
    expect(at(280, -10)).toEqual({ at: "outside", side: "top" });
    expect(at(280, 845)).toEqual({ at: "outside", side: "bottom" });
  });

  test("the corner of a pane belongs to the nearer edge", () => {
    expect(at(40, 150)).toMatchObject({ side: "left" });
    expect(at(140, 60)).toMatchObject({ side: "top" });
  });

  test("away from the area there is none, and none outside of the window", () => {
    expect(at(-40, 400)).toBeUndefined();
    expect(at(280, 870)).toBeUndefined();
    const atTheEdge = groundOf(three, {
      window: { x: -300, y: -50, width: 300 + ROOM.width, height: 960 },
    });
    const right = { x: ROOM.width + 3, y: 400 };
    expect(spotAt(ground, { tab: "f" }, right)).toMatchObject({
      side: "right",
    });
    expect(spotAt(atTheEdge, { tab: "f" }, right)).toBeUndefined();
  });

  test("between two tabs, by the middle of each", () => {
    const row = (x: number, what?: Moved) => at(x, 25, what);
    const before = (id: string | null, stack = "p") => ({
      at: "tab",
      stack,
      before: id,
    });
    expect(row(40)).toEqual(before("a"));
    expect(row(70)).toEqual(before("b"));
    expect(row(240)).toEqual(before("c"));
    expect(row(300)).toEqual(before(null));
    // At the very start of the first row it is not the side of the area.
    expect(row(3)).toEqual(before("a"));
    // The one that is dragged is no neighbor of itself.
    expect(row(140, { tab: "b" })).toEqual(before("c"));
    expect(row(110, { tab: "b" })).toEqual(before("c"));
    expect(at(620, 440, { tab: "a" })).toEqual(before("f", "r"));
  });

  test("one pane has edges, and they reach a little beyond it", () => {
    const one = groundOf(pane("p", "a b"));
    const find = (x: number, y: number) => spotAt(one, { tab: "a" }, { x, y });
    expect(find(3, 400)).toEqual({ at: "edge", stack: "p", side: "left" });
    expect(find(-10, 400)).toEqual({ at: "edge", stack: "p", side: "left" });
    expect(find(500, 4)).toEqual({ at: "tab", stack: "p", before: null });
    expect(find(500, -10)).toEqual({ at: "tab", stack: "p", before: null });
  });

  test("where one pane fills the area only its row is a place", () => {
    const layout = pane("p", "a b c");
    const filled = groundOf(layout, { isFilled: true });
    const find = (x: number, y: number) =>
      spotAt(filled, { tab: "a" }, { x, y });
    expect(find(240, 20)).toEqual({ at: "tab", stack: "p", before: "c" });
    expect(find(240, 300)).toBeUndefined();
    expect(find(5, 300)).toBeUndefined();
  });
});

describe("a border", () => {
  const ground = groundOf(three);
  /** The places that a hand shows on its way. */
  const along = (points: readonly Point[]): (Spot | undefined)[] => {
    const seen: (Spot | undefined)[] = [];
    let now: Spot | undefined;
    for (const point of points) {
      now = nextSpot(ground, { tab: "f" }, point, now);
      if (seen.length === 0 || !isSameSpot(seen.at(-1), now)) seen.push(now);
    }
    return seen;
  };

  test("a hand that rests on one shows one place", () => {
    const random = seeded(7);
    // Every border that a line across the area comes to.
    for (const y of [30, 60, 300, 420, 700]) {
      for (let x = 1; x < ROOM.width - 1; x++) {
        const here = spotAt(ground, { tab: "f" }, { x, y });
        const next = spotAt(ground, { tab: "f" }, { x: x + 1, y });
        if (isSameSpot(here, next)) continue;
        const by = y < ROW ? 2 : 4;
        const shaking = Array.from({ length: 30 }, () => ({
          x: x + Math.round((random() * 2 - 1) * by),
          y: y + Math.round(random() * 2 - 1),
        }));
        expect(along(shaking), `${x} ${y}`).toHaveLength(1);
      }
    }
  });

  test("past it the next place comes, also on the way back", () => {
    const right = { x: 530, y: 300 };
    const far = { x: 640, y: 300 };
    expect(along([right, { x: 575, y: 300 }])).toHaveLength(1);
    expect(along([right, far, right])).toEqual([
      { at: "edge", stack: "p", side: "right" },
      { at: "edge", stack: "q", side: "left" },
      { at: "edge", stack: "p", side: "right" },
    ]);
  });

  test("the middle of a row is a place in it, from wherever a hand comes", () => {
    const middle = { x: 300, y: ROW / 2 };
    const row = { at: "tab", stack: "p", before: null };
    for (const y of [4, 60, 400])
      expect(along([{ x: 300, y }, middle]).at(-1), `${y}`).toEqual(row);
    // So is what is above it, for a hand that comes from the row.
    expect(along([middle, { x: 300, y: 6 }]).at(-1)).toEqual({
      at: "outside",
      side: "top",
    });
  });

  test("whoever leaves the window has no place at once", () => {
    const small = groundOf(three, { window: ROOM });
    const side = nextSpot(
      small,
      { tab: "f" },
      { x: 1136, y: 300 },
      { at: "outside", side: "right" },
    );
    expect(side).toEqual({ at: "outside", side: "right" });
    const gone = { x: ROOM.width, y: 300 };
    expect(nextSpot(small, { tab: "f" }, gone, side)).toBeUndefined();
  });
});

/** Let go of something at a point, as the page does. */
const drop = (layout: LayoutNode, what: Moved, at: Point): LayoutNode => {
  const to = spotAt(groundOf(layout), what, at);
  if (to === undefined) return layout;
  const plan = planFor(layout, { what, to, ids: countedIds(ids) }, ROOM);
  return typeof plan === "string" ? layout : plan.layout;
};
const ids = counted("9");

describe("letting go", () => {
  test("drag_places: one large on the left and two on the right, in two drags", () => {
    const one = pane("p", "a b c d");
    const two = drop(one, { tab: "b" }, { x: ROOM.width - 20, y: 500 });
    expect(shapeOf(two)).toBe("row[(a c d)(b)]");
    const right = stacksOf(two)[1]?.id ?? "";
    const rect = placePanes(two, ROOM).panes.get(right) as Rect;
    const below = { x: rect.x + rect.width / 2, y: ROOM.height - 40 };
    const shape = drop(two, { tab: "c" }, below);
    expect(shapeOf(shape)).toBe("row[(a d)column[(b)(c)]]");
  });

  test("no_drop_where_nothing_changes: a place that is no other one", () => {
    const at = (what: Moved, to: Spot) =>
      planFor(three, { what, to, ids: IDS }, ROOM);
    for (const [what, to] of [
      [{ tab: "a" }, { at: "middle", stack: "p" }],
      [{ tab: "b" }, { at: "tab", stack: "p", before: "c" }],
      [{ tab: "f" }, { at: "edge", stack: "r", side: "left" }],
      [{ tab: "f" }, { at: "edge", stack: "q", side: "bottom" }],
      [{ stack: "p" }, { at: "outside", side: "left" }],
      [{ stack: "p" }, { at: "tab", stack: "p", before: "b" }],
    ] as const)
      expect(at(what, to), JSON.stringify([what, to])).toBe("no_change");
  });

  test("nobody gets a pane that is too small to read", () => {
    let layout = three;
    // Down the right side, until there is no room left.
    for (const id of ["a", "b"]) {
      const last = stacksOf(layout).at(-1)?.id as string;
      const to: Spot = { at: "edge", stack: last, side: "bottom" };
      const move = { what: { tab: id }, to, ids: countedIds(ids) };
      const plan = planFor(layout, move, ROOM);
      expect(typeof plan, id).toBe(id === "a" ? "object" : "string");
      if (typeof plan !== "string") layout = plan.layout;
      else expect(plan).toBe("too_small");
    }
    // One that is that small already is no reason, as long as it stays as it is.
    const small = { ...ROOM, height: 200 };
    const to: Spot = { at: "middle", stack: "r" };
    expect(
      typeof planFor(three, { what: { tab: "a" }, to, ids: IDS }, small),
    ).toBe("object");
  });

  test("only the sides that make a difference are shown", () => {
    const sides = (layout: LayoutNode, what: Moved) =>
      sidesFor(layout, { what, ids: IDS }, ROOM);
    expect(sides(three, { tab: "a" })).toHaveLength(4);
    expect(sides(three, { stack: "p" })).toEqual(["right", "top", "bottom"]);
    expect(sides(pane("p", "a b"), { tab: "a" })).toEqual([]);
  });

  test("in its own row it stays with the others", () => {
    const to: Spot = { at: "tab", stack: "p", before: "a" };
    expect(staysInRow(three, { what: { tab: "c" }, to })).toBe(true);
    expect(staysInRow(three, { what: { tab: "d" }, to })).toBe(false);
    expect(staysInRow(three, { what: { stack: "p" }, to })).toBe(false);
  });
});

test("drag_places: 200 layouts, and every place that is found leads where planDrop says", () => {
  const kinds = new Set<string>();
  for (let seed = 1; seed <= 200; seed++) {
    const random = seeded(seed);
    const id = counted();
    const count = 1 + Math.floor(random() * 12);
    const layout = anyLayout(
      Array.from({ length: count }, () => tab(id())),
      random,
      id,
    );
    const ground = groundOf(layout);
    const made = countedIds(id);
    const known = new Set(
      [...everyMove(layout, made)].map(({ what, to }) =>
        JSON.stringify([what, to]),
      ),
    );
    const all = tabsOf(layout);
    for (let point = 0; point < 40; point++) {
      const at = { x: random() * ROOM.width, y: random() * ROOM.height };
      const stacks = stacksOf(layout);
      const stack = stacks[Math.floor(random() * stacks.length)]?.id as string;
      const one = all[Math.floor(random() * all.length)]?.id as string;
      const what: Moved = random() < 0.5 ? { stack } : { tab: one };
      const to = spotAt(ground, what, at);
      // Inside of the area every point is one of the places that there are.
      expect(known).toContain(JSON.stringify([what, to]));
      const move = { what, to: to as Spot, ids: made };
      const plan = planFor(layout, move, ROOM);
      if (typeof plan === "string") continue;
      expect(plan).toEqual(planDrop(layout, move, ROOM));
      kinds.add(`${"tab" in what ? "tab" : "pane"} ${to?.at}`);
      // What was dragged is in front where it lands.
      const front = "tab" in what ? what.tab : stackOf(layout, stack)?.active;
      expect(
        stacksOf(plan.layout).some((it) => frontOf(it)?.id === front),
      ).toBe(true);
    }
  }
  expect([...kinds].sort()).toEqual([
    "pane edge",
    "pane middle",
    "pane outside",
    "pane tab",
    "tab edge",
    "tab middle",
    "tab outside",
    "tab tab",
  ]);
});

test("preview_equals_stored: 200 layouts, and what is drawn is what is shown then", () => {
  let moves = 0;
  for (let seed = 1; seed <= 200; seed++) {
    const random = seeded(seed);
    const id = counted();
    const count = 1 + Math.floor(random() * 7);
    const layout = anyLayout(
      Array.from({ length: count }, () => tab(id())),
      random,
      id,
    );
    const isFilled = random() < 0.2;
    for (const move of everyMove(layout, countedIds(id))) {
      const plan = planFor(layout, move, ROOM);
      if (typeof plan === "string") continue;
      const drawn = panesAfter({ layout, room: ROOM, isFilled }, move, plan);
      // As the area shows it once it has been stored and read again.
      const stored: LayoutNode = JSON.parse(JSON.stringify(plan.layout));
      const front =
        "tab" in move.what
          ? move.what.tab
          : (stackOf(layout, move.what.stack)?.active as string);
      const inUse = stackWith(stored, front)?.id as string;
      const filled = isFilled && staysInRow(layout, move) ? inUse : undefined;
      const how = { inUse, filled, isNarrow: false };
      expect(drawn).toEqual(shownPanes(stored, how, ROOM).panes);
      moves += 1;
    }
  }
  expect(moves).toBeGreaterThan(10_000);
});

test("it cannot ask the window, the engine or a clock", () => {
  const source = readFileSync(new URL("places.ts", import.meta.url), "utf8");
  const from = [...source.matchAll(/from "([^"]+)"/g)].map((it) => it[1]);
  for (const name of from)
    expect(name).toMatch(/^(@goober\/protocol|\.\.\/layout\/[\w-]+\.ts)$/);
  expect(source).not.toMatch(
    /\b(document|Date|performance|Math\.random|crypto|fetch|setTimeout)\b\s*[.(]/,
  );
});
