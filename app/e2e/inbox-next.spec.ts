// Command and U: to the next thing that waits, from wherever the user is, and the
// way back to what they were doing. With stand-ins for the provider and for the
// coding tools.

import type { Page } from "@playwright/test";
import { startRun, TOOL } from "./tools.ts";
import {
  askDecision,
  askToSpend,
  chooseInMenu,
  come,
  countOn,
  deskAway,
  failSetup,
  goesOnIn,
  headingOn as heading,
  inboxOf,
  itemOn,
  talkAway,
  toastOn as toast,
  waitsFor,
} from "./waiting.ts";
import { expect, test, toSize, type Workspace } from "./workspace.ts";

const NEXT = "Meta+u";
const nextOn = (page: Page) => page.locator("[data-next]");
const talkBox = (page: Page) => page.locator(".session-body textarea");
const backOn = (page: Page) =>
  page.locator(".top-bar").getByRole("button", { name: "Back" });

/** The window knows of as many as the engine has, before a key asks for one. */
const knows = (ws: Workspace, count: number) =>
  expect(countOn(ws.page)).toHaveAttribute("data-waiting-count", `${count}`);

test("inbox_next: from every screen, in the engine's order, around the end", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await ws.open("settings", "limits");
  await askDecision(ws, desk.session, "Which color?");
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks("pnpm install");
  await waitsFor(ws, "run_asks");
  await askToSpend(ws, desk.session);
  await knows(ws, 3);
  expect((await inboxOf(ws)).items.map(({ kind }) => kind)).toEqual([
    "run_asks",
    "burst_asks",
    "decision_open",
  ]);

  const isInRun = async () => {
    await expect
      .poll(() => desk.drawn())
      .toContain(`[${TOOL}, Coding agent, waiting for you]`);
    await expect(desk.inUse).toHaveCount(1);
  };
  await desk.press(NEXT);
  await isInRun();
  await desk.press(NEXT);
  // The same chat has asked for a decision too, which is answered on Home. This
  // is for the agents that are held in it.
  await expect
    .poll(() => desk.drawn())
    .toContain("[Payment step, Session, waiting for you]");
  await expect(talkBox(page)).toBeFocused();
  await desk.press(NEXT);
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();
  // Around the end.
  await desk.press(NEXT);
  await isInRun();

  // Nobody was answered and nothing was typed on the way.
  await desk.reads(/ready\s*$/);
  expect((await inboxOf(ws)).count.open).toBe(3);
});

test("inbox_next_back: over a terminal, and back to what was typed there", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await askDecision(ws, desk.session, "Which color?");
  await desk.terminalBy("Meta+t");
  await page.keyboard.type("echo half");
  await desk.reads(/echo half\s*$/);
  await knows(ws, 1);
  await desk.press(NEXT);
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toContainText(/Margo asked this .*in Payment/);
  // A number counts once there was time to read all of it.
  await goesOnIn(itemOn(page)).uncheck();
  await itemOn(page).focus();
  await expect(itemOn(page)).toContainText("to choose.");
  await desk.press("1");
  await expect(countOn(page)).toHaveCount(0);
  await expect(nextOn(page)).toHaveCount(0);

  // The way back is on the page, for whoever doesn't know the key for it.
  await backOn(page).click();
  await expect(desk.inUse).toHaveCount(1);
  await desk.type("-and-half");
  await desk.reads(/^half-and-half$/m);
  await expect(backOn(page)).toHaveCount(0);
});

test("inbox_next_back_from_tab: the way back is there in a terminal and in a chat too", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await desk.terminalBy("Meta+t");
  await page.keyboard.type("echo half");
  await desk.reads(/echo half\s*$/);
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks("pnpm install");
  await waitsFor(ws, "run_asks");
  await askToSpend(ws, desk.session);
  await knows(ws, 2);
  await expect(backOn(page)).toHaveCount(0);

  await desk.press(NEXT);
  await expect.poll(() => desk.drawn()).toContain(`[${TOOL}, `);
  await expect(backOn(page)).toBeVisible();
  await desk.press(NEXT);
  await expect(talkBox(page)).toBeFocused();
  // One for each time that the key was pressed.
  await backOn(page).click();
  await expect.poll(() => desk.drawn()).toContain(`[${TOOL}, `);
  await backOn(page).click();
  await expect.poll(() => desk.drawn()).toContain("[Terminal 1]");
  await expect(backOn(page)).toHaveCount(0);
  await expect(desk.inUse).toHaveCount(1);
  await desk.type("-and-half");
  await desk.reads(/^half-and-half$/m);
});

test("inbox_next_draft: a message that is begun is still there after it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await askDecision(ws, session, "Which color?");
  await askDecision(ws, session, "Which size?");
  await ws.open("projects", "session", session);
  await talkBox(page).fill("What I have begun");
  await knows(ws, 2);
  // Its own tab is in front, and what it asks is answered on Home all the same.
  await page.keyboard.press(NEXT);
  await expect(heading(page)).toHaveText("Which color?");
  await page.keyboard.press(NEXT);
  await expect(heading(page)).toHaveText("Which size?");
  await expect(itemOn(page)).toBeFocused();
  // One step back, however many they have looked at there.
  await chooseInMenu(ws, "back");
  await expect(talkBox(page)).toHaveValue("What I have begun");
  await expect(talkBox(page)).toBeFocused();
});

test("inbox_next_home: back on Home the same one is open", async ({ ws }) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await ws.open("agents");
  await askDecision(ws, desk.session, "Which color?");
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks("pnpm install");
  await waitsFor(ws, "run_asks");
  await knows(ws, 2);
  await come(page);
  await expect(heading(page)).toHaveText(
    "Claude Code wants to run this command",
  );
  // They have this one in front of them, and the next one is another one.
  await desk.press(NEXT);
  await expect(heading(page)).toHaveText("Which color?");
  await desk.press(NEXT);
  await expect(desk.inUse).toHaveCount(1);
  await chooseInMenu(ws, "back");
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();
  // And from there to where they were before all of this.
  await backOn(page).click();
  await expect(page.locator("h1")).toHaveText("Margo");
});

test("inbox_next_elsewhere: another session, and a thread that has no tab", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  const other = await desk.another("Receipts");
  await ws.script([{ text: ["Yes."] }]);
  await ws.call("session.send_message", {
    session_id: other.session,
    text: "@margo Is that so?",
  });
  const { messages } = await ws.quiet(other.session);
  const { id: thread } = await ws.call("thread.fork", {
    session_id: other.session,
    at_message_id: messages.at(-1)?.id as string,
    title: "Refunds",
  });
  await ws.call("limits.set", { burst_ask: { micro_usd: 1 } });
  await ws.call("session.send_message", {
    session_id: other.session,
    thread_id: thread,
    text: "@margo go on",
  });
  await waitsFor(ws, "burst_asks");
  await knows(ws, 1);
  await desk.press(NEXT);
  // The thread is in front, with the keyboard, and not its session.
  await expect
    .poll(() => desk.drawn())
    .toContain("[Refunds, Thread, waiting for you]");
  const box = page.locator(".thread textarea");
  await expect(box).toBeFocused();
  await expect(page.locator('[data-bar="question"]')).toBeVisible();
  expect((await inboxOf(ws)).count.open).toBe(1);

  // It is the only one, and they are there already.
  await page.locator(".tree-session", { hasText: "Receipts" }).focus();
  await desk.press(NEXT);
  await expect(toast(page)).toContainText("Nothing else is waiting for you.");
  await expect(box).toBeFocused();
});

test("inbox_next_answered: after one that is answered comes the one behind it", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await ws.open("agents");
  const names = ["Payment step", "Receipts", "Refunds"];
  await askToSpend(ws, desk.session);
  for (const [at, name] of names.entries()) {
    if (at === 0) continue;
    const { session } = await desk.another(name);
    await askToSpend(ws, session);
    await knows(ws, at + 1);
  }
  const isIn = (name: string | undefined) =>
    expect.poll(() => desk.drawn()).toBe(`[${name}, Session, waiting for you]`);
  await desk.press(NEXT);
  await isIn(names[0]);
  await desk.press(NEXT);
  await isIn(names[1]);
  await page
    .locator('[data-bar="question"]')
    .getByRole("button", { name: "Stop" })
    .click();
  await knows(ws, 2);
  await desk.press(NEXT);
  await isIn(names[2]);
  await desk.press(NEXT);
  await isIn(names[0]);
});

test("inbox_next_none: it says so when nothing waits", async ({ ws }) => {
  const { page } = ws;
  await talkAway(ws);
  await page.keyboard.press(NEXT);
  await expect(toast(page)).toContainText("Nothing is waiting for you.");
  await expect(page.locator("h1")).toHaveText("Margo");
});

test("inbox_next_held: one step for each time the key is pressed", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await askDecision(ws, session, "Which color?");
  await askDecision(ws, session, "Which size?");
  await knows(ws, 2);
  await page.keyboard.down("Meta");
  // Held down, a key comes again and again.
  for (let times = 0; times < 4; times++) await page.keyboard.down("u");
  await page.keyboard.up("u");
  await expect(heading(page)).toHaveText("Which color?");
  await page.keyboard.press("u");
  await page.keyboard.up("Meta");
  await expect(heading(page)).toHaveText("Which size?");
});

test("inbox_next_twice: the second press counts, however soon it comes", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await askDecision(ws, session, "Which color?");
  await askDecision(ws, session, "Which size?");
  await knows(ws, 2);
  // The first one is drawn a moment before it is known that the user is there.
  const led = await page.evaluate(async () => {
    const away = location.hash;
    const title = () =>
      document.querySelector(".waiting-item h3")?.textContent ?? "";
    const press = () =>
      window.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "u",
          metaKey: true,
          cancelable: true,
        }),
      );
    // A turn of the page, which a timer would wait too long for.
    const turn = () =>
      new Promise<void>((done) => {
        const { port1, port2 } = new MessageChannel();
        port1.onmessage = () => done();
        port2.postMessage(undefined);
      });
    const until = async (is: () => boolean) => {
      while (!is()) await turn();
    };
    const pause = (ms: number) => new Promise((done) => setTimeout(done, ms));
    const titles: string[] = [];
    for (let round = 0; round < 40; round++) {
      location.hash = away;
      await until(() => title() === "");
      press();
      await until(() => title() !== "");
      for (let turns = round % 20; turns > 0; turns--) await turn();
      press();
      await pause(100);
      titles.push(title());
    }
    return titles;
  });
  expect(new Set(led)).toEqual(new Set(["Which size?"]));
});

test("inbox_next_menu: the menu of the Mac has it too", async ({ ws }) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await askDecision(ws, session, "Which color?");
  await knows(ws, 1);
  await chooseInMenu(ws, "next-waiting");
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();
});

test("inbox_next_asked: a window of the app is answered first, and the search is not one", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await askDecision(ws, desk.session, "Which color?");
  await desk.terminalBy("Meta+t");
  await desk.type("cat");
  await knows(ws, 1);
  // Something runs in it, so closing it asks.
  await desk.press("Meta+w");
  await expect(desk.dialog).toBeVisible();
  await desk.press(NEXT);
  await expect(desk.dialog).toContainText("once this is closed");
  await desk.press("Escape");
  await expect(desk.dialog).toHaveCount(0);

  await desk.press("Meta+k");
  await expect(page.getByRole("combobox")).toBeFocused();
  await desk.press(NEXT);
  await expect(desk.dialog).toHaveCount(0);
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();

  // The menu of an item is closed with it.
  await desk.press("l");
  await expect(desk.menu).toBeVisible();
  await desk.press(NEXT);
  await expect(desk.menu).toHaveCount(0);
  await expect(itemOn(page)).toBeFocused();
  await expect(toast(page)).toContainText("Nothing else is waiting for you.");
});

test("inbox_next_closed: right after a session was closed, not to what was asked in it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project, margo } = await talkAway(ws);
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Receipts",
    agents: [margo],
  });
  await askDecision(ws, session, "Which color?");
  await askDecision(ws, other, "Which size?");
  await knows(ws, 2);
  await ws.open("projects", "session", session, "settings");
  const close = page.getByRole("button", { name: "Close", exact: true });
  await close.evaluate(async (button: HTMLElement) => {
    button.click();
    await new Promise((resolve) => setTimeout(resolve));
    const key = { key: "u", metaKey: true, bubbles: true };
    document.body.dispatchEvent(new KeyboardEvent("keydown", key));
  });
  await expect(heading(page)).toHaveText("Which size?");
  await expect(itemOn(page)).toBeFocused();
  await expect(itemOn(page)).not.toContainText("This doesn't wait any more.");
  await knows(ws, 1);
});

test("inbox_next_button: beside the number on every screen, and there is room for it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await talkAway(ws);
  const { channel_id } = await ws.call("project.get", { id: project });
  await askDecision(ws, session, "Which color?");
  await failSetup(ws, channel_id);
  await knows(ws, 2);
  await toSize(ws, 720, 560);
  for (const path of [
    ["agents"],
    ["terminals"],
    ["settings", "limits"],
    ["projects", "project", project, "page"],
    ["projects", "session", session],
  ]) {
    await ws.open(...path);
    await expect(nextOn(page)).toBeInViewport({ ratio: 1 });
    const { width, height } = (await nextOn(page).boundingBox()) ?? {};
    expect(width).toBeGreaterThan(24);
    expect(height).toBeGreaterThan(24);
  }
  await nextOn(page).click();
  await expect(heading(page)).toHaveText("The setup of a workspace failed");
  // The keyboard is in the item and not on the button, so the next click goes on.
  await expect(itemOn(page)).toBeFocused();
  await nextOn(page).click();
  await expect(heading(page)).toHaveText("Which color?");
});

test("inbox_next_narrow: all of the top bar fits into the smallest window, with the largest text", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page } = desk;
  await askDecision(ws, desk.session, "Which color?");
  await askToSpend(ws, desk.session);
  await knows(ws, 2);
  // From somewhere else, so that it leads to their chat.
  await ws.open("agents");
  await desk.press(NEXT);
  await expect(backOn(page)).toBeVisible();
  const bar = page.locator(".top-bar");
  const count = bar.getByRole("link", { name: "2 waiting" });
  const newSession = bar.getByRole("link", { name: "New session" });
  const textSize = () =>
    count.evaluate((it) => Number.parseFloat(getComputedStyle(it).fontSize));
  const small = await textSize();
  for (const text of ["usual", "largest"]) {
    if (text === "largest") {
      await ws.call("settings.set", { key: "look.size", value: 22 });
      await expect.poll(textSize).toBeGreaterThan(1.2 * small);
    }
    for (const width of [860, 800, 799, 480]) {
      await toSize(ws, width, 400);
      for (const button of [backOn(page), count, nextOn(page), newSession])
        await expect(button).toBeInViewport({ ratio: 1 });
      const isWider = await page.evaluate(() => {
        const { scrollWidth, clientWidth } = document.documentElement;
        return scrollWidth > clientWidth;
      });
      expect(isWider, `${text}, ${width}`).toBe(false);
      // Where they are can still be read, and is not cut by what is beside it.
      const place = bar.locator("[aria-current]");
      await expect(place).toHaveText("Payment step");
      await expect(place).toBeInViewport({ ratio: 0.98 });
      const { width: room } = (await place.boundingBox()) ?? {};
      expect(room, `${text}, ${width}`).toBeGreaterThan(60);
    }
  }
});
