import type { LayoutNode, LayoutTab, WorkLayout } from "@goober/protocol";
import { beforeEach, describe, expect, test, vi } from "vitest";
import type { LayoutEngine } from "../data/area.ts";
import { withRatio } from "../layout/panes.ts";
import type { Move, Spot } from "../layout/plan-drop.ts";
import {
  changeStacks,
  shapeOf,
  showTab,
  stacksOf,
  stackWith,
  tabsOf,
  withoutTab,
} from "../layout/tree.ts";
import {
  anyLayout,
  counted,
  countedIds,
  everyMove,
  seeded,
} from "../testing/layouts.ts";
import { planFor } from "./places.ts";
import { takeBack } from "./take-back.ts";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { Area } = await import("../data/area.ts");
const { canUndo, lastMove, makeMove, undoMove } = await import("./moves.ts");

const ROOM = { x: 0, y: 0, width: 4000, height: 3000 };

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
const START: LayoutNode = {
  split: {
    id: "s",
    direction: "row",
    ratio: 0.3,
    a: pane("p", "a b c"),
    b: pane("q", "d"),
  },
};

/** Keeps one layout as the engine does, and has a list of what it was sent. */
class Engine implements LayoutEngine {
  now: WorkLayout;
  readonly sent: LayoutNode[] = [];
  /** Runs once, before the next one is looked at. */
  before: (() => void) | undefined;

  constructor(layout: LayoutNode) {
    this.now = { place: "home", version: 1, layout, drawer: null, files: [] };
  }

  async get(): Promise<WorkLayout> {
    await null;
    return this.now;
  }

  async set(_: unknown, layout: LayoutNode, base: number): Promise<WorkLayout> {
    await null;
    const { before } = this;
    this.before = undefined;
    before?.();
    if (base !== this.now.version)
      throw Object.assign(new Error(), { code: "layout_stale" });
    this.sent.push(layout);
    return this.store(layout);
  }

  /** Also what another window does. */
  store(layout: LayoutNode): WorkLayout {
    const stored: LayoutNode = JSON.parse(JSON.stringify(layout));
    this.now = { ...this.now, layout: stored, version: this.now.version + 1 };
    return this.now;
  }
}

async function open(layout = START) {
  const engine = new Engine(layout);
  const area = new Area("home", engine);
  area.watch(() => {});
  area.refresh();
  await new Promise((resolve) => setTimeout(resolve));
  expect(area.state().layout).toEqual(layout);
  return { engine, area };
}

const right: Spot = { at: "outside", side: "right" };
const below: Spot = { at: "edge", stack: "q", side: "bottom" };
const id = counted("9");
const moveOf = (one: string, to: Spot): Move => ({
  what: { tab: one },
  to,
  ids: countedIds(id),
});

test("preview_equals_stored: the engine gets exactly what was shown", async () => {
  let moves = 0;
  for (let seed = 1; seed <= 200; seed++) {
    const random = seeded(seed);
    const id = counted();
    const count = 1 + Math.floor(random() * 5);
    const layout = anyLayout(
      Array.from({ length: count }, () => tab(id())),
      random,
      id,
    );
    const all = [...everyMove(layout, countedIds(id))];
    const { engine, area } = await open(layout);
    // One after the other from the same arrangement, a few of each layout.
    for (let turn = 0; turn < 6; turn++) {
      const move = all[Math.floor(random() * all.length)] as Move;
      const shown = planFor(layout, move, ROOM);
      // Neither the mouse nor the keys come to such a place.
      if (shown === "too_small") continue;
      const { sent } = engine;
      const before = sent.length;
      await makeMove(area, move)?.stored;
      if (typeof shown === "string") {
        expect(sent).toHaveLength(before);
        continue;
      }
      expect(sent).toHaveLength(before + 1);
      expect(sent.at(-1)).toEqual(shown.layout);
      expect(engine.now.layout).toEqual(shown.layout);
      const made = lastMove(area, 1000);
      if (made === undefined) throw new Error("it can't be undone");
      await undoMove(area, made);
      expect(engine.now.layout).toEqual(layout);
      moves += 1;
    }
  }
  expect(moves).toBeGreaterThan(400);
});

describe("undo_after_drop", () => {
  let engine: Engine;
  let area: InstanceType<typeof Area>;
  beforeEach(async () => {
    ({ engine, area } = await open());
  });

  test("everything is as before, also the pane in use and what filled the area", async () => {
    area.use("p");
    area.fill(true);
    const move = makeMove(area, moveOf("b", right));
    await move?.stored;
    expect(area.state().filled).toBeUndefined();
    area.use(stackWith(engine.now.layout, "b")?.id as string);
    const made = lastMove(area, 1000);
    expect(made).toBe(move?.made);
    await undoMove(area, made as NonNullable<typeof made>);
    expect(engine.now.layout).toEqual(START);
    expect(area.state()).toMatchObject({ inUse: "p", filled: "p" });
    // Once is enough.
    expect(lastMove(area, 1000)).toBeUndefined();
    await undoMove(area, made as NonNullable<typeof made>);
    expect(engine.sent).toHaveLength(2);
  });

  test("the last one first, and an older one takes the later ones along", async () => {
    const [one, two, three] = [
      makeMove(area, moveOf("b", right)),
      makeMove(area, moveOf("c", below)),
      makeMove(area, moveOf("a", right)),
    ];
    await Promise.all([one?.stored, two?.stored, three?.stored]);
    if (!one || !two || !three) throw new Error("they made a difference");
    expect(lastMove(area, 1000)).toBe(three.made);
    await undoMove(area, three.made);
    expect(engine.now.layout).toEqual(three.made.before);
    await undoMove(area, one.made);
    expect(engine.now.layout).toEqual(START);
    expect(canUndo(area, two.made)).toBe(false);
  });

  test("a move that the engine did not take can't be taken back", async () => {
    engine.before = () => engine.store(showTab(START, "b"));
    const move = makeMove(area, moveOf("b", right));
    await expect(move?.stored).rejects.toMatchObject({ code: "layout_stale" });
    expect(lastMove(area, 1000)).toBeUndefined();
    expect(area.state().layout).toEqual(engine.now.layout);
  });

  test("what makes no difference is no move", async () => {
    const move = makeMove(area, moveOf("d", right));
    await move?.stored;
    expect(engine.sent).toEqual([]);
    expect(lastMove(area, 1000)).toBeUndefined();
  });

  test("not once the panes were arranged in another way", async () => {
    const move = makeMove(area, moveOf("b", right));
    await move?.stored;
    if (!move) throw new Error("it made a difference");
    engine.store(START);
    area.heard(engine.now.version);
    await vi.waitFor(() => expect(area.state().layout).toEqual(START));
    const { version } = engine.now;
    await expect(undoMove(area, move.made)).rejects.toThrow(
      "arranged differently",
    );
    expect(engine.now.version).toBe(version);
    expect(lastMove(area, 1000)).toBeUndefined();
  });

  test("another window that is faster than the undo loses nothing", async () => {
    const move = makeMove(area, moveOf("b", right));
    await move?.stored;
    if (!move) throw new Error("it made a difference");
    engine.before = () => engine.store(withoutTab(engine.now.layout, "c"));
    await undoMove(area, move.made);
    expect(engine.now.layout).toEqual(withoutTab(START, "c"));

    const again = makeMove(area, moveOf("b", right));
    await again?.stored;
    if (!again) throw new Error("it made a difference");
    engine.before = () => engine.store(START);
    await expect(undoMove(area, again.made)).rejects.toThrow(
      "arranged differently",
    );
    expect(engine.now.layout).toEqual(START);
  });
});

describe("what has happened since stays", () => {
  const before = START;
  const after = (() => {
    const plan = planFor(before, moveOf("b", below), ROOM);
    if (typeof plan === "string") throw new Error(plan);
    return plan.layout;
  })();
  const back = (now: LayoutNode) => takeBack(now, { before, after });

  test("nothing: it is the one of before", () => {
    expect(back(after)).toEqual(before);
    expect(back(showTab(after, "c"))).toEqual(before);
  });

  test("a tab that was closed stays closed", () => {
    expect(back(withoutTab(after, "c"))).toEqual(withoutTab(before, "c"));
    expect(back(withoutTab(after, "b"))).toEqual(withoutTab(before, "b"));
    // With it a whole pane has gone.
    expect(back(withoutTab(after, "d"))).toEqual(withoutTab(before, "d"));
  });

  test("a new tab stays there, and in front if it is", () => {
    const add = (layout: LayoutNode, to: string) =>
      changeStacks(layout, (stack) =>
        stack.id === to
          ? { ...stack, tabs: [...stack.tabs, tab("new")], active: "new" }
          : stack,
      );
    expect(back(add(after, "p"))).toEqual(add(before, "p"));
    // The pane that it was opened in is gone, so it goes with its neighbor.
    const made = stackWith(after, "b")?.id as string;
    const now = back(add(after, made)) as LayoutNode;
    expect(stackWith(now, "new")).toMatchObject({ id: "p", active: "new" });
    expect(shapeOf(now)).toBe("row[(a b new c)(d)]");
  });

  test("a size that was changed stays", () => {
    const wider = withRatio(after, "s", 0.6);
    expect(back(wider)).toEqual(withRatio(before, "s", 0.6));
  });

  test("something that a tab has learned stays", () => {
    const flags = { folder: "docs", preview: true, view: "whole" as const };
    const change = (layout: LayoutNode) =>
      changeStacks(layout, (stack) => ({
        ...stack,
        tabs: stack.tabs.map((it) => (it.id === "a" ? { ...it, flags } : it)),
      }));
    expect(back(change(after))).toEqual(change(before));
  });

  test("another arrangement is left alone", () => {
    expect(back(before)).toBeUndefined();
    const plan = planFor(after, moveOf("a", right), ROOM);
    if (typeof plan === "string") throw new Error(plan);
    expect(back(plan.layout)).toBeUndefined();
  });

  test("no tab is ever lost or there twice", () => {
    for (let seed = 1; seed <= 300; seed++) {
      const random = seeded(seed);
      const id = counted();
      const layout = anyLayout(
        Array.from({ length: 2 + Math.floor(random() * 8) }, () => tab(id())),
        random,
        id,
      );
      const all = [...everyMove(layout, countedIds(id))];
      const move = all[Math.floor(random() * all.length)] as Move;
      const plan = planFor(layout, move, ROOM);
      if (typeof plan === "string") continue;
      let now = plan.layout;
      const tabs = tabsOf(now);
      const pick = tabs[Math.floor(random() * tabs.length)] as LayoutTab;
      if (tabs.length > 1 && random() < 0.5) now = withoutTab(now, pick.id);
      const stacks = stacksOf(now);
      const into = stacks[Math.floor(random() * stacks.length)]?.id;
      const extra = tab(id());
      now = changeStacks(now, (stack) =>
        stack.id === into
          ? { ...stack, tabs: [...stack.tabs, extra], active: extra.id }
          : stack,
      );
      const was = { before: layout, after: plan.layout };
      const result = takeBack(now, was);
      const idsOf = (layout: LayoutNode) =>
        tabsOf(layout)
          .map(({ id }) => id)
          .sort();
      if (result) expect(idsOf(result)).toEqual(idsOf(now));
    }
  });
});
