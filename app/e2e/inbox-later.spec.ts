// What isn't in the number of what waits: things that the user has put off, and
// news. They are at the end of Home, and nothing there is lost.

import type { Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import { quietShell } from "./terminals.ts";
import { installTool, startRun } from "./tools.ts";
import {
  answerOn,
  askDecision,
  askToSpend,
  come,
  countOn,
  failSetup,
  goesOnIn,
  goHome,
  headingOn,
  inboxOf,
  itemOn,
  linesOn,
  listOn,
  mergeThread,
  talkAway,
  toastOn,
  waitsFor,
} from "./waiting.ts";
import {
  expect,
  expectReachable,
  test,
  violations,
  type Workspace,
} from "./workspace.ts";

const HOUR = 3_600_000;

const menu = (page: Page) => page.getByRole("menu", { name: "Later" });
const choices = (page: Page) => menu(page).getByRole("menuitem");
const later = (page: Page) => page.getByRole("region", { name: "Later" });
const news = (page: Page) => page.getByRole("region", { name: "News" });
const laterButton = (page: Page) =>
  itemOn(page).getByRole("button", { name: "Later" });

/** The engine has put it off a moment after the click. */
async function untilOf(ws: Workspace, id: string) {
  await expect
    .poll(async () => (await inboxOf(ws)).later.map((item) => item.id))
    .toContain(id);
  const item = (await inboxOf(ws)).later.find((item) => item.id === id);
  return item?.later?.until ?? null;
}

test("inbox_later: put off it doesn't count, is listed, and can be taken back", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const first = await askDecision(ws, session, "Which color?");
  await askDecision(ws, session, "Which size?");
  await come(page);
  await laterButton(page).click();
  await expect(choices(page)).toHaveText([
    /^In an hour/,
    /^(Tomorrow|This) morning/,
    /^In a week/,
  ]);
  const before = Date.now();
  await choices(page).first().click();

  // The next one is open, and the keyboard is on no answer.
  await expect(headingOn(page)).toHaveText("Which size?");
  await expect(itemOn(page)).toBeFocused();
  await expect(countOn(page)).toHaveText("1 waiting");
  const until = await untilOf(ws, first.id);
  expect(Math.abs((until as number) - before - HOUR)).toBeLessThan(HOUR / 2);
  await expect(toastOn(page)).toContainText("Until then it is under Later.");
  await expect(later(page)).toContainText("Which color?");
  await expect(later(page)).toContainText(/Back (tomorrow )?at \d/);

  // Undo is for who put it off by mistake, so it is open again.
  await toastOn(page).getByRole("button", { name: "Undo" }).click();
  await expect(headingOn(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();
  await expect(countOn(page)).toHaveText("2 waiting");
  await expect(later(page)).toHaveCount(0);
  expect((await inboxOf(ws)).later).toEqual([]);
});

test("inbox_later_keys: with the keyboard alone, and no key of the menu is an answer", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const item = await askDecision(ws, session, "Which color?");
  await come(page);
  // The number keys work by now, so only the menu can keep one from it.
  await answerOn(page, "Choose answer 1");
  await goesOnIn(itemOn(page)).uncheck();
  await itemOn(page).focus();
  await expect(itemOn(page)).toContainText("Press 1 or 2 to choose.");
  await page.keyboard.press("l");
  await expect(choices(page).first()).toBeFocused();
  for (const key of ["1", "2", "l"]) await page.keyboard.press(key);
  await page.keyboard.press("Escape");
  await expect(menu(page)).toHaveCount(0);
  await expect(itemOn(page)).toBeFocused();
  expect((await inboxOf(ws)).items.map(({ id }) => id)).toEqual([item.id]);

  await page.keyboard.press("l");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  expect(await untilOf(ws, item.id)).not.toBeNull();
  // Nothing is left that waits, and that is where the keyboard is.
  await expect(page.getByRole("heading", { level: 2 }).first()).toHaveText(
    "Nothing is waiting for you",
  );
  await expect(countOn(page)).toHaveCount(0);
  const back = later(page).getByRole("button", { name: "Bring it back" });
  await expect(back).toHaveAccessibleDescription(/Which color\?.*Back/);
  await back.press("Enter");
  await expect(headingOn(page)).toHaveText("Which color?");
  await expect(itemOn(page)).toBeFocused();
});

test("inbox_later_again: a menu that is opened again right away has the keyboard too", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const item = await askDecision(ws, session, "Which color?");
  await come(page);
  await goesOnIn(itemOn(page)).uncheck();
  await itemOn(page).focus();
  await expect(itemOn(page)).toContainText("Press 1 or 2 to choose.");
  await page.keyboard.press("l");
  await expect(choices(page).first()).toBeFocused();
  // Both before the browser says that the first one was closed. It does that
  // later, and on a busy computer the next key can be there first.
  await menu(page).evaluate((it: HTMLElement) => {
    it.hidePopover();
    document.activeElement?.dispatchEvent(
      new KeyboardEvent("keydown", { key: "l", bubbles: true }),
    );
  });
  await expect(choices(page).first()).toBeFocused();
  await page.keyboard.press("1");
  await page.keyboard.press("ArrowDown");
  await expect(choices(page).nth(1)).toBeFocused();
  expect((await inboxOf(ws)).items.map(({ id }) => id)).toEqual([item.id]);
  await page.keyboard.press("Enter");
  expect(await untilOf(ws, item.id)).not.toBeNull();
});

test("inbox_later_choices: only what can change by itself waits for that, and is back then", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await ws.open("agents");
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks("pnpm install");
  const { id } = await waitsFor(ws, "run_asks");
  const { channel_id } = await ws.call("project.get", { id: desk.project });
  await failSetup(ws, channel_id);
  await askToSpend(ws, desk.session);
  await come(page);
  // All of them are on the list before one is looked for in it.
  await expect(countOn(page)).toHaveText("3 waiting");

  // Each kind says how it can wait, and the menu offers no more than that.
  const last = /When it changes/;
  for (const [title, count] of [
    // The one that is open says what it wants.
    [/Claude Code (waits for your answer|wants to run)/, 4],
    ["Agents wait for your yes to go on", 3],
    ["The setup of a workspace failed", 3],
  ] as const) {
    const line = linesOn(page).filter({ hasText: title });
    if ((await line.count()) > 0) await line.click();
    await expect(itemOn(page)).toContainText(title);
    await laterButton(page).click();
    await expect(choices(page)).toHaveCount(count);
    await expect(choices(page).filter({ hasText: last })).toHaveCount(
      count - 3,
    );
    await page.keyboard.press("Escape");
  }

  await linesOn(page)
    .filter({ hasText: "Claude Code waits for your answer" })
    .click();
  await laterButton(page).click();
  await choices(page).filter({ hasText: last }).click();
  expect(await untilOf(ws, id)).toBeNull();
  await expect(later(page)).toContainText("Back when it changes");
  await expect(countOn(page)).toHaveText("2 waiting");
  // Another question of the same build is something new.
  await run.answered();
  await run.asks("rm -rf build");
  await waitsFor(ws, "run_asks");
  await expect(countOn(page)).toHaveText("3 waiting");
  await expect(later(page)).toHaveCount(0);
});

test("inbox_later_elsewhere: another window puts one off that is open here", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const { id, version } = await askDecision(ws, session, "Which color?");
  await come(page);
  await answerOn(page, "Choose answer 1");
  // Its menu is for the item as it was, and it goes with it.
  await laterButton(page).click();
  await expect(menu(page)).toBeVisible();
  await ws.call("inbox.later", { id, version, until: Date.now() + HOUR });
  await expect(itemOn(page)).toContainText("This doesn't wait any more.");
  await expect(menu(page)).toHaveCount(0);
  await expect(laterButton(page)).toHaveCount(0);
  await expect(countOn(page)).toHaveCount(0);
  await expect(later(page)).toContainText("Which color?");
  // And it is on the list here as soon as it is back there.
  await ws.call("inbox.unlater", { id, version });
  await expect(countOn(page)).toHaveText("1 waiting");
  await answerOn(page, "Choose answer 1");
});

test("inbox_later_no_mark: agents that are put off wait nowhere, and can go on in their chat", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page, session } = desk;
  await ws.open("agents");
  await askToSpend(ws, session);
  const inSidebar = page.locator(".tree-session", { hasText: "Payment step" });
  const onHome = page.locator(".home-work .work-line", { hasText: "checkout" });
  const spends = "Agents wait for your yes to go on";
  const words = "waits for your answer";
  await expect(inSidebar).toContainText(words);
  await goHome(ws);
  await expect(onHome).toContainText(spends);
  await expect(page.locator(".home [data-waiting]")).not.toHaveCount(0);

  await laterButton(page).click();
  await choices(page).first().click();
  await expect(later(page)).toContainText("Agents wait for your yes to go on");
  await expect(inSidebar).toBeVisible();
  await expect(inSidebar).not.toContainText(words);
  await expect(onHome).toBeVisible();
  await expect(onHome).not.toContainText(spends);
  await expect(countOn(page)).toHaveCount(0);
  await expect(listOn(page)).toHaveAccessibleName("Nothing is waiting for you");
  await expect(page.locator("[data-waiting]")).toHaveCount(0);

  // The question is still in its chat, for whoever goes there after all.
  await desk.show();
  await expect(desk.tab("Payment step")).toHaveAccessibleName(
    "Payment step, Session",
  );
  const bar = page.locator('[data-bar="question"]');
  await expect(bar.getByRole("button")).toHaveText([/./, "Stop"]);
  await bar.getByRole("button", { name: "Stop" }).click();
  await expect(bar).toHaveCount(0);
  await expect.poll(async () => (await inboxOf(ws)).later).toEqual([]);
});

test("inbox_news:it is good to know, leads there, and doesn't count", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  await installTool(ws);
  const { page } = ws;
  const { session, project } = await talkAway(ws);
  await ws.open("home");
  await expect(page.locator(".home-work")).toBeVisible();
  await expect(news(page)).toHaveCount(0);
  const id = await mergeThread(ws, session, "Refunds");
  await expect(news(page).getByRole("listitem")).toHaveText([
    /^A thread was merged: Refunds/,
  ]);
  await expect(countOn(page)).toHaveCount(0);
  await expect(listOn(page)).toHaveCount(0);

  // A build that is over waits until somebody has looked at it.
  const run = await startRun(ws, project);
  await run.works();
  await run.fire("Stop");
  await run.ends();
  await waitsFor(ws, "run_finished");
  await expect(news(page).getByRole("listitem")).toHaveCount(1);
  await ws.call("coding_run.seen", { id: run.id });
  await expect(news(page).getByRole("listitem")).toHaveText([
    /^Claude Code is finished/,
    /^A thread was merged/,
  ]);
  await expect(news(page).locator("[data-waiting]")).toHaveCount(0);
  await expect(countOn(page)).toHaveCount(0);
  expect(await violations(page)).toEqual([]);
  await expectReachable(page);

  await news(page)
    .getByRole("button", { name: /Refunds/ })
    .click();
  await expect(page).toHaveURL(new RegExp(id));
});
