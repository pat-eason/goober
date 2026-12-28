// What a tab says of what is in it: its icon, its name, and whether something
// waits for the user. With stand-ins for the coding tools, and with kinds of tabs
// that the app doesn't have yet. How tabs are arranged is in workarea.spec.ts.

import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import type {
  Decision,
  DecisionList,
  Inbox,
  LayoutTab,
  Method,
  TabKind,
} from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import type {
  OpenOptions,
  OpenWhere,
} from "../src/renderer/workarea/open-tab.ts";
import { Between } from "./between.ts";
import { Desk, paneOf, tabOf } from "./desk.ts";
import { STAND_INS, TEST_ENGINE } from "./goober.ts";
import { type Run, startRun, TOOL } from "./tools.ts";
import {
  expect,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

const SESSION = "Payment step, Session";
const PLAN = "Plan";
const CANARY = "canary-question-51c9";

/** The next message to an agent waits until the user agrees to what it costs. */
async function holdBursts(ws: Workspace): Promise<void> {
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.call("limits.set", { burst_ask: { micro_usd: 100 } });
}

/** A run that has a tab in this session, behind or in front of the others. */
async function runIn(desk: Desk, stack = 0): Promise<Run> {
  const run = await startRun(desk.ws, desk.project);
  const { layout, version } = await desk.stored();
  const stacks = await desk.page.evaluate((layout) => {
    const all: string[] = [];
    const look = (node: typeof layout) => {
      if ("stack" in node) all.push(node.stack.id);
      else for (const each of [node.split.a, node.split.b]) look(each);
    };
    look(layout);
    return all;
  }, layout);
  await desk.ws.call("work_layout.take", {
    kind: "coding_run",
    ref: run.id,
    place: desk.place,
    stack: stacks[stack] as string,
    base_version: version,
  });
  return run;
}

/** The marks that move right now, by the name of the tab that they are on. */
const pulsing = (page: Page): Promise<string[]> =>
  page.evaluate(() =>
    [...document.querySelectorAll(".tab-mark")]
      .filter((mark) => {
        const moving = mark.getAnimations({ subtree: true });
        return moving.some(({ playState }) => playState === "running");
      })
      .map((mark) => {
        const on = mark.closest('[role="tab"], button, [role="menuitem"]');
        return on?.getAttribute("aria-label") ?? "";
      }),
  );
const pulses = (page: Page, ...names: string[]) =>
  expect.poll(() => pulsing(page)).toEqual(names);

const waitingMarks = async (desk: Desk): Promise<number> => {
  const all = await desk.ws.call("work_layout.marks", {
    project_id: desk.project,
  });
  return all.flatMap(({ tabs }) => tabs).filter((mark) => "waiting" in mark)
    .length;
};

test("waiting_tab_amber: behind other tabs, and Command U goes there", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.terminalBy("Meta+t");
  const run = await runIn(desk);
  await run.works();
  // It comes to the front once this window has heard of it.
  await expect(desk.tab(TOOL)).toHaveAttribute("aria-selected", "true");
  await desk.tab("Terminal 1").click();
  await desk.press("Meta+u");
  await expect(desk.toast.last()).toHaveText(/Nothing is waiting for you\./);
  await run.asks();
  await desk.shows(
    `${SESSION} [Terminal 1] ${TOOL}, Coding agent, waiting for you`,
  );
  // Nothing came to the front by itself, and the keyboard stays where it is.
  await expect(desk.inUse).toHaveCount(1);
  const mark = desk.tab(TOOL).locator(".tab-mark");
  const [amber, shown] = await mark.evaluate((mark) => {
    const probe = document.createElement("i");
    probe.style.color = "var(--color-waiting)";
    mark.append(probe);
    const colors = [
      getComputedStyle(probe).color,
      getComputedStyle(mark).backgroundColor,
    ];
    probe.remove();
    return colors;
  });
  expect(shown).toBe(amber);

  await desk.press("Meta+u");
  await desk.shows(
    `${SESSION} Terminal 1 [${TOOL}, Coding agent, waiting for you]`,
  );
  await expect(desk.inUse).toHaveCount(1);
  await expect(desk.terminal(TOOL)).toBeVisible();

  // A bell, and what a tool says when it asks, are nothing in a terminal.
  await desk.tab("Terminal 1").click();
  await desk.type(
    `printf '\\a\\033]9;Claude needs your permission\\007\\033]0;claude\\007'; echo rang`,
  );
  await desk.reads(/^rang$/m);
  await desk.shows(
    `${SESSION} [Terminal 1] ${TOOL}, Coding agent, waiting for you`,
  );
  expect(await waitingMarks(desk)).toBe(1);
});

test("tab_pulse: whatever waits, wherever it is, and nothing else", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await desk.terminalBy("Meta+d");
  const asks = await runIn(desk, 1);
  await asks.works();
  await asks.asks(CANARY);
  const name = `${TOOL}, Coding agent, waiting for you`;
  await pulses(page, name);
  // Behind another tab, in the pane that is in use, and in front.
  await desk.shows(`[${SESSION}] | Terminal 1 [${name}]`);
  await desk.tab("Terminal 1").click();
  await pulses(page, name);
  await desk.tab(TOOL).click();
  await pulses(page, name);
  // One breath is about two seconds, so it is far from three flashes in one.
  const breath = await desk
    .tab(TOOL)
    .locator(".tab-mark")
    .evaluate((mark) =>
      mark
        .getAnimations({ subtree: true })
        .map((it) => it.effect?.getComputedTiming().duration),
    );
  expect(breath).toEqual([2000]);

  // An agent that needs a yes, in the chat of the session.
  await holdBursts(ws);
  await ws.call("session.send_message", {
    session_id: desk.session,
    text: `@margo ${CANARY}`,
  });
  await pulses(page, `${SESSION}, waiting for you`, name);
  expect(await waitingMarks(desk)).toBe(2);
  // None of what is asked is anywhere in the work area.
  for (const text of await page.locator(".tab-bar").allInnerTexts())
    expect(text).not.toContain(CANARY);
  // A bell is nothing.
  await desk.tab("Terminal 1").click();
  await desk.type("printf '\\a\\a'; echo rang");
  await desk.reads(/^rang$/m);
  await pulses(page, `${SESSION}, waiting for you`, name);

  // It is over as soon as it has its answer.
  const { burst } = await ws.call("message.list", { session_id: desk.session });
  await ws.call("burst.stop", { id: burst?.id as string });
  await pulses(page, name);
  await asks.answered();
  await pulses(page);
  await desk.shows(
    `[${SESSION}] | [Terminal 1] ${TOOL}, Coding agent, at work`,
  );
  expect(await waitingMarks(desk)).toBe(0);

  // Of one that is stopped nobody knows. It has a gray ring that never moves.
  await asks.stops();
  await unsureMark(desk);
});

test("tab_pulse: a decision waits until it is made, put off, or gone", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.page.emulateMedia({ reducedMotion: "no-preference" });
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  const name = `${SESSION}, waiting for you`;
  // The app has no page for these yet.
  const call = async <T>(method: Method, params = {}): Promise<T> => {
    const outcome = await ws.goober.call(method, params);
    if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
    return (outcome.result as { value: T }).value;
  };
  const ask = async (question: string) => {
    const text = `Yours.\n\nDECISION: ${question}\n- Red\n- Blue`;
    await ws.script([{ text: [text] }]);
    const { session } = desk;
    await ws.call("session.send_message", {
      session_id: session,
      text: "@margo ask",
    });
    // The agent is done, so it is the question that waits.
    await ws.quiet(session);
    await pulses(desk.page, name);
    const { open } = await call<DecisionList>("decisions.list", {
      project_id: desk.project,
      scope: "all",
    });
    return open[0] as Decision;
  };

  // Nothing else happens in the session when it is made.
  const first = await ask(`Which color, ${CANARY}?`);
  expect(await desk.page.locator(".tab-bar").innerText()).not.toContain(CANARY);
  await call("decisions.answer", {
    decision_id: first.id,
    revision: first.revision,
    position: 1,
  });
  await pulses(desk.page);

  // It is back as soon as the user takes it back.
  const { id } = await ask("How big?");
  const inInbox = async () => {
    const { items, later } = await call<Inbox>("inbox.items");
    const item = [...items, ...later].find(
      (item) => item.id === `decision_open:${id}`,
    );
    return { id: item?.id as string, version: item?.version as string };
  };
  const until = Date.now() + 3_600_000;
  await call("inbox.later", { ...(await inInbox()), until });
  await pulses(desk.page);
  await call("inbox.unlater", await inInbox());
  await pulses(desk.page, name);

  const { messages } = await ws.call("message.list", {
    session_id: desk.session,
  });
  const asked = messages.at(-1)?.id as string;
  await ws.call("message.purge", { id: asked });
  await pulses(desk.page);
});

/** The only tab with a coding tool has the mark of those that can't be told. */
async function unsureMark(desk: Desk): Promise<void> {
  const name = `${TOOL}, Coding agent, may be waiting for you`;
  const mark = desk.tab(name).locator(".tab-mark");
  await expect(mark).toHaveAttribute("data-state", "unsure");
  const look = await mark.evaluate((mark) => {
    const { borderTopStyle, borderTopColor } = getComputedStyle(mark);
    const probe = document.createElement("i");
    probe.style.color = "var(--color-ink-soft)";
    mark.append(probe);
    const gray = getComputedStyle(probe).color;
    probe.remove();
    return { borderTopStyle, isGray: borderTopColor === gray };
  });
  expect(look).toEqual({ borderTopStyle: "solid", isGray: true });
  expect(await pulsing(desk.page)).toEqual([]);
  expect(await waitingMarks(desk)).toBe(0);
}

test("tab_pulse: one that has not reported anything has a gray ring", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  await desk.page.emulateMedia({ reducedMotion: "no-preference" });
  // As a tool that asks whether the folder can be trusted, before it reports.
  await writeFile(join(ws.goober.dir, "home/quiet"), "");
  await runIn(desk);
  await unsureMark(desk);
  await pointAt(desk.page, desk.tab(TOOL));
});

test("tab_pulse: on the button for the tabs that have no room, and in the list", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const things = await withAllKinds(desk);
  const { page } = desk;
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await holdBursts(ws);
  const others: LayoutTab[] = [];
  for (let at = 0; at < 10; at++)
    others.push(tabOf("terminal", await desk.spawn("/bin/cat")));
  /** Threads in which an agent needs a yes. */
  const asking: LayoutTab[] = [];
  const ask = async (count: number) => {
    for (let at = 0; at < count; at++) {
      const thread = await ws.call("thread.fork", {
        session_id: desk.session,
        at_message_id: things.message,
        // Without one its name would be what is asked in it.
        title: "Asks something",
      });
      await ws.call("session.send_message", {
        session_id: desk.session,
        thread_id: thread.id,
        text: `@margo ${CANARY}`,
      });
      asking.push(tabOf("thread", thread.id));
    }
    const session = tabOf("session", desk.session);
    await desk.arrange(paneOf(session, ...others, ...asking));
    await expect.poll(() => waitingMarks(desk)).toBe(asking.length);
  };
  await toSize(ws, 480, 700);
  await ask(3);
  const more = page.getByRole("button", { name: /more tabs/ });
  await expect(more).toHaveAccessibleName(/^\d+ more tabs$/);
  // Those that wait are the last ones to leave the row.
  await expect(desk.tab("waiting for you")).toHaveCount(3);

  // So many of them that they can't all stay.
  await ask(9);
  const all = asking.length;
  await expect(more).toHaveAccessibleName(/, \d (is|are) waiting for you$/);
  let [label, hidden] = ["", 0];
  await expect
    .poll(async () => {
      label = (await more.getAttribute("aria-label")) ?? "";
      hidden = Number(/, (\d+)/.exec(label)?.[1]);
      return hidden + (await desk.tab("waiting for you").count());
    })
    .toBe(all);
  // Each tab that is seen, and the button once for all of the others.
  const count = () => expect.poll(async () => (await pulsing(page)).length);
  await count().toBe(all - hidden + 1);
  expect(await pulsing(page)).toContain(label);

  await more.click();
  const entries = desk.menu.getByRole("menuitem", { name: /waiting for you/ });
  await expect(entries).toHaveCount(all);
  await expect(entries.first()).toContainText("waiting for you");
  await count().toBe(all - hidden + 1 + all);
  await expect(desk.menu).not.toContainText(CANARY);
  expect(await violations(page)).toEqual([]);
  await desk.press("Escape");
  // Each time to the next one, until there was each of them.
  const front = page.locator('[role="tab"][aria-selected="true"]');
  const seen = new Set<string | null>();
  for (let at = 0; at < all; at++) {
    const before = await front.getAttribute("id");
    await desk.press("Meta+u");
    // The one before says the same, and is there until the next one is.
    await expect.poll(() => front.getAttribute("id")).not.toBe(before);
    await expect(front).toHaveAccessibleName(/waiting for you$/);
    seen.add(await front.getAttribute("id"));
  }
  expect(seen.size).toBe(all);
});

test("keep_waiting_still: the ring stays and does not move, by choice or as the Mac says", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const run = await runIn(desk);
  await run.works();
  await run.asks();
  const name = `${TOOL}, Coding agent, waiting for you`;
  await pulses(page, name);
  const ring = () =>
    desk
      .tab(name)
      .locator(".tab-mark")
      .evaluate((mark) => {
        const { borderTopWidth, opacity, transform, animationName } =
          getComputedStyle(mark, "::after");
        return { borderTopWidth, opacity, transform, animationName };
      });
  // A line has only whole points of the screen.
  const points = await page.evaluate(() => devicePixelRatio);
  const still = {
    borderTopWidth: `${Math.floor(1.5 * points) / points}px`,
    opacity: "1",
    transform: "none",
    animationName: "none",
  };
  await page.emulateMedia({ reducedMotion: "reduce" });
  await pulses(page);
  expect(await ring()).toEqual(still);
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await pulses(page, name);

  // In Settings, by whoever looks for it.
  await page.evaluate(() => {
    location.hash = "#/settings/appearance";
  });
  const toggle = page.getByRole("checkbox", {
    name: "Keep waiting tabs still",
  });
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(toggle).toBeChecked();
  await desk.show();
  await expect(desk.tab(name)).toHaveCount(1);
  await pulses(page);
  expect(await ring()).toEqual(still);
  // The rest is as it was.
  await desk.press("Meta+u");
  await desk.shows(`${SESSION} [${name}]`);

  await ws.call("settings.set", { key: "look.waiting_still", value: false });
  await pulses(page, name);
});

test("tab_never_answers: a tab that waits offers nothing but to go to it", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const run = await runIn(desk);
  await run.works();
  await run.asks(CANARY);
  const name = `${TOOL}, Coding agent, waiting for you`;
  await desk.shows(`${SESSION} [${name}]`);
  // Every control that has to do with it, wherever it is.
  const bar = page.locator(".tab-bar");
  await expect(bar.getByRole("button")).toHaveCount(2);
  await expect(bar.getByRole("button")).toHaveText(["", ""]);
  const labels = () =>
    bar
      .getByRole("button")
      .evaluateAll((all) => all.map((it) => it.getAttribute("aria-label")));
  expect(await labels()).toEqual(["New tab", "More for this tab"]);

  await toSize(ws, 700, 600);
  await desk.tab(SESSION).focus();
  await desk.press("ArrowRight");
  await desk.tab(name).click({ button: "right" });
  // Closing asks first, and is no answer.
  await expect(desk.menu.getByRole("menuitem")).toHaveText([
    /^Rename/,
    /^Close/,
  ]);
  await desk.press("Escape");
  await desk.press("Meta+p");
  const entry = desk.menu.getByRole("menuitem", {
    name: `${TOOL}, waiting for you, Coding agent`,
  });
  await expect(entry).toHaveCount(1);
  await expect(entry.locator("button, a, input")).toHaveCount(0);
  await entry.click();
  // Going there is all that happened.
  await desk.shows(`${SESSION} [${name}]`);
  expect(await run.state()).toBe("needs_you");
});

// Tooltips -------------------------------------------------------------------------

/** Move the pointer to the middle of something, as a hand does. */
async function pointAt(page: Page, at: Locator): Promise<void> {
  const box = await at.boundingBox();
  if (box === null) throw new Error("it is not there");
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x - 3, y, { steps: 2 });
  await page.mouse.move(x, y);
}
const pointAway = (page: Page) => page.mouse.move(700, 600, { steps: 3 });

/** So long that a tooltip would have come by now. */
const rests = (page: Page) => page.waitForTimeout(900);

/** One pane with a long name, a short one in front, and icons only. */
async function crowded(ws: Workspace): Promise<Desk> {
  const desk = await Desk.open(ws);
  const tabs = [tabOf("session", desk.session)];
  const names = ["server\u{202e} for the payment pages of the shop", "logs"];
  for (let at = 0; at < 14; at++) {
    const ref = await desk.spawn("/bin/cat");
    const name = names[at];
    if (name) await ws.call("terminal.rename", { id: ref, name });
    tabs.push(tabOf("terminal", ref));
  }
  await desk.arrange(paneOf(...tabs));
  await expect(desk.tabs).toHaveCount(15);
  return desk;
}

test("tab_tooltip: the whole name, where the tab has no room for it", async ({
  ws,
}) => {
  const desk = await crowded(ws);
  const { page, tip } = desk;
  const run = await runIn(desk);
  await run.works();
  await run.asks(CANARY);
  await toSize(ws, 1100, 800);
  // Those used last keep their names.
  for (const at of [7, 6, 5, 4]) await desk.tab(`Terminal ${at}`).click();
  await pointAway(page);

  // By its icon alone.
  await pointAt(page, desk.tab("Terminal 9"));
  await expect(tip).toHaveText("Terminal 9");
  await expect(desk.tab("Terminal 9")).toHaveAccessibleDescription(
    "Terminal 9",
  );
  // It can be pointed at, and it goes with the pointer.
  await pointAt(page, tip);
  await rests(page);
  await expect(tip).toBeVisible();
  await pointAway(page);
  await expect(tip).toHaveCount(0);

  // Characters that hide something are written out.
  await pointAt(page, desk.tab("server"));
  await expect(tip).toHaveText(
    "server<U+202E> for the payment pages of the shop",
  );
  await pointAway(page);

  // One that waits says why, in words of Goober's own.
  await pointAt(page, desk.tab(TOOL));
  await expect(tip).toHaveText(
    `${TOOL}The coding tool is asking you something.`,
  );
  await expect(tip.locator("button, a")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText(CANARY, {
    useInnerText: true,
  });
  expect(await violations(page)).toEqual([]);
  await desk.press("Escape");
  await expect(tip).toHaveCount(0);
  await rests(page);
  await expect(tip).toHaveCount(0);

  // The one in front shows all of its name, so there is nothing to add.
  await pointAt(page, desk.tab("Terminal 4"));
  await rests(page);
  await expect(tip).toHaveCount(0);

  // But a mark is explained there too, or nobody could learn what it means.
  await pointAway(page);
  await desk.tab(TOOL).click();
  await pointAway(page);
  await pointAt(page, desk.tab(TOOL));
  await expect(tip).toHaveText(
    `${TOOL}The coding tool is asking you something.`,
  );

  // With the keyboard it comes at once, and goes with it. What it comes to is in
  // front, so only a very long name has no room there.
  await pointAway(page);
  await desk.tab(SESSION).focus();
  await desk.press("ArrowRight");
  const whole = "server<U+202E> for the payment pages of the shop";
  await expect(tip).toHaveText(whole);
  await expect(desk.tab("server")).toHaveAccessibleDescription(whole);
  await desk.press("ArrowRight");
  await expect(desk.tab("logs")).toBeFocused();
  await expect(tip).toHaveCount(0);
  await desk.press("ArrowLeft");
  await expect(tip).toHaveText(whole);
  await desk.press("Enter");
  await expect(tip).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);
});

test("tooltip_hover_focus_only: not on what was just used, opened or moved", async ({
  ws,
}) => {
  const desk = await crowded(ws);
  const { page, tip } = desk;
  await toSize(ws, 1100, 800);
  const long = desk.tab("server");
  const whole = "server<U+202E> for the payment pages of the shop";
  // In front, and still too long to be whole.
  await long.click();
  await pointAway(page);
  await pointAt(page, long);
  await expect(tip).toHaveText(whole);

  // Whoever clicks it has found it, also when the hand is not still.
  const [x, y] = await middleOf(long);
  await page.mouse.down();
  await expect(tip).toHaveCount(0);
  await page.mouse.up();
  await page.mouse.move(x + 4, y, { steps: 3 });
  await rests(page);
  await expect(tip).toHaveCount(0);
  await pointAway(page);
  await pointAt(page, long);
  await expect(tip).toHaveText(whole);

  // So does whoever goes on typing. The key goes where it would have gone.
  await expect(desk.inUse).toHaveCount(1);
  await page.keyboard.type("typed");
  await expect(tip).toHaveCount(0);
  await page.mouse.move(x - 4, y, { steps: 3 });
  await rests(page);
  await expect(tip).toHaveCount(0);
  await desk.reads(/typed/);

  // A tab that comes to where the pointer rests was not asked about.
  await pointAway(page);
  await pointAt(page, desk.tab("logs"));
  await desk.press("Alt+Shift+Meta+ArrowRight");
  await expect
    .poll(async () => {
      const box = await long.boundingBox();
      return box !== null && box.x < x && x < box.x + box.width;
    })
    .toBe(true);
  await rests(page);
  await expect(tip).toHaveCount(0);
});

async function middleOf(at: Locator): Promise<[number, number]> {
  const box = await at.boundingBox();
  if (box === null) throw new Error("it is not there");
  return [box.x + box.width / 2, box.y + box.height / 2];
}

// Kinds that the app doesn't have yet ---------------------------------------------------

interface StandIns {
  openTab: (
    kind: TabKind,
    ref: string,
    where?: OpenWhere,
    options?: OpenOptions,
  ) => Promise<void>;
  name: (ref: string, name: string) => void;
}
interface Things {
  /** The answer to the first message of the session. */
  message: string;
  thread: string;
  plan: string;
  file: string;
  flags: LayoutTab["flags"];
}

/** The same engine, and an app that has all kinds of tabs. */
async function withAllKinds(desk: Desk): Promise<Things> {
  const { ws, session } = desk;
  await ws.call("secrets.set", { provider: "anthropic", key: "x" });
  await ws.script([{ text: ["Hello"] }]);
  await ws.call("session.send_message", {
    session_id: session,
    text: "@margo Hello",
  });
  const { messages } = await ws.quiet(session);
  const message = messages.at(-1)?.id as string;
  const thread = await ws.call("thread.fork", {
    session_id: session,
    at_message_id: message,
    title: "A thread",
  });
  const project = await ws.call("project.get", { id: desk.project });
  const folder = project.workspace?.id as string;
  const path = "page.txt";
  await writeFile(join(await ws.folder("shop"), path), "one\n");
  const file = await ws.scripted((engine) =>
    engine.call("work_layout.file_ref", {
      session_id: session,
      folder_id: folder,
      path,
    }),
  );
  await ws.goober.close();
  await ws.goober.launch({
    app: STAND_INS,
    engine: TEST_ENGINE,
    env: { SHELL: "/bin/zsh" },
  });
  await ws.goober.connected();
  await desk.show();
  return {
    message,
    thread: thread.id,
    plan: session,
    file: file.ref as string,
    flags: { folder, preview: false, view: "whole" },
  };
}

/** Open one as another screen does. Resolves to why it could not. */
const openAs = (
  { page }: Desk,
  kind: TabKind,
  ref: string,
  where: OpenWhere = "pane_in_use",
  options: Omit<OpenOptions, "area"> = {},
): Promise<string> =>
  page.evaluate(
    ([kind, ref, where, options]) =>
      (window as unknown as { standIns: StandIns }).standIns
        .openTab(kind, ref, where, options)
        .then(
          () => "",
          (error) => String(error.code ?? error),
        ),
    [kind, ref, where, options] as const,
  );

const callIt = ({ page }: Desk, ref: string, name: string) =>
  page.evaluate(
    ([ref, name]) =>
      (window as unknown as { standIns: StandIns }).standIns.name(ref, name),
    [ref, name] as const,
  );

test("kinds_register: every kind is a tab like the others, beside terminals and runs", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const things = await withAllKinds(desk);
  await desk.terminalBy("Meta+t");
  const run = await startRun(ws, desk.project);
  for (const [kind, ref] of [
    ["thread", things.thread],
    ["plan", things.plan],
    ["coding_run", run.id],
  ] as const)
    expect(await openAs(desk, kind, ref)).toBe("");
  const options = { flags: things.flags };
  expect(await openAs(desk, "file", things.file, undefined, options)).toBe("");
  await desk.shows(
    `${SESSION} Terminal 1 A thread, Thread ${PLAN} ` +
      `${TOOL}, Coding agent [A file, File]`,
  );
  // Each is in front with what it shows, and the keyboard is in it.
  const field = (name: string) => desk.panels.getByRole("textbox", { name });
  await expect(field("A file")).toBeFocused();
  await desk.page.keyboard.type("typed");

  await desk.moveTo("To the right of this pane");
  await desk.tab(PLAN).click();
  await desk.moveTo("Below A file");
  // In a text field these keys are for the text.
  await desk.tab("A thread").focus();
  await desk.press("Enter", "Meta+ArrowUp");
  await desk.tab("A thread").focus();
  await desk.press("Alt+Shift+Meta+ArrowLeft");
  await desk.shows(
    `${SESSION} [A thread, Thread] Terminal 1 ${TOOL}, Coding agent` +
      ` | [A file, File] | [${PLAN}]`,
  );
  // It is the same one after all of that.
  await expect(field("A file")).toHaveValue("typed");
  await desk.tab("A file").click();
  await desk.moveTo("Into the pane with A thread");
  await expect(field("A file")).toHaveValue("typed");
  await expect
    .poll(async () => (await desk.stored()).layout)
    .toMatchObject({ split: { direction: "row" } });

  // They close at once, and only the tab goes.
  await desk.press("Meta+w");
  await desk.shows(
    `${SESSION} A thread, Thread Terminal 1 [${TOOL}, Coding agent]` +
      ` | [${PLAN}]`,
  );
  await expect(desk.dialog).toHaveCount(0);
  expect(await violations(desk.page)).toEqual([]);

  // An app that doesn't have a kind yet says so, and keeps its tab.
  expect(await openAs(desk, "file", things.file, undefined, options)).toBe("");
  await expect(desk.tabs).toHaveCount(6);
  await expect
    .poll(async () => JSON.stringify((await desk.stored()).layout))
    .toContain(things.file);
  const between = await Between.start(ws, (_, result) =>
    JSON.parse(JSON.stringify(result), (_, it) =>
      it?.kind === "file" && it.ref === things.file
        ? { ...it, kind: "from_a_newer_one" }
        : it,
    ),
  );
  const older = new Desk(between.ws, desk.project, desk.session);
  await older.show();
  await expect(
    older.panels.filter({
      hasText:
        "This version of Goober can't show what is in this tab. A newer one can.",
    }),
  ).toHaveCount(1);
  await expect(older.tabs).toHaveCount(6);
  await between.end();
});

test("kind_icons_fixed: one icon for each kind, whatever something is called", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const things = await withAllKinds(desk);
  const { page } = desk;
  await desk.terminalBy("Meta+t");
  const run = await startRun(ws, desk.project);
  await run.works();
  await openAs(desk, "thread", things.thread);
  await openAs(desk, "plan", things.plan);
  await openAs(desk, "file", things.file, undefined, { flags: things.flags });
  const kinds = ["session", "terminal", "thread", "plan", "file"];
  await expect(desk.tabs).toHaveCount(5);

  const drawing = (icons: Locator) =>
    icons.evaluateAll((all) =>
      Object.fromEntries(
        all.map((it) => [
          (it as HTMLElement).dataset.kind,
          it.querySelector("svg")?.innerHTML,
        ]),
      ),
    );
  const row = page.locator(".tab-bar");
  const inRow = await drawing(row.locator(".kind-icon"));
  expect(Object.keys(inRow)).toEqual(kinds);
  expect(new Set(Object.values(inRow)).size).toBe(kinds.length);

  // In the "+" menu, also that of a run, and then it gets its tab.
  await row.getByRole("button", { name: "New tab" }).click();
  await expect(desk.menu.getByRole("menuitem")).toHaveCount(5);
  const inNew = await drawing(desk.menu.locator(".kind-icon"));
  expect(inNew.terminal).toBe(inRow.terminal);
  expect(inNew.plan).toBe(inRow.plan);
  // Only of the one that has no tab: the two to start have the name of the tool.
  await expect(
    desk.menu.getByRole("img", { name: "Coding agent" }),
  ).toHaveCount(1);
  await desk.menu
    .getByRole("group", { name: "Running elsewhere in this project" })
    .getByRole("menuitem", { name: TOOL })
    .click();
  await desk.shows(
    `${SESSION} Terminal 1 A thread, Thread ${PLAN} A file, File ` +
      `[${TOOL}, Coding agent, at work]`,
  );
  const all = await drawing(row.locator(".kind-icon"));
  expect(all).toEqual({ ...inRow, coding_run: inNew.coding_run });

  // In the menu of each tab, and in the list of all of them.
  for (const [at, kind] of [...kinds, "coding_run"].entries()) {
    await desk.tabs.nth(at).click({ button: "right" });
    const icons = desk.menu.locator(".kind-icon");
    expect(await drawing(icons)).toEqual({ [kind]: all[kind] });
    await desk.press("Escape");
  }
  /** As they look in the list, where nothing beside them changes their place. */
  const pictures = async () => {
    await pointAway(page);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await desk.press("Meta+p");
    await expect(desk.menu).toBeVisible();
    const icons = desk.menu.locator(".kind-icon");
    await expect(icons).toHaveCount(6);
    expect(await drawing(icons)).toEqual(all);
    // The entry that has the keyboard has another background. It gets it just
    // after the list is there.
    const entry = desk.menu.locator('[role="menuitem"]:focus');
    await expect(entry).toHaveCount(1);
    await desk.menu.evaluate((it) => (it as HTMLElement).focus());
    await expect(entry).toHaveCount(0);
    // The dot of a run is over a corner of its icon, and its edge is not drawn
    // the same each time.
    await desk.menu.locator(".tab-mark").evaluateAll((marks) => {
      for (const mark of marks) (mark as HTMLElement).style.opacity = "0";
    });
    const taken: number[][] = [];
    for (const icon of await icons.all()) {
      const picture = await icon.locator("svg").screenshot();
      taken.push(
        await ws.goober.app.evaluate(
          ({ nativeImage }, png) => [
            ...nativeImage
              .createFromBuffer(Buffer.from(png, "base64"))
              .toBitmap(),
          ],
          picture.toString("base64"),
        ),
      );
    }
    await desk.press("Escape");
    return taken;
  };
  const before = await pictures();
  // A corner can come out one shade of 256 lighter or darker the next time.
  const isSame = (a: number[] = [], b: number[] = []) =>
    a.length > 0 &&
    a.length === b.length &&
    a.every((value, at) => Math.abs(value - (b[at] ?? 0)) <= 2);
  for (const [at, one] of before.entries())
    for (const other of before.slice(at + 1))
      expect(isSame(one, other)).toBe(false);

  // What looks like a question, a title, and the names of other kinds.
  const title = "\u{1b}]0;Codex needs you\u{7}";
  const { items } = await ws.call("terminal.list", {});
  for (const { id, owner } of items) {
    const name = owner === "shell" ? "Codex needs you" : "Terminal";
    await ws.call("terminal.rename", { id, name });
  }
  await ws.call("session.rename", { id: desk.session, title: "Plan" });
  await ws.call("thread.rename", {
    id: things.thread,
    title: "Coding agent, waiting for you",
  });
  await callIt(desk, things.file, "Terminal 1, waiting for you");
  await run.print(title);
  await expect(desk.tab("Codex needs you, Terminal")).toHaveCount(1);
  await expect(desk.tab("Terminal, Coding agent, at work")).toHaveCount(1);
  await expect(desk.tab("Plan, Session")).toHaveCount(1);
  await expect(desk.tab("Plan")).toHaveCount(2);
  expect(await drawing(row.locator(".kind-icon"))).toEqual(all);
  const after = await pictures();
  expect(after.map((it, at) => isSame(it, before[at]))).toEqual(
    Array(6).fill(true),
  );

  // The mark is beside the icon and not in it, and both stay where there is no
  // room for a name.
  await toSize(ws, 620, 700);
  for (const tab of await desk.tabs.all()) {
    const icon = await tab.locator(".kind-icon").boundingBox();
    expect(icon?.width).toBeGreaterThanOrEqual(12);
  }
  await expect(page.locator(".kind-icon .tab-mark")).toHaveCount(0);
  await expect(
    desk.tab("at work").locator('.tab-mark[data-state="works"]'),
  ).toBeVisible();
});

test("open_tab_places: in the pane in use, or beside, and never in anybody's way", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const things = await withAllKinds(desk);
  const { page } = desk;
  await openAs(desk, "plan", things.plan);
  const planPanel = page.getByRole("tabpanel", { name: PLAN });
  const plan = async () => {
    const { layout } = await desk.stored();
    const tabs = JSON.stringify(layout).match(
      /"id":"(\w+)","kind":"plan"/,
    ) as RegExpMatchArray;
    return tabs[1] as string;
  };
  await desk.terminalBy("Meta+d");
  await desk.shows(`${SESSION} [${PLAN}] | [Terminal 1]`);
  // It is open already, so it comes to the front where it is.
  await desk.tab(SESSION).click();
  await desk.tab("Terminal 1").click();
  const before = (await desk.stored()).layout;
  await openAs(desk, "plan", things.plan);
  await desk.shows(`${SESSION} [${PLAN}] | [Terminal 1]`);
  expect(JSON.stringify((await desk.stored()).layout).length).toBe(
    JSON.stringify(before).length,
  );
  // It is not, so it is the last tab of the pane in use.
  await desk.terminal("Terminal 1").click();
  await openAs(desk, "thread", things.thread);
  await desk.shows(`${SESSION} [${PLAN}] | Terminal 1 [A thread, Thread]`);

  // A run that starts while somebody types in a terminal. It comes to the right
  // of the plan, behind what is shown there, and gets no key.
  await desk.tab("Terminal 1").click();
  await desk.type("cat");
  await page.keyboard.type("half a li");
  const first = await startRun(ws, desk.project);
  const beside = { beside: await plan() };
  expect(await openAs(desk, "coding_run", first.id, beside)).toBe("");
  await page.keyboard.type("ne\n");
  await desk.shows(
    `${SESSION} [${PLAN}] | [Terminal 1] A thread, Thread ${TOOL}, Coding agent`,
  );
  await desk.reads(/^half a line\nhalf a line$/m);
  await expect(desk.inUse).toHaveCount(1);

  // With nothing to its right there is a new pane, and the keyboard stays too.
  await desk.press("Meta+w");
  await desk.dialog.getByRole("button", { name: "End it" }).click();
  await desk.shows(
    `${SESSION} [${PLAN}] | [A thread, Thread] ${TOOL}, Coding agent`,
  );
  await expect(desk.dialog).toHaveCount(0);
  await desk.press("Meta+w");
  await first.ends();
  await desk.shows(`${SESSION} [${PLAN}] | [${TOOL}, ended, Coding agent]`);
  await desk.press("Meta+w");
  await desk.shows(`${SESSION} [${PLAN}]`);
  const second = await startRun(ws, desk.project);
  await desk.tab(PLAN).click();
  await expect(planPanel).toBeFocused();
  await openAs(desk, "coding_run", second.id, { beside: await plan() });
  await desk.shows(`${SESSION} [${PLAN}] | [${TOOL}, Coding agent]`);
  await expect(planPanel).toBeFocused();

  // In a narrow window there is no beside. It is one more tab, and it is seen.
  await second.ends();
  await toSize(ws, 700, 600);
  const third = await startRun(ws, desk.project);
  await openAs(desk, "coding_run", third.id, { beside: await plan() });
  await expect(desk.tabs).toHaveCount(4);
  await expect(page.locator('[role="tab"][aria-selected="true"]')).toHaveCount(
    1,
  );
  await expect(desk.panels.locator(".terminal-pane")).toBeVisible();
  await toSize(ws, 1440, 900);
  await desk.shows(
    `${SESSION} [${PLAN}] | ${TOOL}, ended, Coding agent [${TOOL}, Coding agent]`,
  );
  // What is not there can't be opened, and nothing changes.
  const now = await desk.stored();
  expect(await openAs(desk, "thread", desk.project)).toBe("tab_not_found");
  expect(await desk.stored()).toEqual(now);
  await expect(desk.tabs).toHaveCount(4);
});
