import type {
  Drawer,
  LayoutNode,
  LayoutTab,
  WorkLayout,
} from "@goober/protocol";
import { expect, test, vi } from "vitest";
import { openIn } from "../layout/open.ts";
import { withRatio } from "../layout/panes.ts";
import { layoutOf, planDrop } from "../layout/plan-drop.ts";
import { showTab, splitOf, stacksOf, withoutTab } from "../layout/tree.ts";
import { counted, countedIds } from "../testing/layouts.ts";
import type { Apply, LayoutEngine } from "./area.ts";

// The module of the engine looks for the preload as soon as it is loaded.
vi.stubGlobal("window", { goober: { onStatus: () => {} } });
const { Area, isSame } = await import("./area.ts");

const tab = (id: string): LayoutTab => ({
  id,
  kind: "terminal",
  ref: id,
  flags: null,
});
const START: LayoutNode = {
  split: {
    id: "s",
    direction: "row",
    ratio: 0.5,
    a: { stack: { id: "p", tabs: [tab("a"), tab("b")], active: "a" } },
    b: { stack: { id: "q", tabs: [tab("c")], active: "c" } },
  },
};

const failure = (code: string) => Object.assign(new Error(code), { code });

/** Keeps one layout as the engine does, and answers when a test lets it. */
class Engine implements LayoutEngine {
  now: WorkLayout = {
    place: "home",
    version: 7,
    layout: START,
    drawer: null,
    files: [],
  };
  isConnected = true;
  /** The answer is lost, though what was asked for is done. */
  losesAnswer = false;
  sets = 0;
  gets = 0;
  /** Runs before the next `set` is looked at. */
  before: (() => void) | undefined;

  async get(): Promise<WorkLayout> {
    this.gets += 1;
    await null;
    if (!this.isConnected) throw failure("not_connected");
    return this.now;
  }

  async set(
    _place: unknown,
    layout: LayoutNode,
    base: number,
    drawer?: Drawer,
  ): Promise<WorkLayout> {
    this.sets += 1;
    await null;
    const { before } = this;
    this.before = undefined;
    before?.();
    if (!this.isConnected) throw failure("not_connected");
    if (base !== this.now.version) throw failure("layout_stale");
    this.store(layout, drawer);
    if (this.losesAnswer) throw failure("connection_lost");
    return this.now;
  }

  /** Also what another window does. */
  store(layout: LayoutNode, drawer = this.now.drawer): number {
    // Written down and read again, so it is never the same object.
    const stored = JSON.parse(JSON.stringify({ layout, drawer }));
    this.now = { ...this.now, ...stored, version: this.now.version + 1 };
    return this.now.version;
  }
}

const DRAWER: Drawer = {
  open: false,
  part: "files",
  width: 340,
  selection: null,
  compare: "uncommitted",
  folder: null,
};

const settle = () => new Promise((resolve) => setTimeout(resolve));

async function start() {
  const engine = new Engine();
  const area = new Area("home", engine);
  area.watch(() => {});
  area.refresh();
  await settle();
  return { engine, area };
}

const show =
  (id: string): Apply =>
  (now) =>
    showTab(now, id);
const resize =
  (ratio: number): Apply =>
  (now) =>
    withRatio(now, "s", ratio);
const fronts = (layout: LayoutNode | undefined) =>
  layout && stacksOf(layout).map(({ active }) => active);
const ratio = (layout: LayoutNode | undefined) =>
  layout && splitOf(layout, "s")?.ratio;

test("a change shows at once and is stored, and one that changes nothing isn't sent", async () => {
  const { engine, area } = await start();
  const done = area.change(show("b"));
  expect(fronts(area.state().layout)).toEqual(["b", "c"]);
  await done;
  expect(fronts(engine.now.layout)).toEqual(["b", "c"]);
  await area.change(show("b"));
  expect(engine.sets).toBe(1);
  // It hears of its own change, and has nothing to ask.
  area.heard(engine.now.version);
  await settle();
  expect(engine.gets).toBe(1);
});

test("fast changes are stored one after the other", async () => {
  const { engine, area } = await start();
  const all = [0.1, 0.2, 0.3].map((to) => area.change(resize(to)));
  void area.change(show("b"));
  expect(ratio(area.state().layout)).toBe(0.3);
  await Promise.all(all);
  await settle();
  expect(engine.sets).toBe(4);
  expect(ratio(engine.now.layout)).toBe(0.3);
  expect(fronts(engine.now.layout)).toEqual(["b", "c"]);
});

test("another window was faster: what is there now is shown, and nothing is lost", async () => {
  const { engine, area } = await start();
  engine.before = () => engine.store(withoutTab(engine.now.layout, "a"));
  const moved = area.change((now) =>
    layoutOf(
      planDrop(now, {
        what: { tab: "b" },
        to: { at: "middle", stack: "q" },
        ids: countedIds(counted()),
      }),
    ),
  );
  // Closing a tab still means the same, whatever the others did.
  const closed = area.change((now) => withoutTab(now, "c"), { again: true });
  await expect(moved).rejects.toMatchObject({ code: "layout_stale" });
  await closed;
  expect(isSame(area.state().layout as LayoutNode, engine.now.layout)).toBe(
    true,
  );
  expect(stacksOf(engine.now.layout)).toMatchObject([{ tabs: [{ id: "b" }] }]);
});

test("what another window does shows here", async () => {
  const { engine, area } = await start();
  area.heard(engine.store(showTab(START, "b")));
  await settle();
  expect(fronts(area.state().layout)).toEqual(["b", "c"]);
});

test("a tab that was opened comes in, however often others are faster", async () => {
  const { engine, area } = await start();
  let faster = 0;
  const other = () => {
    engine.store(withRatio(engine.now.layout, "s", 0.1 + faster / 100));
    faster += 1;
    if (faster < 5) engine.before = other;
  };
  engine.before = other;
  const ids = countedIds(counted());
  await area.change(
    (now) => layoutOf(openIn(now, tab("d"), { in: "pane", stack: "q" }, ids)),
    { again: true },
  );
  expect(fronts(engine.now.layout)).toEqual(["a", "d"]);
  expect(ratio(engine.now.layout)).toBe(0.14);
});

test("the connection goes: the change stays and is stored once there is one", async () => {
  const { engine, area } = await start();
  engine.isConnected = false;
  const done = area.change(resize(0.2));
  await settle();
  expect(ratio(area.state().layout)).toBe(0.2);
  engine.isConnected = true;
  area.refresh();
  await done;
  expect(ratio(engine.now.layout)).toBe(0.2);
});

test("only the answer was lost: the change isn't made twice", async () => {
  const { engine, area } = await start();
  engine.losesAnswer = true;
  const done = area.change(resize(0.2));
  await settle();
  engine.losesAnswer = false;
  area.refresh();
  await done;
  expect(engine.sets).toBe(1);
  expect(area.state().problem).toBeUndefined();
});

test("what the engine refuses is taken back, and the next change goes on", async () => {
  const { engine, area } = await start();
  engine.before = () => {
    throw failure("layout_too_many_tabs");
  };
  const refused = area.change(resize(0.2));
  const next = area.change(show("b"));
  await expect(refused).rejects.toMatchObject({ code: "layout_too_many_tabs" });
  await next;
  expect(ratio(area.state().layout)).toBe(0.5);
  expect(fronts(engine.now.layout)).toEqual(["b", "c"]);
});

test("a place that is gone says so, and whoever waits hears of it", async () => {
  const { engine, area } = await start();
  engine.get = async () => {
    throw failure("session_not_found");
  };
  area.refresh();
  const change = area.change(show("b"));
  await expect(change).rejects.toMatchObject({ code: "session_not_found" });
  expect(area.state().problem).toBe("session_not_found");
});

test("the pane in use and the last tabs are always ones that are there", async () => {
  const { area } = await start();
  expect(area.state()).toMatchObject({ inUse: "p", used: ["a"] });
  area.use("q");
  await area.change(show("b"));
  // Another pane's tab came to the front, and the user is where they were.
  expect(area.state()).toMatchObject({ inUse: "q", used: ["c", "a"] });
  area.use("p");
  expect(area.state().used).toEqual(["b", "c", "a"]);
  area.fill(true);
  expect(area.state().filled).toBe("p");
  area.use("q");
  expect(area.state().filled).toBeUndefined();
  await area.change((now) => withoutTab(now, "c"));
  expect(area.state()).toMatchObject({ inUse: "p", used: ["b", "a"] });
  area.fill(true);
  // Nothing else is there that it could cover.
  expect(area.state().filled).toBeUndefined();
});

test("address_steps: only what the user goes to counts as a turn", async () => {
  const { engine, area } = await start();
  area.use("q");
  await area.change(show("b"));
  engine.store(showTab(engine.now.layout, "a"));
  area.heard(engine.now.version);
  await settle();
  expect(fronts(area.state().layout)).toEqual(["a", "c"]);
  expect(area.state().turns).toBe(0);
  await area.goTo("b", false);
  expect(area.state()).toMatchObject({ turns: 1, inUse: "p", turned: {} });
  await area.goTo("c", true);
  expect(area.state()).toMatchObject({ turns: 2, turned: { "terminal/c": 1 } });
  // One that was closed meanwhile is nowhere to go to.
  await area.goTo("gone", true);
  expect(area.state().turns).toBe(2);
});

test("address_steps: what is done together is told once, when all of it is done", async () => {
  const { area } = await start();
  const seen: unknown[] = [];
  area.watch(() => {
    const { layout, inUse, turns } = area.state();
    seen.push([fronts(layout), inUse, turns]);
  });
  const stored = area.together(() => {
    void area.change((now) => withoutTab(now, "a"), { again: true });
    return area.goTo("c", true);
  });
  expect(seen).toEqual([[["b", "c"], "q", 1]]);
  await stored;
  // Also when one of them fails.
  expect(() =>
    area.together(() => {
      area.use("p");
      throw new Error("no");
    }),
  ).toThrow("no");
  expect(seen.at(-1)).toEqual([["b", "c"], "p", 1]);
});

test("the engine is asked to do something, which another window can delay", async () => {
  const { engine, area } = await start();
  let asked = 0;
  await area.ask(async ({ version }) => {
    asked += 1;
    if (asked === 1) engine.store(showTab(engine.now.layout, "b"));
    if (version !== engine.now.version) throw failure("layout_stale");
    engine.store(showTab(engine.now.layout, "a"));
    return engine.now;
  });
  expect(asked).toBe(2);
  expect(fronts(area.state().layout)).toEqual(["a", "c"]);
});

/** The same in a session, which has a drawer. */
async function startWithDrawer() {
  const { engine, area } = await start();
  engine.now = { ...engine.now, drawer: DRAWER };
  area.refresh();
  await settle();
  return { engine, area };
}

test("drawer_state_per_session: the drawer shows at once, and the tabs stay as they are", async () => {
  const { engine, area } = await startWithDrawer();
  const opened = area.changeDrawer({ open: true, part: "changes" });
  expect(area.state().drawer).toMatchObject({ open: true, part: "changes" });
  const wide = area.changeDrawer({ width: 420 });
  await Promise.all([opened, wide]);
  const wanted = { ...DRAWER, open: true, part: "changes", width: 420 };
  expect(engine.now.drawer).toEqual(wanted);
  expect(area.state().drawer).toEqual(wanted);
  expect(isSame(engine.now.layout, START)).toBe(true);
  // A tab that comes to the front takes nothing from it.
  await area.change(show("b"));
  expect(engine.now.drawer).toEqual(wanted);
  // What is so already isn't sent.
  await area.changeDrawer({ width: 420 });
  expect(engine.sets).toBe(3);
});

test("drawer_state_per_session: another window was faster, and both are kept", async () => {
  const { engine, area } = await startWithDrawer();
  engine.before = () =>
    engine.store(showTab(engine.now.layout, "b"), { ...DRAWER, width: 500 });
  await area.changeDrawer({ open: true });
  expect(engine.now.drawer).toEqual({ ...DRAWER, open: true, width: 500 });
  expect(fronts(area.state().layout)).toEqual(["b", "c"]);
});

test("drawer_state_per_session: without a connection it waits, and is stored once", async () => {
  const { engine, area } = await startWithDrawer();
  engine.isConnected = false;
  const lost = area.changeDrawer({ open: true });
  await settle();
  expect(area.state().drawer?.open).toBe(true);
  engine.isConnected = true;
  area.refresh();
  await lost;
  expect(engine.now.drawer?.open).toBe(true);

  engine.losesAnswer = true;
  const before = engine.sets;
  const unanswered = area.changeDrawer({ open: false });
  await settle();
  engine.losesAnswer = false;
  area.refresh();
  await unanswered;
  expect(engine.sets).toBe(before + 1);
  expect(area.state().drawer?.open).toBe(false);
});

test("where there is no drawer none comes of a change", async () => {
  const { engine, area } = await start();
  await area.changeDrawer({ open: true });
  expect(engine.sets).toBe(0);
  expect(area.state().drawer).toBeNull();
});
