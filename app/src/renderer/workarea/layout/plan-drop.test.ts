import { readFileSync } from "node:fs";
import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutStack,
  type LayoutTab,
} from "@goober/protocol";
import { describe, expect, test } from "vitest";
import {
  anyLayout,
  counted,
  countedIds,
  everyMove,
  seeded,
} from "../testing/layouts.ts";
import {
  equalise,
  paneTowards,
  placePanes,
  type Rect,
  withRatio,
} from "./panes.ts";
import {
  closePane,
  type Move,
  type Plan,
  planDrop,
  spotsFor,
  stepInRow,
} from "./plan-drop.ts";
import {
  along,
  depthOf,
  shapeOf,
  splitOf,
  stackOf,
  stacksOf,
  stackWith,
  tabsOf,
  thingOf,
} from "./tree.ts";

const AREA: Rect = { x: 0, y: 0, width: 1139, height: 835 };
const IDS = { split: "new split", stack: "new pane" };

const tab = (id: string): LayoutTab => ({
  id,
  kind: "terminal",
  ref: id,
  flags: null,
});
/** `"a b*"` is a pane with two tabs that shows the second one. */
const pane = (id: string, tabs: string): LayoutNode => {
  const names = tabs.split(" ");
  const front = names.find((name) => name.endsWith("*")) ?? names[0];
  const clean = (name = "") => name.replace("*", "");
  return {
    stack: {
      id,
      tabs: names.map((name) => tab(clean(name))),
      active: clean(front),
    },
  };
};
const split = (
  id: string,
  direction: "row" | "column",
  a: LayoutNode,
  b: LayoutNode,
  ratio = 0.5,
): LayoutNode => ({ split: { id, direction, ratio, a, b } });

const plan = (layout: LayoutNode, move: Omit<Move, "ids">): Plan => {
  const found = planDrop(layout, { ...move, ids: IDS }, AREA);
  if (found === undefined || "refused" in found) throw new Error("no plan");
  return found;
};

/** For a person who reads a failed test. */
const drawn = (node: LayoutNode): string => {
  if ("stack" in node) {
    const { tabs, active } = node.stack;
    return tabs.map(({ id }) => (id === active ? `${id}*` : id)).join(" ");
  }
  const { direction, a, b } = node.split;
  return `(${drawn(a)} ${direction === "row" ? "|" : "/"} ${drawn(b)})`;
};

describe("where a tab lands", () => {
  const two = split("s", "row", pane("p", "a b* c"), pane("q", "d"), 0.7);

  test("in the middle of a pane it comes last and is in front", () => {
    const { layout } = plan(two, {
      what: { tab: "b" },
      to: { at: "middle", stack: "q" },
    });
    expect(drawn(layout)).toBe("(a c* | d b*)");
    // The pane that gave it away is as large as it was.
    expect(splitOf(layout, "s")?.ratio).toBe(0.7);
  });

  test("between two tabs, in its own row and in another one", () => {
    const first = { at: "tab", stack: "p", before: "a" } as const;
    expect(drawn(plan(two, { what: { tab: "c" }, to: first }).layout)).toBe(
      "(c* a b | d*)",
    );
    expect(drawn(plan(two, { what: { tab: "d" }, to: first }).layout)).toBe(
      "d* a b c",
    );
  });

  test("at an edge the pane gives up half of its room", () => {
    const { layout, panes } = plan(two, {
      what: { tab: "a" },
      to: { at: "edge", stack: "q", side: "bottom" },
    });
    expect(drawn(layout)).toBe("(b* c | (d* / a*))");
    expect(panes.get("p")).toEqual(placePanes(two, AREA).panes.get("p"));
    expect(panes.get("q")?.height).toBe(417);
    expect(panes.get("new pane")).toMatchObject({ y: 418, height: 417 });
  });

  test("along a side of the area it gets as much as the others there", () => {
    const { layout, panes } = plan(two, {
      what: { tab: "a" },
      to: { at: "outside", side: "left" },
    });
    expect(drawn(layout)).toBe("(a* | (b* c | d*))");
    expect(panes.get("new pane")?.width).toBe(379);
  });

  test("a pane goes with all its tabs, and stays the same pane", () => {
    const { layout } = plan(two, {
      what: { stack: "p" },
      to: { at: "edge", stack: "q", side: "right" },
    });
    expect(drawn(layout)).toBe("(d* | a b* c)");
    expect(stackOf(layout, "p")?.tabs).toHaveLength(3);
    const all = plan(two, {
      what: { stack: "p" },
      to: { at: "middle", stack: "q" },
    });
    expect(drawn(all.layout)).toBe("d a b* c");
  });

  test("a move that makes no difference is none", () => {
    const row = split(
      "s",
      "row",
      pane("p", "a"),
      split("t", "row", pane("q", "b"), pane("r", "c d")),
    );
    const none: Omit<Move, "ids">[] = [
      { what: { tab: "a" }, to: { at: "middle", stack: "p" } },
      { what: { tab: "a" }, to: { at: "edge", stack: "p", side: "left" } },
      // It is there already, though in another part of the tree.
      { what: { tab: "a" }, to: { at: "edge", stack: "q", side: "left" } },
      { what: { tab: "b" }, to: { at: "edge", stack: "p", side: "right" } },
      { what: { stack: "p" }, to: { at: "outside", side: "left" } },
      { what: { tab: "c" }, to: { at: "tab", stack: "r", before: "d" } },
      { what: { tab: "c" }, to: { at: "tab", stack: "r", before: "c" } },
      { what: { tab: "d" }, to: { at: "tab", stack: "r", before: null } },
      { what: { tab: "d" }, to: { at: "middle", stack: "r" } },
      { what: { stack: "r" }, to: { at: "middle", stack: "r" } },
      // Something that was closed meanwhile.
      { what: { tab: "gone" }, to: { at: "middle", stack: "p" } },
      { what: { tab: "a" }, to: { at: "middle", stack: "gone" } },
    ];
    for (const move of none)
      expect(planDrop(row, { ...move, ids: IDS })).toBeUndefined();
    const only = pane("p", "a b");
    const move = { what: { stack: "p" }, ids: IDS } as const;
    const to = { at: "outside", side: "left" } as const;
    expect(planDrop(only, { ...move, to })).toBeUndefined();
  });

  test("too deep is refused by the name that the engine has for it", () => {
    let deep = pane("p0", "a0 b0");
    for (let at = 1; at < LAYOUT_LIMITS.depth; at++)
      deep = split(
        `s${at}`,
        at % 2 ? "row" : "column",
        pane(`p${at}`, `a${at}`),
        deep,
      );
    expect(depthOf(deep)).toBe(LAYOUT_LIMITS.depth);
    const move = { what: { tab: "a0" }, ids: IDS } as const;
    const to = { at: "edge", stack: "p0", side: "left" } as const;
    expect(planDrop(deep, { ...move, to })).toEqual({
      refused: "layout_too_deep",
    });
    const { spots, refused } = spotsFor(deep, { tab: "a0" }, IDS);
    expect(refused).toBe("layout_too_deep");
    expect(spots).toContainEqual({ at: "middle", stack: "p3" });
  });
});

/** The panes and the lines between them, which have to fill all of it. */
const filled = ({ panes, dividers }: Plan): number =>
  [...panes.values(), ...dividers.map(({ line }) => line)].reduce(
    (sum, { width, height }) => sum + width * height,
    0,
  );

const overlap = (one: Rect, other: Rect): boolean =>
  one.x < other.x + other.width &&
  other.x < one.x + one.width &&
  one.y < other.y + other.height &&
  other.y < one.y + one.height;

/** The others, in the order that they stand in and with what is around them. */
const othersThan = (layout: LayoutNode, gone: ReadonlySet<string>): string[] =>
  stacksOf(layout)
    .map(({ tabs }) =>
      tabs
        .filter(({ id }) => !gone.has(id))
        .map(thingOf)
        .join(" "),
    )
    .filter((names) => names !== "");

test("plan_drop_pure: 200 layouts, and every move in each of them", () => {
  let moves = 0;
  let changed = 0;
  let deep = 0;
  for (let seed = 1; seed <= 200; seed++) {
    const random = seeded(seed);
    const id = counted();
    // Most are small, because what goes wrong does so there too.
    const count = seed % 10 === 0 ? 48 : 1 + Math.floor(random() * 11);
    const layout = anyLayout(
      Array.from({ length: count }, () => tab(id())),
      random,
      id,
    );
    const before = JSON.stringify(layout);
    const all = tabsOf(layout);
    const things = all.map(thingOf).sort().join();
    const ids = countedIds(id);
    for (const move of everyMove(layout, ids)) {
      // All of them for the small ones, and some of the thousands of a large one.
      if (count === 48 && random() > 0.05) continue;
      moves += 1;
      const found = planDrop(layout, move, AREA);
      if (found === undefined) continue;
      if ("refused" in found) {
        deep += 1;
        continue;
      }
      changed += 1;
      const next = found.layout;
      // The same tabs, each once, in panes that all have some.
      const now = tabsOf(next);
      if (now.map(thingOf).sort().join() !== things) throw new Error(before);
      const names = [
        ...now.map(({ id }) => id),
        ...stacksOf(next).map(({ id }) => id),
        ...found.dividers.map(({ id }) => id),
      ];
      if (new Set(names).size !== names.length) throw new Error(before);
      for (const { tabs, active } of stacksOf(next))
        if (!tabs.some(({ id }) => id === active)) throw new Error(before);
      if (depthOf(next) > LAYOUT_LIMITS.depth) throw new Error(before);

      // Nothing but what was moved is somewhere else.
      const { what, to } = move;
      const moved = new Set(
        "tab" in what
          ? [what.tab]
          : stackOf(layout, what.stack)?.tabs.map(({ id }) => id),
      );
      const [first = ""] = moved;
      if (
        othersThan(next, moved).join("|") !==
        othersThan(layout, moved).join("|")
      )
        throw new Error(`${before}\n${JSON.stringify(move)}`);
      // And it is where it should be, in front.
      const pane = stackWith(next, first) as LayoutStack;
      if (!moved.has(pane.active ?? "")) throw new Error(before);
      if ("stack" in to && to.at !== "edge" && pane.id !== to.stack)
        throw new Error(before);
      if (
        (to.at === "edge" || to.at === "outside") &&
        pane.tabs.length !== moved.size
      )
        throw new Error(before);

      if (filled(found) !== AREA.width * AREA.height) throw new Error(before);
      const rects = [...found.panes.values()];
      if (
        rects.some((one, at) =>
          rects.slice(at + 1).some((it) => overlap(one, it)),
        )
      )
        throw new Error(before);
    }
    expect(JSON.stringify(layout)).toBe(before);
  }
  expect(moves).toBeGreaterThan(20_000);
  expect(changed).toBeGreaterThan(moves / 2);
  expect(deep).toBeGreaterThan(0);
});

test("plan_drop_pure: it cannot ask the window, the engine or a clock", () => {
  for (const file of [
    "plan-drop.ts",
    "panes.ts",
    "tree.ts",
    "open.ts",
    "tab-row.ts",
  ]) {
    const source = readFileSync(new URL(file, import.meta.url), "utf8");
    const from = [...source.matchAll(/from "([^"]+)"/g)].map((it) => it[1]);
    for (const name of from)
      expect(name).toMatch(/^(@goober\/protocol|\.\/[\w-]+\.ts)$/);
    expect(source).not.toMatch(
      /\b(window|document|Date|performance|Math\.random|crypto|fetch|setTimeout)\b\s*[.(]/,
    );
  }
});

test("one place further in its row, as far as there is one", () => {
  const row = pane("p", "a b c");
  expect(stepInRow(row, "a", -1)).toBeUndefined();
  expect(stepInRow(row, "c", 1)).toBeUndefined();
  const step = (id: string, by: -1 | 1) =>
    drawn(
      plan(row, { what: { tab: id }, to: stepInRow(row, id, by) as never })
        .layout,
    );
  expect(step("a", 1)).toBe("b a* c");
  expect(step("b", 1)).toBe("a c b*");
  expect(step("c", -1)).toBe("a c* b");
});

test("closing a pane gives its tabs to the one beside it, which shows what it did", () => {
  const three = split(
    "s",
    "row",
    pane("p", "a b"),
    split("t", "column", pane("q", "c d*"), pane("r", "e")),
  );
  const close = (id: string) => {
    const closed = closePane(three, id);
    return closed && [drawn(closed.layout), closed.into];
  };
  expect(close("p")).toEqual(["(c d* a b / e*)", "q"]);
  expect(close("q")).toEqual(["(a* b | e* c d)", "r"]);
  expect(close("r")).toEqual(["(a* b | c d* e)", "q"]);
  expect(closePane(pane("p", "a"), "p")).toBeUndefined();
});

describe("sizes", () => {
  const three = split(
    "s",
    "row",
    pane("p", "a"),
    split(
      "t",
      "row",
      pane("q", "b"),
      split("u", "column", pane("r", "c"), pane("v", "d"), 0.2),
      0.3,
    ),
    0.8,
  );

  test("a double click makes all panes of one line the same size", () => {
    for (const id of ["s", "t"]) {
      const { panes } = placePanes(equalise(three, id), AREA);
      const widths = ["p", "q", "r"].map((id) => panes.get(id)?.width ?? 0);
      expect(Math.max(...widths) - Math.min(...widths)).toBeLessThan(2);
      // What stands above each other is none of its business.
      expect(splitOf(equalise(three, id), "u")?.ratio).toBe(0.2);
    }
    const down = equalise(three, "u");
    expect(splitOf(down, "u")?.ratio).toBe(0.5);
    expect(splitOf(down, "s")?.ratio).toBe(0.8);
    expect(equalise(equalise(three, "s"), "s")).toEqual(equalise(three, "s"));
    expect(along(three, "row")).toHaveLength(3);
  });

  test("a line stays within what the engine takes", () => {
    expect(splitOf(withRatio(three, "s", 2), "s")?.ratio).toBe(0.95);
    expect(splitOf(withRatio(three, "s", -1), "s")?.ratio).toBe(0.05);
    expect(splitOf(withRatio(three, "s", 0.123_456), "s")?.ratio).toBe(0.1235);
    expect(withRatio(three, "s", 0.8)).toBe(three);
  });

  test("the pane on each side", () => {
    const { panes } = placePanes(three, AREA);
    expect(paneTowards(panes, "p", "right")).toBe("q");
    // The one that has more of the side.
    expect(paneTowards(panes, "q", "right")).toBe("v");
    expect(paneTowards(panes, "v", "top")).toBe("r");
    expect(paneTowards(panes, "v", "left")).toBe("q");
    expect(paneTowards(panes, "p", "left")).toBeUndefined();
    expect(paneTowards(panes, "p", "bottom")).toBeUndefined();
  });

  test("an area without any room has panes all the same", () => {
    const { panes } = placePanes(three, { x: 0, y: 0, width: 0, height: 0 });
    expect([...panes.values()].every(({ width }) => width === 0)).toBe(true);
    expect(shapeOf(three)).toBe("row[(a)(b)column[(c)(d)]]");
  });
});
