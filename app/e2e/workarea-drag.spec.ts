// Dragging tabs and panes with the mouse, in the real window and with the real
// engine: where something lands, what is seen before that, how to take it back, and
// that no program hears of it. What a place is, and what comes of it, is decided in
// workarea/drag/places.ts and workarea/layout/plan-drop.ts, with tests beside them.

import type {
  LayoutNode,
  LayoutStack,
  LayoutTab,
  WorkLayout,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import {
  placePanes,
  type Rect,
  type Side,
} from "../src/renderer/workarea/layout/panes.ts";
import {
  type Moved,
  planDrop,
  type Spot,
} from "../src/renderer/workarea/layout/plan-drop.ts";
import {
  anId,
  Desk,
  paneOf,
  splitOf,
  stacksIn,
  tabOf,
  tabsIn,
} from "./desk.ts";
import { got, RECORDER, screenOf } from "./terminals.ts";
import { startRun, TOOL } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const SESSION = "Payment step, Session";

/** In pixels of the window. */
interface Point {
  x: number;
  y: number;
}

// The hand of the user --------------------------------------------------------------

class Hand {
  readonly desk: Desk;
  readonly page: Page;

  constructor(desk: Desk) {
    this.desk = desk;
    this.page = desk.page;
  }

  /** Press on a tab, by its name, or on the empty part of the row of a pane. */
  async take(what: string | { row: number }): Promise<void> {
    const at =
      typeof what === "string"
        ? this.desk.tab(what)
        : this.desk.rows.nth(what.row).locator(".tab-rest");
    const box = await at.boundingBox();
    if (box === null) throw new Error("it is not on the page");
    const y = box.y + box.height / 2;
    await this.page.mouse.move(box.x + Math.min(20, box.width / 2), y);
    await this.page.mouse.down();
  }

  /** Slowly enough that there is something to see on the way. */
  async goTo({ x, y }: Point, steps = 6): Promise<void> {
    await this.page.mouse.move(x, y, { steps });
    // The page has drawn it by then.
    await this.page.evaluate(
      () =>
        new Promise((done) => requestAnimationFrame(() => setTimeout(done))),
    );
  }

  async letGo(): Promise<void> {
    await this.page.mouse.up();
  }

  async drag(what: string | { row: number }, to: Point): Promise<void> {
    await this.take(what);
    await this.goTo(to);
    await this.letGo();
  }

  /** What another window does, once the panes stand like that here. */
  async arrange(layout: LayoutNode): Promise<WorkLayout> {
    // The engine takes nothing that was made before it had the last change of the
    // page. Tabs without room are not drawn, so only the others are compared.
    await expect
      .poll(async () => {
        const stored = stacksIn((await this.desk.stored()).layout);
        const { tabs, fronts } = await this.places();
        const has = stored.map((it, at) => [
          it.active,
          it.tabs.map(({ id }) => id).filter((id) => tabs[at]?.includes(id)),
        ]);
        const shown = tabs.map((ids, at) => [fronts[at], ids]);
        return JSON.stringify(has) === JSON.stringify(shown);
      })
      .toBe(true);
    await this.desk.arrange(layout);
    await expect
      .poll(async () => {
        const { area, panes, tabs } = await this.places();
        const { panes: placed } = placePanes(layout, area);
        const all = stacksIn(layout).map((it) => it.tabs.map(({ id }) => id));
        return (
          JSON.stringify(panes) === JSON.stringify([...placed.values()]) &&
          JSON.stringify(tabs) === JSON.stringify(all)
        );
      })
      .toBe(true);
    return this.desk.settled();
  }

  /** Where the area is, and its panes from the left and from the top. */
  async places(): Promise<{
    area: Rect;
    panes: Rect[];
    /** The ids of those in each, and of the one in front. */
    tabs: string[][];
    fronts: (string | null)[];
    row: number;
  }> {
    return this.page.evaluate(() => {
      const box = (it: Element | null | undefined) => {
        const { x, y, width, height } = (it as Element).getBoundingClientRect();
        return { x, y, width, height };
      };
      const area = document.querySelector(".work-area");
      const rows = [...document.querySelectorAll(".work-row")];
      const panels = [
        ...document.querySelectorAll(".work-panel:not([hidden])"),
      ].map(box);
      return {
        area: box(area),
        row: box(rows[0]).height,
        tabs: rows.map((row) =>
          [...row.querySelectorAll<HTMLElement>(".tab")].map(
            ({ dataset }) => dataset.tab ?? "",
          ),
        ),
        fronts: rows.map((row) => {
          const front = row.querySelector<HTMLElement>(".tab[data-front]");
          return front?.dataset.tab ?? null;
        }),
        panes: rows.map(box).map((row) => {
          const below = panels.find(
            ({ x, y }) => x === row.x && y === row.y + row.height,
          );
          return { ...row, height: row.height + (below?.height ?? 0) };
        }),
      };
    });
  }

  /** The panes as they are drawn while something is dragged, once they stand. */
  async frames(): Promise<{ rects: Rect[]; tabs: string; lands: number }> {
    return this.page.evaluate(async () => {
      const layer = document.querySelector(".drag-frames[data-on]");
      if (layer === null) throw new Error("nothing is drawn");
      const moving = layer
        .getAnimations({ subtree: true })
        .filter((it) => it instanceof CSSTransition);
      await Promise.allSettled(moving.map(({ finished }) => finished));
      const frames = [...layer.querySelectorAll(".drag-frame")];
      return {
        rects: frames.map((frame) => {
          const { x, y, width, height } = frame.getBoundingClientRect();
          return { x, y, width, height };
        }),
        // As `Desk.drawn` has the real ones.
        tabs: frames
          .map((frame) =>
            [...frame.querySelectorAll('[role="tab"]')]
              .map((tab) => {
                const name = tab.getAttribute("aria-label");
                return tab.ariaSelected === "true" ? `[${name}]` : name;
              })
              .join(" "),
          )
          .join(" | "),
        lands: frames.findIndex((it) => it.matches("[data-lands]")),
      };
    });
  }
  /** What says where it would go, and everything that shows a place. */
  get says(): Locator {
    return this.page.locator(".drag-place");
  }
  get highlights(): Locator {
    return this.page.locator(
      ".drag-frames[data-on], .drag-side[data-on], .drag-place[data-lands]",
    );
  }

  /** A point that means this place, in the arrangement as it is now. */
  async pointAt(layout: LayoutNode, to: Spot): Promise<Point> {
    const { area, panes, row } = await this.places();
    const middle = ({ x, y, width, height }: Rect): Point => ({
      x: x + width / 2,
      y: y + height / 2,
    });
    const towards = (rect: Rect, side: Side, by: number): Point => {
      const at = middle(rect);
      if (side === "left") return { ...at, x: rect.x + by };
      if (side === "right") return { ...at, x: rect.x + rect.width - by };
      if (side === "top") return { ...at, y: rect.y + by };
      return { ...at, y: rect.y + rect.height - by };
    };
    if (to.at === "outside") return towards(area, to.side, 6);
    const at = stacksIn(layout).findIndex(({ id }) => id === to.stack);
    const pane = panes[at] as Rect;
    const below = { ...pane, y: pane.y + row, height: pane.height - row };
    if (to.at === "middle") return middle(below);
    if (to.at === "edge") return towards(below, to.side, 34);
    const y = pane.y + row / 2;
    const rows = this.desk.rows.nth(at);
    if (to.before === null) {
      const rest = await rows.locator(".tab-rest").boundingBox();
      return { x: (rest?.x ?? 0) + 4, y };
    }
    const tab = rows.locator(`[data-tab="${to.before}"]`);
    return { x: ((await tab.boundingBox())?.x ?? 0) + 4, y };
  }
}

// What is stored --------------------------------------------------------------------

/** Without the ids that a window makes for new panes. */
const plain = (node: LayoutNode): unknown =>
  "stack" in node
    ? [node.stack.tabs.map(({ id }) => id), node.stack.active]
    : [
        node.split.direction,
        node.split.ratio,
        plain(node.split.a),
        plain(node.split.b),
      ];

/** Terminals that do nothing, for a session in which there is one pane so far. */
async function withTerminals(ws: Workspace, count: number) {
  const desk = await Desk.open(ws);
  const refs: string[] = [];
  for (let at = 0; at < count; at++) refs.push(await desk.spawn("/bin/cat"));
  const session = tabsIn((await desk.stored()).layout)[0] as LayoutTab;
  const terminals = refs.map((ref) => tabOf("terminal", ref));
  return { desk, hand: new Hand(desk), session, terminals };
}

/**
 * What the app sends to the engine from now on: each change of an arrangement,
 * and each new size of a terminal, by its id. It stands where the page calls, so
 * nothing can go past it.
 */
async function listen(ws: Workspace) {
  await ws.goober.app.evaluate(({ ipcMain }) => {
    const sent: [string, unknown][] = [];
    Object.assign(globalThis, { sent });
    const { _invokeHandlers: handlers } = ipcMain as unknown as {
      _invokeHandlers: Map<string, (...args: unknown[]) => unknown>;
    };
    for (const [channel, handle] of handlers)
      handlers.set(channel, (...args) => {
        const at = args.findIndex((it) =>
          ["work_layout.set", "terminal.resize"].includes(it as string),
        );
        if (at >= 0) sent.push([args[at] as string, args[at + 1]]);
        return handle(...args);
      });
  });
  const all = () =>
    ws.goober.app.evaluate(
      () => (globalThis as unknown as { sent: [string, unknown][] }).sent,
    );
  const each = async <T>(name: string) =>
    (await all())
      .filter(([it]) => it === name)
      .map(([, params]) => params as T);
  return {
    changes: () => each<{ layout: LayoutNode }>("work_layout.set"),
    sizes: async () =>
      (await each<{ id: string }>("terminal.resize")).map(({ id }) => id),
  };
}

/**
 * Once these have the size of their panes, which they are told a moment after they
 * are first on display. They were started with another one.
 */
async function fitted({ ws }: Desk, ...tabs: LayoutTab[]): Promise<void> {
  for (const { ref } of tabs)
    await expect
      .poll(async () => {
        const { screen } = await ws.call("terminal.get", { id: `${ref}` });
        return [screen?.cols, screen?.rows];
      })
      .not.toEqual([80, 24]);
}

/** For much longer than the app waits until a size has settled. */
const settle = (page: Page) => page.waitForTimeout(600);

// Where something lands ---------------------------------------------------------------

test("drag_places: one large on the left and two on the right, in two drags", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const hand = new Hand(desk);
  for (const _ of [1, 2, 3]) await desk.terminalBy("Meta+t");
  await desk.shows(`${SESSION} Terminal 1 Terminal 2 [Terminal 3]`);
  const { area } = await hand.places();

  await hand.drag("Terminal 2", {
    x: area.x + area.width - 40,
    y: area.y + 300,
  });
  await desk.shows(`${SESSION} Terminal 1 [Terminal 3] | [Terminal 2]`);
  // It is where the user goes on, as after a click on it.
  await expect(desk.terminal("Terminal 2")).toHaveCount(1);
  await expect
    .poll(() => desk.inUse.evaluate((it) => it.textContent !== null))
    .toBe(true);
  await expect(
    desk.page.locator(".tab-bar[data-in-use] [aria-selected=true]"),
  ).toHaveAccessibleName("Terminal 2");

  await hand.drag("Terminal 3", {
    x: area.x + area.width - 200,
    y: area.y + area.height - 40,
  });
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2] | [Terminal 3]`);
  await expect
    .poll(async () => (await desk.stored()).layout)
    .toMatchObject({
      split: {
        direction: "row",
        ratio: 0.5,
        b: { split: { direction: "column", ratio: 0.5 } },
      },
    });

  // Another session has its own panes, and both are there after a restart.
  const shape = await desk.stored();
  const { panes } = await hand.places();
  const other = await desk.another("Receipts");
  await other.show();
  await other.shows("[Receipts, Session]");
  await ws.goober.close();
  await ws.launch();
  await desk.show();
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2] | [Terminal 3]`);
  expect(await desk.stored()).toEqual(shape);
  expect((await new Hand(desk).places()).panes).toEqual(panes);
});

test("drag_places: a tab to every place that there is", async ({ ws }) => {
  test.slow();
  const { desk, hand, session, terminals } = await withTerminals(ws, 4);
  const [one, two, three, four] = terminals as [
    LayoutTab,
    LayoutTab,
    LayoutTab,
    LayoutTab,
  ];
  const [left, upper, lower] = [
    paneOf(session, one),
    paneOf(two, three),
    paneOf(four),
  ];
  const layout = splitOf("row", left, splitOf("column", upper, lower));
  const stacks = stacksIn(layout).map(({ id }) => id);
  const sides: Side[] = ["left", "right", "top", "bottom"];
  const spots = [
    ...stacks.flatMap((stack): Spot[] => [
      { at: "middle", stack },
      ...sides.map((side): Spot => ({ at: "edge", stack, side })),
      { at: "tab", stack, before: null },
    ]),
    ...tabsIn(layout).map(
      ({ id }): Spot => ({
        at: "tab",
        stack: stacksIn(layout).find(({ tabs }) =>
          tabs.some((tab) => tab.id === id),
        )?.id as string,
        before: id,
      }),
    ),
    ...sides.map((side): Spot => ({ at: "outside", side })),
  ];
  let drops = 0;
  for (const to of spots) {
    const what: Moved = { tab: three.id };
    const ids = { split: anId(), stack: anId() };
    const plan = planDrop(layout, { what, to, ids });
    // What makes no difference has a test of its own.
    if (plan === undefined || "refused" in plan) continue;
    const before = await hand.arrange(layout);
    await hand.drag("Terminal 3", await hand.pointAt(layout, to));
    await expect
      .poll(async () => (await desk.stored()).version, {
        message: JSON.stringify(to),
      })
      .not.toBe(before.version);
    const { layout: now } = await desk.settled();
    expect(plain(now), JSON.stringify(to)).toEqual(plain(plan.layout));
    drops += 1;
  }
  expect(drops).toBeGreaterThanOrEqual(18);
});

test("no_drop_where_nothing_changes: letting go there stores nothing", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 2);
  const [one, two] = terminals as [LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two));
  const before = await hand.arrange(layout);
  const { changes } = await listen(ws);
  const [left, right] = stacksIn(layout).map(({ id }) => id) as [
    string,
    string,
  ];
  const drop = async (name: string, to: Spot) => {
    await hand.take(name);
    await hand.goTo(await hand.pointAt(layout, to));
    await expect(hand.says).toHaveText("It is here already");
    await expect(hand.highlights).toHaveCount(0);
    await hand.letGo();
    await expect(hand.says).toHaveCount(0);
  };
  await drop("Terminal 1", { at: "middle", stack: left });
  await drop("Terminal 1", { at: "tab", stack: left, before: null });
  await drop(SESSION, { at: "tab", stack: left, before: one.id });
  await drop("Terminal 2", { at: "middle", stack: right });
  await drop("Terminal 2", { at: "edge", stack: right, side: "left" });
  await drop("Terminal 2", { at: "edge", stack: left, side: "right" });
  await drop("Terminal 2", { at: "outside", side: "right" });
  expect(await changes()).toEqual([]);
  expect(await desk.stored()).toEqual(before);

  // A click stays a click, also one by a hand that is not quite still.
  const box = await desk.tab("Terminal 1").boundingBox();
  if (box === null) throw new Error("it is not on the page");
  await desk.page.mouse.move(box.x + 20, box.y + 10);
  await desk.page.mouse.down();
  await hand.goTo({ x: box.x + 22, y: box.y + 12 });
  await expect(hand.says).toHaveCount(0);
  await hand.letGo();
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2]`);
  await expect.poll(async () => (await changes()).length).toBe(1);
});

// What is seen before that ------------------------------------------------------------

for (const [width, height] of [
  [1440, 900],
  [1000, 700],
] as const)
  test(`preview_equals_stored: every pane is drawn where it is after the drop, at ${width} by ${height}`, async ({
    ws,
  }) => {
    test.slow();
    const { desk, hand, session, terminals } = await withTerminals(ws, 3);
    const [one, two, three] = terminals as [LayoutTab, LayoutTab, LayoutTab];
    const layouts = [
      paneOf(session, one, two, three),
      splitOf("row", paneOf(session, one, two), paneOf(three)),
      splitOf(
        "row",
        paneOf(session, one),
        splitOf("column", paneOf(two), paneOf(three)),
      ),
    ];
    const sides: Side[] = ["left", "right", "top", "bottom"];
    let drops = 0;
    await toSize(ws, width, height);
    for (const layout of layouts) {
      const all = stacksIn(layout).map(({ id }) => id);
      const spots = [
        ...all.flatMap((stack): Spot[] => [
          { at: "middle", stack },
          { at: "tab", stack, before: null },
          ...sides.map((side): Spot => ({ at: "edge", stack, side })),
        ]),
        ...sides.map((side): Spot => ({ at: "outside", side })),
      ];
      for (const to of spots) {
        const what: Moved = { tab: three.id };
        const ids = { split: anId(), stack: anId() };
        const plan = planDrop(layout, { what, to, ids });
        const makesNone = plan === undefined || "refused" in plan;
        // There is one pane, and beside it is the same as beside the area.
        if (makesNone || (to.at === "outside" && all.length === 1)) continue;
        const { version } = await hand.arrange(layout);
        const where = `${width} ${JSON.stringify(to)}`;
        await hand.take("Terminal 3");
        await hand.goTo(await hand.pointAt(layout, to));
        await expect(hand.says, where).toHaveAttribute("data-lands");
        const { rects, tabs, lands } = await hand.frames();
        await hand.letGo();
        await expect
          .poll(async () => (await desk.stored()).version, { message: where })
          .not.toBe(version);
        await desk.shows(tabs);
        expect((await hand.places()).panes, where).toEqual(rects);
        const { layout: now } = await desk.stored();
        const into = stacksIn(now).findIndex(
          ({ active }) => active === three.id,
        );
        expect(lands, where).toBe(into);
        drops += 1;
      }
    }
    expect(drops).toBeGreaterThanOrEqual(20);
  });

test("escape_and_leave_restore: whoever changes their mind has everything as before", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const hand = new Hand(desk);
  await desk.terminalBy("Meta+t");
  await desk.terminalBy("Meta+d");
  await desk.type(RECORDER);
  await desk.reads(/^up$/m);
  const drawn = `${SESSION} [Terminal 1] | [Terminal 2]`;
  await desk.shows(drawn);
  const { panes, area } = await hand.places();
  const before = await desk.settled();
  const { changes, sizes } = await listen(ws);

  const edge = { x: area.x + 60, y: area.y + 400 };
  const begin = async () => {
    await hand.take("Terminal 1");
    await hand.goTo(edge);
    await expect(hand.says).toHaveText("To the left of this pane");
    await expect(hand.highlights).toHaveCount(2);
  };
  const isAsBefore = async (how: string) => {
    await expect(hand.says, how).toHaveCount(0);
    await expect(hand.highlights, how).toHaveCount(0);
    expect(await desk.drawn(), how).toBe(drawn);
    expect((await hand.places()).panes, how).toEqual(panes);
    // Whoever had the keyboard has it still.
    await expect(desk.inUse, how).toHaveCount(1);
  };

  await begin();
  await desk.press("Escape");
  await isAsBefore("Escape");
  // The button of the mouse is still down, and this means nothing any more.
  await hand.goTo({ x: edge.x + 300, y: edge.y });
  await isAsBefore("after Escape");
  await hand.letGo();
  await isAsBefore("let go after Escape");

  await begin();
  await hand.goTo({ x: -30, y: 400 });
  await expect(hand.says).toHaveText("Let go to put it back");
  await expect(hand.highlights).toHaveCount(0);
  // As long as it is held it can come back.
  await hand.goTo(edge);
  await expect(hand.highlights).toHaveCount(2);
  await hand.goTo({ x: -30, y: 400 });
  await hand.letGo();
  await isAsBefore("let go outside of the window");

  await begin();
  await hand.goTo({ x: 60, y: 60 });
  await expect(hand.says).toHaveText("Let go to put it back");
  await hand.letGo();
  await isAsBefore("let go beside the area");

  await begin();
  await page.evaluate(() => {
    const area = document.querySelector(".work-area") as HTMLElement;
    for (let id = 0; id < 20; id++)
      if (area.hasPointerCapture(id)) area.releasePointerCapture(id);
  });
  await hand.goTo({ x: edge.x + 5, y: edge.y });
  await isAsBefore("a pointer that was lost");
  await hand.letGo();

  await begin();
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await isAsBefore("another app came to the front");
  await hand.letGo();

  await settle(page);
  expect(await changes()).toEqual([]);
  expect(await sizes()).toEqual([]);
  expect(await desk.stored()).toEqual(before);
  // No program heard of any of this, and the next click is one again.
  await page.keyboard.type("x");
  await expect.poll(() => got(ws.goober)).toBe("x");
  await desk.tab(SESSION).click();
  await desk.shows(`[${SESSION}] Terminal 1 | [Terminal 2]`);
});

// Taking it back -------------------------------------------------------------------------

test("undo_after_drop: by the button and by Command Z, also after another session", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 3);
  const { page } = desk;
  const [one, two, three] = terminals as [LayoutTab, LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one, two), paneOf(three), 0.4);
  const { layout: before } = await hand.arrange(layout);
  const button = desk.toast.getByRole("button", { name: "Undo" });
  const { area } = await hand.places();
  const below = { x: area.x + 200, y: area.y + area.height - 60 };
  const isBack = async () => {
    await expect.poll(async () => (await desk.stored()).layout).toEqual(before);
    await desk.shows(`[${SESSION}] Terminal 1 Terminal 2 | [Terminal 3]`);
  };

  await hand.drag("Terminal 2", below);
  await desk.shows(`[${SESSION}] Terminal 1 | [Terminal 2] | [Terminal 3]`);
  await expect(desk.toast).toContainText(
    `Moved \u2068Terminal 2\u2069 below \u2068Payment step\u2069.`,
  );
  await button.click();
  await isBack();
  await expect(desk.toast).toHaveCount(0);

  // With the keyboard in the terminal that was moved.
  await hand.drag("Terminal 1", below);
  await desk.shows(`[${SESSION}] Terminal 2 | [Terminal 1] | [Terminal 3]`);
  await expect(desk.inUse).toHaveCount(1);
  await expect(button).toBeVisible();
  await desk.press("Meta+z");
  await isBack();
  // The message was about something that is no longer so.
  await expect(desk.toast).toHaveCount(0);
  await expect(page.locator(".unseen[role=status]")).toHaveText("Undone.");

  // A look at another session in between changes nothing about it.
  await hand.drag("Terminal 3", below);
  await desk.shows(`[${SESSION}] Terminal 1 Terminal 2 | [Terminal 3]`);
  const other = await desk.another("Receipts");
  await other.show();
  await other.shows("[Receipts, Session]");
  // This session has nothing to take back.
  await desk.press("Meta+z");
  await desk.show();
  await desk.shows(`[${SESSION}] Terminal 1 Terminal 2 | [Terminal 3]`);
  await desk.press("Meta+z");
  await isBack();

  // The message stays there for a while, and is still about this session.
  await hand.drag("Terminal 3", below);
  await desk.shows(`[${SESSION}] Terminal 1 Terminal 2 | [Terminal 3]`);
  await expect(button).toBeVisible();
  await other.show();
  await button.click();
  await expect(desk.toast).toHaveCount(0);
  await other.shows("[Receipts, Session]");
  await desk.show();
  await isBack();

  // Two of them, one after the other. Holding the key takes back one.
  await hand.drag("Terminal 2", below);
  await desk.shows(`[${SESSION}] Terminal 1 | [Terminal 2] | [Terminal 3]`);
  await hand.drag("Terminal 1", {
    x: area.x + area.width - 40,
    y: area.y + 300,
  });
  await desk.shows(`[${SESSION}] | [Terminal 2] | [Terminal 3] | [Terminal 1]`);
  await page.keyboard.down("Meta");
  await page.keyboard.down("z");
  await page.keyboard.down("z");
  await page.keyboard.up("z");
  await page.keyboard.up("Meta");
  await desk.shows(`[${SESSION}] Terminal 1 | [Terminal 2] | [Terminal 3]`);
  await desk.press("Meta+z");
  await isBack();
});

test("undo_after_drop: what was typed since is undone first, and a changed arrangement is left alone", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 2);
  const { page } = desk;
  const [one, two] = terminals as [LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two));
  const { layout: before } = await hand.arrange(layout);
  const { area } = await hand.places();
  const right = { x: area.x + area.width - 8, y: area.y + 300 };
  const moved = `[${SESSION}] | [Terminal 2] | [Terminal 1]`;

  await hand.drag("Terminal 1", right);
  await desk.shows(moved);
  await desk.tab(SESSION).click();
  const message = page.locator(".talk-end textarea");
  await message.click();
  await page.keyboard.type("Rent");
  await desk.press("Meta+z");
  await expect(message).not.toHaveValue("Rent");
  await desk.shows(moved);

  // Another window has put it somewhere else meanwhile.
  await hand.arrange(splitOf("column", paneOf(session, two), paneOf(one)));
  const { version } = await desk.stored();
  await desk.toast.getByRole("button", { name: "Undo" }).click();
  await expect(desk.toast).toHaveText(
    "The panes were arranged differently since, so this can't be undone.",
  );
  expect((await desk.stored()).version).toBe(version);
  expect(before).toEqual(layout);
});

// By the menu and the keys ---------------------------------------------------------------

test("menu_keys_same_preview: a place in the list shows what a drag to it shows", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 2);
  const { page } = desk;
  const [one, two] = terminals as [LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two));
  await hand.arrange(layout);
  await desk.tab("Terminal 1").click();
  const { layout: before } = await hand.arrange({
    split: {
      ...(layout as Extract<LayoutNode, { split: unknown }>).split,
      a: { stack: { ...(stacksIn(layout)[0] as LayoutStack), active: one.id } },
    },
  });
  await fitted(desk, one, two);
  await settle(page);
  const { changes, sizes } = await listen(ws);
  const [left, right] = stacksIn(before).map(({ id }) => id) as [
    string,
    string,
  ];
  const places: [string, Spot][] = [
    ["Into the pane with Terminal 2", { at: "middle", stack: right }],
    ["Above Terminal 2", { at: "edge", stack: right, side: "top" }],
    ["To the left of this pane", { at: "edge", stack: left, side: "left" }],
    ["Along the bottom", { at: "outside", side: "bottom" }],
  ];
  const dragged = [];
  for (const [, to] of places) {
    await hand.take("Terminal 1");
    await hand.goTo(await hand.pointAt(before, to));
    dragged.push(await hand.frames());
    await desk.press("Escape");
    await hand.letGo();
  }

  await desk.press("Meta+Alt+KeyM");
  await expect(desk.menu).toBeVisible();
  for (const [at, [name]] of places.entries()) {
    await desk.menu.getByRole("button", { name }).focus();
    await expect(desk.menu.locator(".work-menu-note")).toHaveText(name);
    expect(await hand.frames(), name).toEqual(dragged[at]);
  }
  await desk.press("Escape");
  await expect(hand.highlights).toHaveCount(0);
  await settle(page);
  expect(await changes()).toEqual([]);
  expect(await sizes()).toEqual([]);

  // With the arrows alone, and what is seen is what comes of it.
  await desk.press("Meta+Alt+KeyM", "ArrowDown");
  const chosen = await desk.menu.locator(".work-menu-note").innerText();
  const { rects, tabs } = await hand.frames();
  await desk.press("Enter");
  await desk.shows(tabs);
  await expect(hand.highlights).toHaveCount(0);
  expect((await hand.places()).panes, chosen).toEqual(rects);
  await expect(desk.toast).toContainText("Moved \u2068Terminal 1\u2069");
  await desk.press("Meta+z");
  await expect.poll(async () => (await desk.stored()).layout).toEqual(before);
  // So does a move in the row, which has no message.
  await desk.press("Alt+Shift+Meta+ArrowLeft");
  await desk.shows(`[Terminal 1] ${SESSION} | [Terminal 2]`);
  await desk.press("Meta+z");
  await expect.poll(async () => (await desk.stored()).layout).toEqual(before);
});

// Whole panes -----------------------------------------------------------------------------

test("drag_places: a whole pane to every place that there is", async ({
  ws,
}) => {
  test.slow();
  const { desk, hand, session, terminals } = await withTerminals(ws, 4);
  const [one, two, three, four] = terminals as [
    LayoutTab,
    LayoutTab,
    LayoutTab,
    LayoutTab,
  ];
  const layout = splitOf(
    "row",
    paneOf(session, one),
    splitOf("column", paneOf(two, three), paneOf(four)),
  );
  const all = stacksIn(layout).map(({ id }) => id) as [string, string, string];
  const sides: Side[] = ["left", "right", "top", "bottom"];
  const spots = [
    ...all.flatMap((stack): Spot[] => [
      { at: "middle", stack },
      ...sides.map((side): Spot => ({ at: "edge", stack, side })),
      { at: "tab", stack, before: null },
    ]),
    { at: "tab", stack: all[0], before: one.id } as const,
    ...sides.map((side): Spot => ({ at: "outside", side })),
  ];
  const { changes } = await listen(ws);
  let drops = 0;
  for (const to of spots) {
    const what: Moved = { stack: all[1] };
    const ids = { split: anId(), stack: anId() };
    const plan = planDrop(layout, { what, to, ids });
    const where = JSON.stringify(to);
    await hand.arrange(layout);
    const before = (await changes()).length;
    await hand.take({ row: 1 });
    await hand.goTo(await hand.pointAt(layout, to));
    if (plan === undefined || "refused" in plan) {
      await expect(hand.says, where).toHaveText("It is here already");
      await expect(hand.highlights, where).toHaveCount(0);
      await hand.letGo();
      expect(await changes(), where).toHaveLength(before);
      continue;
    }
    await expect(hand.says, where).toHaveAttribute("data-lands");
    const { rects, tabs } = await hand.frames();
    await hand.letGo();
    await desk.shows(tabs);
    expect((await hand.places()).panes, where).toEqual(rects);
    await expect
      .poll(async () => plain((await desk.stored()).layout), { message: where })
      .toEqual(plain(plan.layout));
    drops += 1;
  }
  expect(drops).toBeGreaterThanOrEqual(12);

  // A click there goes to the pane, as it always did.
  await hand.arrange(layout);
  await hand.take({ row: 1 });
  await hand.letGo();
  await expect(
    desk.page.locator(".tab-bar[data-in-use] [aria-selected=true]"),
  ).toHaveAccessibleName("Terminal 2");
  await expect(desk.inUse).toHaveCount(1);
});

test("drag_places: from a pane that fills the area, which shows the others on the way", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 2);
  const [one, two] = terminals as [LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two));
  const before = await hand.arrange(layout);
  const { area, panes } = await hand.places();
  await desk.tab(SESSION).click();
  await desk.press("Meta+Shift+Enter");
  await desk.shows(`[${SESSION}] Terminal 1`);

  // In its row it stays alone.
  await hand.take("Terminal 1");
  await hand.goTo({ x: area.x + 20, y: area.y + 20 });
  expect((await hand.frames()).tabs).toBe(`[Terminal 1] ${SESSION}`);
  // Further on the others come back, and with Escape it fills the area again.
  await hand.goTo({ x: area.x + area.width - 300, y: area.y + 300 });
  await expect(desk.rows).toHaveCount(2);
  await expect(hand.says).toHaveText(
    "Into the pane with \u2068Terminal 2\u2069",
  );
  await desk.press("Escape");
  await hand.letGo();
  await desk.shows(`[${SESSION}] Terminal 1`);
  expect(await desk.stored()).toEqual(before);

  await hand.drag("Terminal 1", {
    x: area.x + area.width - 300,
    y: area.y + 300,
  });
  await desk.shows(`[${SESSION}] | Terminal 2 [Terminal 1]`);
  expect((await hand.places()).panes).toEqual(panes);
  await desk.press("Meta+z");
  // As before to the last bit, and that is one pane for all.
  await desk.shows(`[${SESSION}] Terminal 1`);
  await desk.press("Meta+Shift+Enter");
  await desk.shows(`[${SESSION}] Terminal 1 | [Terminal 2]`);
});

// While others do something -----------------------------------------------------------------

test("another window changes the tabs meanwhile, and no tab is lost", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 3);
  const [one, two, three] = terminals as [LayoutTab, LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two));
  await hand.arrange(layout);
  const { area } = await hand.places();
  const right = { x: area.x + area.width - 40, y: area.y + 300 };
  await hand.take("Terminal 1");
  await hand.goTo(right);
  expect((await hand.frames()).tabs).toBe(
    `[${SESSION}] | [Terminal 2] | [Terminal 1]`,
  );
  // The frames follow, and it lands in what there is now.
  const [left, other] = stacksIn(layout) as [LayoutStack, LayoutStack];
  const more: LayoutNode = {
    split: {
      ...(layout as Extract<LayoutNode, { split: unknown }>).split,
      a: { stack: left },
      b: { stack: { ...other, tabs: [two, three] } },
    },
  };
  await desk.arrange(more);
  await desk.shows(`[${SESSION}] Terminal 1 | [Terminal 2] Terminal 3`);
  expect((await hand.frames()).tabs).toBe(
    `[${SESSION}] | [Terminal 2] Terminal 3 | [Terminal 1]`,
  );
  await hand.letGo();
  await desk.shows(`[${SESSION}] | [Terminal 2] Terminal 3 | [Terminal 1]`);

  // The tab itself is gone, so there is nothing to drag any more.
  await hand.arrange(more);
  await hand.take("Terminal 1");
  await hand.goTo(right);
  await expect(hand.highlights).toHaveCount(2);
  await desk.arrange({ stack: { ...other, tabs: [session, two, three] } });
  await expect(hand.says).toHaveCount(0);
  await expect(hand.highlights).toHaveCount(0);
  await expect(desk.page.locator(".unseen[role=status]")).toHaveText(
    "It is no longer there.",
  );
  const { version } = await desk.stored();
  await hand.letGo();
  await desk.shows(`${SESSION} [Terminal 2] Terminal 3`);
  expect((await desk.stored()).version).toBe(version);
});

test("the tab of the session goes too, and one that waits goes on saying so", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const hand = new Hand(desk);
  await desk.terminalBy("Meta+t");
  const run = await startRun(ws, desk.project);
  await run.works();
  await desk.takeAll();
  await run.asks();
  const waits = `${TOOL}, Coding agent, waiting for you`;
  await desk.shows(`${SESSION} Terminal 1 [${waits}]`);
  const { area } = await hand.places();
  const right = { x: area.x + area.width - 40, y: area.y + 300 };

  await hand.take(TOOL);
  await hand.goTo(right);
  // What goes along with the pointer and where it would be both say it.
  for (const at of [".drag-thing", ".drag-frame[data-lands]"])
    await expect(page.locator(`${at} .tab-mark[data-waiting]`)).toHaveCount(1);
  await hand.letGo();
  await desk.shows(`${SESSION} [Terminal 1] | [${waits}]`);
  await expect(page.locator(".tab-row .tab-mark[data-waiting]")).toHaveCount(1);

  // Nothing about a session or a run that goes on can be closed on the way.
  await hand.take(SESSION);
  await hand.goTo(right);
  await expect(
    page.locator(".drag-chip button, .drag-frame[data-lands] .tab-close"),
  ).toHaveCount(0);
  await hand.letGo();
  await desk.shows(`[Terminal 1] | [${waits}] | [${SESSION}]`);
  expect(await run.state()).toBe("needs_you");
});

// For everybody -------------------------------------------------------------------------

test("drag_a11y_tokens: it is said in words, stands still if wanted, and can be seen in every look", async ({
  ws,
}) => {
  test.slow();
  const { desk, hand, session, terminals } = await withTerminals(ws, 3);
  const { page } = desk;
  const [one, two, three] = terminals as [LayoutTab, LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two, three));
  await hand.arrange(layout);
  const { area } = await hand.places();
  const said = page.locator(".unseen[role=status]");
  const [left, right] = stacksIn(layout).map(({ id }) => id) as [
    string,
    string,
  ];

  // Where it would go, and where it went.
  await hand.take("Terminal 1");
  await hand.goTo(
    await hand.pointAt(layout, { at: "edge", stack: right, side: "bottom" }),
  );
  await expect(said).toHaveText("Below \u2068Terminal 2\u2069.");
  await hand.goTo(
    await hand.pointAt(layout, { at: "edge", stack: left, side: "top" }),
  );
  await expect(said).toHaveText("Above this pane.");
  await hand.goTo({ x: 4, y: 4 });
  await expect(said).toHaveText("Let go to put it back.");
  await desk.press("Escape");
  await hand.letGo();
  await expect(said).toHaveText("Put back.");

  // It takes a moment, and none if the Mac says so.
  const times = () =>
    page.evaluate(() => {
      const frame = document.querySelector(".drag-frame") as Element;
      return getComputedStyle(frame).transitionDuration;
    });
  const below = { x: area.x + 200, y: area.y + area.height - 6 };
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await hand.take("Terminal 1");
  await hand.goTo(below);
  expect(Number.parseFloat(await times())).toBeGreaterThan(0);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(times).toMatch(/^0(\.0+1?)?m?s$/);

  // The place has a border and says so in words, whatever the colors are.
  for (const [key, value] of [
    ["look.palette", "paper"],
    ["look.size", 18],
    ["look.palette", "high_contrast"],
  ] as const) {
    await ws.call("settings.set", { key, value });
    await page.waitForFunction(
      ([key, value]) =>
        key !== "look.palette" ||
        document.documentElement.dataset.palette === value,
      [key, value] as const,
    );
    await expect(hand.says).toHaveText("Along the bottom");
    const [width, isInside] = await page.evaluate(() => {
      const place = document.querySelector(".drag-frame[data-lands]");
      const chip = document.querySelector(".drag-chip") as Element;
      const { x, y, right, bottom } = chip.getBoundingClientRect();
      return [
        getComputedStyle(place as Element, "::after").borderTopWidth,
        x >= 0 && y >= 0 && right <= innerWidth && bottom <= innerHeight,
      ] as const;
    });
    expect(width).toBe("2px");
    expect(isInside).toBe(true);
    expect(await violations(page), `${key} ${value}`).toEqual([]);
  }
  await hand.letGo();
  await expect(said).toContainText("Moved \u2068Terminal 1\u2069");
  await desk.shows(`[${SESSION}] | [Terminal 2] Terminal 3 | [Terminal 1]`);
  expect(await violations(page)).toEqual([]);

  // Tab still goes from pane to pane as they stand.
  await desk.tab(SESSION).focus();
  const rows = await page.evaluate(() =>
    [...document.querySelectorAll(".work-row")].map((row) => row.outerHTML),
  );
  expect(rows).toHaveLength(3);
  const seen: number[] = [];
  for (let step = 0; step < 30 && !seen.includes(1); step++) {
    await desk.press("Tab");
    const at = await page.evaluate(() => {
      const row = document.activeElement?.closest(".work-row");
      return row
        ? [...document.querySelectorAll(".work-row")].indexOf(row)
        : -1;
    });
    if (at >= 0) seen.push(at);
  }
  expect(seen).toEqual([...seen].sort());
  expect(seen).toContain(1);
});

test("a long name has its tooltip until it is dragged, and is then beside the pointer", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 2);
  const { page } = desk;
  const [one, two] = terminals as [LayoutTab, LayoutTab];
  const name = "watch everything in the packages folder and run its tests";
  await ws.call("terminal.rename", { id: `${one.ref}`, name });
  await hand.arrange(splitOf("row", paneOf(session, one), paneOf(two)));
  const { area } = await hand.places();
  await desk.tab(name).hover();
  await expect(desk.tip).toContainText(name);
  await hand.take(name);
  // Slowly over its own row and other tabs, which have tooltips too.
  for (const x of [120, 60, 200, 300]) {
    await hand.goTo({ x: area.x + x, y: area.y + 18 });
    await expect(desk.tip).toHaveCount(0);
  }
  await page.waitForTimeout(1500);
  await expect(desk.tip).toHaveCount(0);
  await expect(page.locator(".drag-thing")).toHaveText(name);
  await desk.press("Escape");
  await hand.letGo();
  await expect(page.locator(".drag-thing")).toHaveCount(0);
});

// What a program hears of it ------------------------------------------------------------

test("drag_sends_no_resize: nothing while it is dragged, and one when it is over", async ({
  ws,
}) => {
  test.slow();
  const { desk, hand, session, terminals } = await withTerminals(ws, 3);
  const [one, two, three] = terminals as [LayoutTab, LayoutTab, LayoutTab];
  const layout = splitOf(
    "row",
    paneOf(one, session),
    splitOf("column", paneOf(two), paneOf(three)),
  );
  await hand.arrange(layout);
  await fitted(desk, one, two, three);
  await settle(desk.page);
  const { sizes, changes } = await listen(ws);
  const screens = () =>
    desk.page.locator(".terminal-pane:visible").evaluateAll((all) =>
      all.map((it) => {
        const { x, y, width, height } = it.getBoundingClientRect();
        return [x, y, width, height];
      }),
    );
  const before = await screens();
  expect(before).toHaveLength(3);

  const [left, upper, lower] = stacksIn(layout).map(({ id }) => id) as [
    string,
    string,
    string,
  ];
  const tour: Spot[] = [
    { at: "middle", stack: left },
    { at: "edge", stack: left, side: "left" },
    { at: "edge", stack: left, side: "bottom" },
    { at: "outside", side: "left" },
    { at: "outside", side: "bottom" },
    { at: "middle", stack: upper },
    { at: "edge", stack: upper, side: "right" },
    { at: "tab", stack: left, before: session.id },
    { at: "outside", side: "top" },
    { at: "edge", stack: upper, side: "left" },
  ];
  await hand.take("Terminal 3");
  for (const to of tour) {
    // Six moves of the pointer for each, so sixty in all.
    await hand.goTo(await hand.pointAt(layout, to));
    await expect(hand.says).toHaveAttribute("data-lands");
    expect(await screens()).toEqual(before);
  }
  await settle(desk.page);
  expect(await sizes()).toEqual([]);
  expect(await changes()).toEqual([]);

  // Into the row of the large pane: the one above gets the room below it.
  await hand.goTo(
    await hand.pointAt(layout, { at: "tab", stack: left, before: session.id }),
  );
  await hand.letGo();
  await desk.shows(`Terminal 1 [Terminal 3] ${SESSION} | [Terminal 2]`);
  const changed = [two.ref, three.ref].sort();
  await expect.poll(async () => (await sizes()).sort()).toEqual(changed);
  await settle(desk.page);
  expect((await sizes()).sort()).toEqual(changed);
  expect(await changes()).toHaveLength(1);

  // In its own row it keeps its size, and nobody hears anything.
  const { layout: now } = await desk.settled();
  await hand.drag(
    "Terminal 3",
    await hand.pointAt(now, { at: "tab", stack: left, before: one.id }),
  );
  await desk.shows(`[Terminal 3] Terminal 1 ${SESSION} | [Terminal 2]`);
  await settle(desk.page);
  expect(await sizes()).toHaveLength(2);
  expect(lower).not.toBe(upper);
});

test("drag_keeps_screens: a stream goes on in what is dragged, and no line is lost", async ({
  ws,
}) => {
  test.slow();
  const desk = await Desk.open(ws);
  const { page } = desk;
  const hand = new Hand(desk);
  // Each terminal is looked at through a port of its own.
  await page.evaluate(() => {
    const looks = { count: 0 };
    Object.assign(window, { looks });
    const heard = (event: MessageEvent) => {
      looks.count += event.ports.length;
    };
    window.addEventListener("message", heard, true);
  });
  const looks = () =>
    page.evaluate(
      () => (window as unknown as { looks: { count: number } }).looks.count,
    );
  await desk.terminalBy("Meta+t");
  await desk.type("clear; seq -f 'line %g' 1 12");
  await desk.reads(/^line 12$/m);
  await desk.terminalBy("Meta+d");
  await desk.script(
    "stream.pl",
    `$| = 1; my $n = 0; until ($n >= 100 &&-e "$ENV{HOME}/enough") { $n++; print "n$n.\\n"; select(undef, undef, undef, 0.02) } print "over: $n\\n"; sleep 60 while 1;`,
  );
  await desk.type("clear; exec perl ~/stream.pl");
  await desk.reads(/^n\d+\.$/m);
  const still = desk.terminal("Terminal 1");
  const stream = desk.terminal("Terminal 2");
  const nodes = [await still.elementHandle(), await stream.elementHandle()];
  const before = await screenOf(still);
  expect(await looks()).toBe(2);

  const { area } = await hand.places();
  const below = { x: area.x + 300, y: area.y + area.height - 40 };
  await hand.drag("Terminal 2", below);
  await desk.shows(`${SESSION} [Terminal 1] | [Terminal 2]`);
  await hand.drag("Terminal 2", { x: area.x + 500, y: area.y + 200 });
  await desk.shows(`${SESSION} Terminal 1 [Terminal 2]`);
  await hand.drag("Terminal 2", { x: area.x + 50, y: area.y + 400 });
  await desk.shows(`[Terminal 2] | ${SESSION} [Terminal 1]`);
  await hand.drag("Terminal 1", {
    x: area.x + area.width - 40,
    y: area.y + 400,
  });
  await desk.shows(`[Terminal 2] | [${SESSION}] | [Terminal 1]`);
  await hand.drag(SESSION, {
    x: area.x + (area.width * 7) / 8,
    y: area.y + 400,
  });
  await desk.shows(`[Terminal 2] | Terminal 1 [${SESSION}]`);
  await desk.tab("Terminal 1").click();

  await desk.script("enough", "");
  await desk.reads(/^over: \d+$/m, stream);
  const lines = Number(/^over: (\d+)$/m.exec(await screenOf(stream))?.[1]);
  expect(await looks()).toBe(2);
  for (const [at, it] of [still, stream].entries())
    expect(await it.evaluate((now, then) => now === then, nodes[at])).toBe(
      true,
    );
  await expect.poll(() => screenOf(still)).toBe(before);
  // Every line of the stream is there, once. The next page is read when it shows.
  await desk.tab("Terminal 2").click();
  const numbered = async () =>
    (await screenOf(stream)).split("\n").filter((it) => /^n\d+\.$/.test(it));
  const found = await numbered();
  while (found[0] !== "n1.") {
    const first = found[0];
    await desk.press("Shift+PageUp");
    await expect.poll(async () => (await numbered())[0]).not.toBe(first);
    const page = await numbered();
    found.unshift(...page.filter((line) => !found.includes(line)));
  }
  expect(found).toEqual(
    Array.from({ length: lines }, (_, at) => `n${at + 1}.`),
  );
});

// Who can start it ------------------------------------------------------------------------

test("foreign_drops_ignored: what comes from elsewhere moves nothing and opens nothing", async ({
  ws,
}) => {
  const { desk, hand, session, terminals } = await withTerminals(ws, 2);
  const [one, two] = terminals as [LayoutTab, LayoutTab];
  const layout = splitOf("row", paneOf(session, one), paneOf(two));
  const before = await hand.arrange(layout);
  const { page } = desk;
  const { changes } = await listen(ws);
  const address = page.url();
  const programs = async () =>
    (await ws.call("terminal.list", { project_id: desk.project })).items.length;
  const running = await programs();
  const { area, panes } = await hand.places();
  const upper = panes[1] as Rect;
  const targets: Point[] = [
    { x: area.x + 60, y: area.y + 20 },
    { x: area.x + 300, y: area.y + 400 },
    { x: upper.x + 100, y: upper.y + 300 },
    { x: area.x + area.width - 6, y: area.y + 300 },
  ];

  // As the Mac hands it over: a file, an address of one, and words that say so.
  const path = await desk.script("notes.txt", "Rent is due.");
  const data = {
    items: [
      { mimeType: "text/plain", data: path },
      { mimeType: "text/uri-list", data: `file://${path}` },
      { mimeType: "application/x-goober-tab", data: one.id },
    ],
    files: [path],
    dragOperationsMask: 1,
  };
  const tools = await page.context().newCDPSession(page);
  for (const { x, y } of targets)
    for (const type of ["dragEnter", "dragOver", "drop"] as const) {
      await tools.send("Input.dispatchDragEvent", { type, x, y, data });
      await expect(hand.says).toHaveCount(0);
    }

  // What a script can make up, on a tab and on its way.
  await page.evaluate((id) => {
    const tab = document.querySelector(`.tab[data-tab="${id}"] .tab-open`);
    const all = { bubbles: true, cancelable: true, composed: true };
    const how = { ...all, pointerId: 1, isPrimary: true, buttons: 1 };
    const at = (clientX: number, clientY: number) => ({
      ...how,
      clientX,
      clientY,
    });
    tab?.dispatchEvent(new PointerEvent("pointerdown", at(20, 20)));
    for (let x = 20; x < 900; x += 40)
      window.dispatchEvent(new PointerEvent("pointermove", at(x, 400)));
    window.dispatchEvent(new PointerEvent("pointerup", at(900, 400)));
    const dataTransfer = new DataTransfer();
    dataTransfer.setData("text/plain", "/etc/hosts");
    for (const type of ["dragstart", "dragenter", "dragover", "drop"])
      tab?.dispatchEvent(
        new DragEvent(type, { ...at(300, 400), dataTransfer }),
      );
  }, one.id);
  await expect(hand.says).toHaveCount(0);

  await settle(page);
  expect(await changes()).toEqual([]);
  expect(await desk.stored()).toEqual(before);
  expect(await programs()).toBe(running);
  expect(page.url()).toBe(address);
  // A real hand can still do it.
  await hand.drag("Terminal 1", { x: upper.x + 200, y: upper.y + 300 });
  await desk.shows(`[${SESSION}] | Terminal 2 [Terminal 1]`);
});
