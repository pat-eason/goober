import {
  LAYOUT_LIMITS,
  type LayoutNode,
  type LayoutTab,
  type WorkLayout,
} from "@goober/protocol";
import { expect, test, vi } from "vitest";
import type { LayoutEngine } from "./data/area.ts";
import { stacksOf, tabFor } from "./layout/tree.ts";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", {
  goober: { onStatus: () => {}, onEvent: () => {}, onDelivery: () => {} },
});
const { Area } = await import("./data/area.ts");
const { checkRoom, openTab, planOpening, turnTab } = await import(
  "./open-tab.ts"
);

const tab = (id: string, kind: LayoutTab["kind"] = "terminal"): LayoutTab => ({
  id,
  kind,
  ref: id,
  flags: null,
});
const pane = (id: string, tabs: LayoutTab[]): LayoutNode => ({
  stack: { id, tabs, active: tabs[0]?.id ?? null },
});

async function start(layout: LayoutNode) {
  let now: WorkLayout = {
    place: "home",
    version: 1,
    layout,
    drawer: null,
    files: [],
  };
  const engine: LayoutEngine = {
    get: async () => now,
    async set(_place, layout) {
      now = { ...now, layout, version: now.version + 1 };
      return now;
    },
  };
  const area = new Area("home", engine);
  area.watch(() => {});
  area.refresh();
  await vi.waitFor(() => expect(area.state().layout).toBeDefined());
  area.use(stacksOf(layout)[0]?.id ?? "");
  return { area, stored: () => now.layout };
}

const TWO: LayoutNode = {
  split: {
    id: "s",
    direction: "row",
    ratio: 0.5,
    a: pane("p", [tab("a"), tab("plan", "plan")]),
    b: pane("q", [tab("b")]),
  },
};
const fronts = (layout: LayoutNode) =>
  stacksOf(layout).map(({ tabs, active }) => {
    const front = tabs.find(({ id }) => id === active);
    return `${front?.ref} of ${tabs.length}`;
  });

test("open_tab_places: in the pane in use, and the user is taken there", async () => {
  const { area, stored } = await start(TWO);
  await openTab("file", "f", "pane_in_use", { area });
  expect(fronts(stored())).toEqual(["f of 3", "b of 1"]);
  expect(area.state()).toMatchObject({ inUse: "p", turned: { "file/f": 1 } });
  // It is open, so it comes to the front, and there is still one.
  await openTab("terminal", "b", "pane_in_use", { area });
  expect(fronts(stored())).toEqual(["f of 3", "b of 1"]);
  expect(area.state()).toMatchObject({ inUse: "q" });
});

test("open_tab_places: beside a tab it takes nothing from whoever is typing", async () => {
  const { area, stored } = await start(TWO);
  await openTab("coding_run", "r", { beside: "plan" }, { area });
  // Another pane is there already, and what it shows stays.
  expect(fronts(stored())).toEqual(["a of 2", "b of 2"]);
  expect(area.state()).toMatchObject({ inUse: "p", turned: {} });
});

test("open_tab_places: in a narrow window what opens beside is shown", async () => {
  const { area, stored } = await start(TWO);
  area.setNarrow(true);
  await openTab("coding_run", "r", { beside: "plan" }, { area });
  expect(fronts(stored())).toEqual(["a of 2", "r of 2"]);
  // Still without the keyboard, which nobody has asked for.
  expect(area.state()).toMatchObject({ inUse: "q", turned: {} });
});

test("turn_a_thread_tab: a tab goes to another one, and to its tab if it has one", async () => {
  const { area, stored } = await start(
    pane("p", [tab("main", "session"), tab("a", "thread"), tab("c", "thread")]),
  );
  await turnTab("a", { kind: "thread", ref: "b" }, area);
  expect(fronts(stored())).toEqual(["b of 3"]);
  expect(area.state()).toMatchObject({ turned: { "thread/b": 1 }, turns: 1 });
  await turnTab("a", { kind: "thread", ref: "c" }, area);
  expect(fronts(stored())).toEqual(["c of 3"]);
  // What was shown there stays where it is.
  expect(tabFor(stored(), { kind: "thread", ref: "b" })?.id).toBe("a");
});

test("open_tab_places: where nothing is on display there is nowhere to open it", async () => {
  await expect(openTab("plan", "p")).rejects.toThrow("no work area");
});

test("what has no room is refused before anything is started for it", async () => {
  const many = (count: number, kind: LayoutTab["kind"]) =>
    Array.from({ length: count }, (_, at) => tab(`${kind}${at}`, kind));
  const programs = await start(
    pane("p", many(LAYOUT_LIMITS.programs, "terminal")),
  );
  expect(() => checkRoom(programs.area, "terminal")).toThrow(
    "layout_too_many_programs",
  );
  expect(() => checkRoom(programs.area, "file")).not.toThrow();
  const tabs = await start(pane("p", many(LAYOUT_LIMITS.tabs, "file")));
  expect(() => checkRoom(tabs.area, "terminal")).toThrow(
    "layout_too_many_tabs",
  );

  let deep = pane("p0", [tab("a0")]);
  for (let depth = 1; depth < LAYOUT_LIMITS.depth; depth++)
    deep = {
      split: {
        id: `s${depth}`,
        direction: "row",
        ratio: 0.5,
        a: deep,
        b: pane(`p${depth}`, [tab(`a${depth}`)]),
      },
    };
  const { area } = await start(deep);
  expect(() => planOpening(area, "split_right")).toThrow("layout_too_deep");
  const made = planOpening(area, "pane_in_use");
  expect(made?.stack).toBe("p0");
  // It was only made up.
  expect(tabFor(area.state().layout as LayoutNode, tab("a0"))).toBeDefined();
  expect(fronts(area.state().layout as LayoutNode)[0]).toBe("a0 of 1");
});
