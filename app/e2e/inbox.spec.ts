// What waits for the user, on Home: that it is all there in the engine's order,
// that it can be answered right there, and that nothing is answered by accident.
// With stand-ins for the provider and for the coding tools.

import type { Decision, InboxItem, Method } from "@goober/protocol";
import type { Locator, Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import { changeOf, onBranch, partOf, put } from "./drawer.ts";
import { quietShell } from "./terminals.ts";
import { installTool, startRun } from "./tools.ts";
import {
  answerOn,
  askDecision,
  askToSpend,
  chooseInMenu,
  come,
  countOn,
  failSetup,
  goesOnIn,
  goHome,
  headingOn as heading,
  inboxOf,
  itemOn,
  linesOn,
  listOn,
  talkAway,
  toastOn as toast,
  waitsFor,
} from "./waiting.ts";
import {
  expect,
  expectReachable,
  git,
  test,
  toSize,
  violations,
  type Workspace,
} from "./workspace.ts";

/** What the engine has, asked by another client. */
async function decisionOf(ws: Workspace, item: InboxItem): Promise<Decision> {
  const method: Method = "decisions.get";
  const id = item.about.decision_id;
  const outcome = await ws.goober.call(method, { id });
  if ("error" in outcome) throw new Error(JSON.stringify(outcome.error));
  return (outcome.result as { value: Decision }).value;
}
const chosen = async (ws: Workspace, item: InboxItem) =>
  (await decisionOf(ws, item)).decided?.position ?? null;
/** The engine has the answer a moment after the click. */
const isChosen = (ws: Workspace, item: InboxItem, position: number) =>
  expect.poll(() => chosen(ws, item)).toBe(position);

/**
 * Lets the clock of the page go on, which stands still otherwise, until
 * something is so. The page begins to count a moment after a thing is drawn, so
 * one long step could be over before that.
 */
const timePasses = (page: Page, isSo: (page: Page) => Promise<boolean>) =>
  expect
    .poll(async () => {
      await page.clock.runFor(100);
      return isSo(page);
    })
    .toBe(true);
/** A number counts now, and a button does. */
const isRead = async (page: Page) =>
  /Press 1 or 2 to choose\./.test(await itemOn(page).innerText());
const isReady = (button: Locator) => async () =>
  (await button.getAttribute("data-ready")) === "true";

const box = (page: Page) => page.locator(".home-card textarea");
const inView = (page: Page, selector: string) =>
  page.locator(selector).evaluate((it) => {
    const { x, y, width, height } = it.getBoundingClientRect();
    const middle = document.elementFromPoint(x + width / 2, y + height / 2);
    return y >= 0 && y + height <= innerHeight && it.contains(middle);
  });

test("inbox_nothing: Home is as it was for somebody with nothing to answer", async ({
  ws,
}) => {
  const { page } = ws;
  await talkAway(ws);
  await ws.open("home");
  await expect(page.getByRole("heading", { level: 1 })).toContainText("Robin");
  await expect(page.locator(".home-picture canvas")).toBeVisible();
  await expect(box(page)).toBeFocused();
  await expect(listOn(page)).toHaveCount(0);
  await expect(countOn(page)).toHaveCount(0);
  await expect(page.locator(".waiting-came")).toHaveCount(0);
});

test("inbox_decision: it is answered on Home, and says that nobody goes on", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const item = await askDecision(ws, session, "Where do we keep it?", [
    "- With us",
    "- Nowhere | by @finch",
    "take: 2 | because: what we don't have can't be lost",
  ]);
  await expect(countOn(page)).toHaveText("1 waiting");
  await come(page);
  await expect(listOn(page)).toHaveAccessibleName(
    "One thing is waiting for you",
  );
  await expect(heading(page)).toHaveText("Where do we keep it?");
  const all = itemOn(page);
  await expect(all).toContainText(
    "Margo asked this and wrote both answers in Payment step.",
  );
  await expect(all).toContainText(/Margo says it is .Finch.'s idea/);
  await expect(all).toContainText("Margo would take answer 2, because:");
  await expect(goesOnIn(all)).toBeChecked();
  await expect(all).toContainText(/The reply costs \$[\d.]+ at most/);
  await expect(all).toContainText(
    /The number keys are off while .*Margo.* goes on/,
  );
  // No answer looks better, also not the one that Margo would take.
  await expect(all.locator("[data-answer]")).toHaveCount(2);
  await expect(all.locator(".button-main")).toHaveCount(0);
  // Nothing has the keyboard that a key could press.
  await expect(all.locator(":focus")).toHaveCount(0);

  const before = (await ws.requests()).length;
  await ws.script([{ text: ["Nowhere it is."] }]);
  await (await answerOn(page, "Choose answer 2")).click();
  await isChosen(ws, item, 2);
  await expect(toast(page)).toContainText(
    /You chose answer 2\. .*Margo.* goes on with it\./,
  );
  await expect(listOn(page)).toHaveAccessibleName("Nothing is waiting for you");
  await expect(listOn(page).getByRole("heading")).toBeFocused();
  await expect(countOn(page)).toHaveCount(0);
  expect((await inboxOf(ws)).items).toEqual([]);

  await toast(page).getByRole("link", { name: "Open chat" }).click();
  // The one that asked has the answer and goes on, and nobody else does.
  await expect(page.locator(".session-body")).toContainText("Nowhere it is.");
  await ws.quiet(session);
  expect(await ws.requests()).toHaveLength(before + 1);
});

test("inbox_only_tells: without that nobody writes, for the ones after it too", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const first = await askDecision(ws, session, "Which color?");
  const second = await askDecision(ws, session, "How big?");
  await come(page);
  const before = (await ws.requests()).length;
  await goesOnIn(itemOn(page)).uncheck();
  await expect(itemOn(page)).not.toContainText("The reply costs");
  await (await answerOn(page, "Choose answer 1")).click();
  await isChosen(ws, first, 1);
  await expect(heading(page)).toHaveText("How big?");
  await expect(goesOnIn(itemOn(page))).not.toBeChecked();
  await (await answerOn(page, "Choose answer 2")).click();
  await isChosen(ws, second, 2);
  await ws.quiet(session);
  expect(await ws.requests()).toHaveLength(before);
});

test("inbox_question: the link leads to the message that asked", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await askDecision(ws, session, "Which color?");
  await goHome(ws);
  await itemOn(page).getByRole("link", { name: "Payment step" }).click();
  await expect(page.locator(".session-body")).toContainText("Which color?");
  await page.goBack();
  await expect(heading(page)).toHaveText("Which color?");
});

test("inbox_numbers: a number answers a decision once there was time to read it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const first = await askDecision(ws, session, "Which color?");
  const second = await askDecision(ws, session, "How big?", [
    "- Small",
    "- Large",
  ]);
  await expect(countOn(page)).toHaveText("2 waiting");
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1_000);
  await come(page);
  await expect(heading(page)).toHaveText("Which color?");
  // Whatever costs money takes a click.
  await timePasses(page, async () =>
    (await itemOn(page).innerText()).includes("The number keys are off"),
  );
  await itemOn(page).focus();
  await page.clock.runFor(2_000);
  await page.keyboard.press("2");
  expect(await chosen(ws, first)).toBeNull();
  await expect(itemOn(page)).not.toContainText("too soon");
  await goesOnIn(itemOn(page)).uncheck();
  await itemOn(page).focus();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));

  // It was there for a moment only.
  await page.clock.runFor(900);
  await page.keyboard.press("2");
  await expect(itemOn(page)).toContainText("too soon to count");
  expect(await chosen(ws, first)).toBeNull();

  await timePasses(page, isRead);
  // These are not for an answer here, or there is none.
  for (const key of ["3", "0", "Enter", "Space", "Meta+2", "Alt+2", "Shift+2"])
    await page.keyboard.press(key);
  // Neither is one that is typed into the box below.
  await box(page).focus();
  await page.keyboard.type("2 colors");
  await expect(box(page)).toHaveValue("2 colors");
  expect(await chosen(ws, first)).toBeNull();
  await box(page).fill("");
  await itemOn(page).focus();
  await timePasses(page, isRead);
  // It is held for so long that it repeats.
  await page.keyboard.down("2");
  await isChosen(ws, first, 2);
  await page.clock.runFor(200);
  await expect(heading(page)).toHaveText("How big?");
  await expect(itemOn(page)).toBeFocused();
  await timePasses(page, isRead);
  await page.keyboard.down("2");
  await page.keyboard.down("2");
  await page.keyboard.up("2");
  // What was held was for the one before, and this one gets its own.
  await page.keyboard.press("1");
  await isChosen(ws, second, 1);
});

test("inbox_fifth: a question that is open again has the user's own answer too", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const four = ["- Red", "- Blue", "- Green", "- Gray"];
  const item = await askDecision(ws, session, "Which color?", four);
  const decision_id = item.about.decision_id as string;
  await ws.call("decisions.answer", {
    decision_id,
    revision: 1,
    own_text: "No color",
  });
  await ws.call("decisions.reopen", {
    decision_id,
    revision: 2,
    state: "decided",
    position: 5,
  });
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1_000);
  await come(page);
  await expect(itemOn(page)).toContainText("No color");
  await expect(itemOn(page)).toContainText("Written by you");
  await expect(
    itemOn(page).getByRole("button", { name: "Choose answer 5" }),
  ).toBeVisible();
  await goesOnIn(itemOn(page)).uncheck();
  await itemOn(page).focus();
  await timePasses(page, async () =>
    (await itemOn(page).innerText()).includes(
      "Press 1, 2, 3, 4, or 5 to choose.",
    ),
  );
  await page.keyboard.press("5");
  await isChosen(ws, item, 5);
});

test("inbox_over_as_last: one that has changed and is over then is not as it was before", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const item = await askDecision(ws, session, "Which color?");
  const decision_id = item.about.decision_id as string;
  await goHome(ws);
  await expect(heading(page)).toHaveText("Which color?");
  await ws.call("decisions.edit", {
    decision_id,
    revision: 1,
    question: "Which color for the door?",
    answers: ["Red", "White"],
  });
  await expect(heading(page)).toHaveText("Which color for the door?");
  await ws.call("decisions.drop", {
    decision_id,
    revision: 2,
    state: "open",
    position: null,
  });
  await expect(itemOn(page)).toContainText("This doesn't wait any more.");
  await expect(heading(page)).toHaveText("Which color for the door?");
  await expect(itemOn(page)).toContainText("White");
  await expect(itemOn(page)).not.toContainText("Blue");
});

test("inbox_double_click: the second click is not for what comes after", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const first = await askDecision(ws, session, "Which color?");
  const second = await askDecision(ws, session, "Which size?");
  await goHome(ws);
  await (await answerOn(page, "Choose answer 1")).dblclick();
  await isChosen(ws, first, 1);
  await expect(heading(page)).toHaveText("Which size?");
  // A Mac can be set to so slow a double click that its second half comes when
  // the next one was in view for long enough.
  const next = await answerOn(page, "Choose answer 1");
  await next.hover();
  await page.mouse.down({ clickCount: 2 });
  await page.mouse.up({ clickCount: 2 });
  // If one of them had answered this one too, it would have another answer now.
  await (await answerOn(page, "Choose answer 2")).click();
  await isChosen(ws, second, 2);
});

test("inbox_soon: a button takes no click before it was seen where it is", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const item = await askDecision(ws, session, "Which color?");
  await ws.open("agents");
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1_000);
  await come(page);
  const button = itemOn(page).getByRole("button", { name: "Choose answer 1" });
  await page.clock.runFor(400);
  await button.click();
  await expect(itemOn(page)).toContainText("too soon to count");
  expect(await chosen(ws, item)).toBeNull();
  await timePasses(page, isReady(button));
  await button.click();
  await isChosen(ws, item, 1);
});

test("inbox_elsewhere: one that is over says so, and answers nothing", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  const first = await askDecision(ws, session, "Which color?");
  await askDecision(ws, session, "Which size?");
  await goHome(ws);
  await answerOn(page, "Choose answer 1");
  // Another window is faster.
  const { id, version } = first;
  await ws.call("inbox.answer", { id, version, answer: { choose: 2 } });
  await expect(itemOn(page)).toContainText("This doesn't wait any more.");
  await expect(heading(page)).toHaveText("Which color?");
  await expect(itemOn(page).locator("[data-answer]")).toHaveCount(0);
  await expect(countOn(page)).toHaveText("1 waiting");
  await expect(listOn(page)).toHaveAccessibleName(
    "One thing is waiting for you",
  );
  await itemOn(page).getByRole("button", { name: "Show the next one" }).click();
  await expect(heading(page)).toHaveText("Which size?");
  await expect(linesOn(page)).toHaveCount(0);
  expect(await chosen(ws, first)).toBe(2);

  // After the last one there is no next one.
  const [last] = (await inboxOf(ws)).items;
  if (last === undefined) throw new Error("the second one is gone");
  await ws.call("inbox.answer", {
    id: last.id,
    version: last.version,
    answer: { choose: 2 },
  });
  await itemOn(page).getByRole("button", { name: "Close" }).click();
  await expect(itemOn(page)).toHaveCount(0);
  await expect(listOn(page)).toHaveAccessibleName("Nothing is waiting for you");
});

test("inbox_low_window: whoever is at an item has the whole height for it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await toSize(ws, 860, 600);
  await ws.call("settings.set", { key: "look.size", value: 18 });
  // It fits into the window, but not above the message box.
  const item = await askDecision(ws, session, "Where is the card number?", [
    "- Nowhere: we only have a token",
    "- In our own database | by @finch",
    "take: 1 | because: what we never have can't be stolen",
  ]);
  await goHome(ws);
  // Whoever only wants to begin something new sees the field.
  expect(await inView(page, ".home-card textarea")).toBe(true);
  await chooseInMenu(ws, "next-waiting");
  await expect(itemOn(page)).toBeFocused();
  // The keyboard is still on the box when the number is pressed.
  await goesOnIn(itemOn(page)).press("Space");
  await expect(goesOnIn(itemOn(page))).not.toBeChecked();
  await expect(itemOn(page)).toContainText("to choose.");
  await page.keyboard.press("2");
  await isChosen(ws, item, 2);
});

test("inbox_over_in_view: why nothing can be answered is seen wherever they are in it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await toSize(ws, 860, 600);
  const long = "that is as long as answers can get when somebody explains ";
  const { id, version } = await askDecision(ws, session, "Which color?", [
    ...["Red", "Blue", "Green"].map((name) => `- ${name}, ${long.repeat(3)}`),
    `take: 2 | because: ${long.repeat(4)}`,
  ]);
  await goHome(ws);
  // Down at the buttons, with the heading above the edge.
  await itemOn(page).evaluate((it) => it.scrollIntoView({ block: "end" }));
  await expect(heading(page)).not.toBeInViewport();
  await ws.call("inbox.answer", { id, version, answer: { choose: 2 } });
  const why = itemOn(page).getByText("This doesn't wait any more.");
  await expect(why).toBeInViewport({ ratio: 1 });
  await expect(heading(page)).not.toBeInViewport();
});

test("inbox_stale: what has changed since is shown, and not answered", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo } = await ws.onboard();
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  await failSetup(ws, channel, "Gift cards", "echo first >> ran; exit 3");
  await ws.open("agents");
  await page.clock.install();
  await page.clock.pauseAt(Date.now() + 1_000);
  await come(page);
  await expect(itemOn(page)).toContainText("echo first");
  const again = itemOn(page).getByRole("button", { name: "Run setup again" });
  await timePasses(page, isReady(again));

  // The page asks a moment after it hears of a change, and time stands still.
  const [repository] = (await ws.call("repository.list", {})).items;
  await ws.call("repository.set_setup", {
    id: repository?.id as string,
    setup_command: "echo second >> ran; exit 3",
  });
  const { version } = await waitsFor(ws, "setup_failed");
  // Looked at with every change of the page, so not even a moment is missed.
  const wasReady = await itemOn(page).evaluateHandle((it) => {
    const seen = { atOnce: false };
    new MutationObserver(() => {
      if (!it.textContent?.includes("echo second")) return;
      if (it.querySelector("[data-ready]")) seen.atOnce = true;
    }).observe(it, {
      attributes: true,
      characterData: true,
      childList: true,
      subtree: true,
    });
    return seen;
  });
  await again.click();
  await expect(itemOn(page)).toContainText("echo second");
  await expect(itemOn(page)).toContainText("so nothing was answered");
  // Nobody has seen the new one yet, and time stands still.
  expect(await wasReady.evaluate(({ atOnce }) => atOnce)).toBe(false);
  const now = await waitsFor(ws, "setup_failed");
  expect(now.version).toBe(version);

  // From here on it is the new one that is answered.
  await timePasses(page, isReady(again));
  await again.click();
  await expect
    .poll(async () => (await inboxOf(ws)).items[0]?.version)
    .not.toBe(version);
});

test("inbox_spending: the most it can cost is on the button, and no key does it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await ws.script([{ text: ["Here it is."] }]);
  await askToSpend(ws, session);
  await come(page);
  const title = (await heading(page).textContent()) ?? "";
  const [most] = title.match(/\$[\d.]+ at most/) ?? [];
  expect(most).toBeDefined();
  const go = await answerOn(page, `Go on, for ${most}`);
  // It is nobody's first choice, and it is no lone answer.
  await expect(itemOn(page).locator(".button-main")).toHaveCount(0);
  for (const key of ["1", "2", "Enter", "Space"])
    await page.keyboard.press(key);
  const before = (await ws.requests()).length;
  await go.click();
  await expect(toast(page)).toContainText(/Margo\S? goes on\./);
  await ws.quiet(session);
  // One for the click, and none for the keys before it.
  expect(await ws.requests()).toHaveLength(before + 1);
  expect((await inboxOf(ws)).items).toEqual([]);
});

test("inbox_stays_in_place: what loads below it moves no button aside", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo } = await ws.onboard();
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  // Low enough that what loads makes the page longer than the window.
  await toSize(ws, 1440, 680);
  await ws.open("home");
  await failSetup(ws, channel, "Gift cards", "test -e ../ready");
  const isLonger = () =>
    page.locator(".screen").evaluate((it) => it.scrollHeight > it.clientHeight);
  expect(await isLonger()).toBe(false);
  const places = await page.evaluateHandle(() => {
    const seen = new Set<string>();
    const look = () => {
      const button = document.querySelector(".waiting-item [data-answer]");
      const { x, y } = button?.getBoundingClientRect() ?? {};
      if (button) seen.add(`${x} ${y}`);
      requestAnimationFrame(look);
    };
    look();
    return seen;
  });
  await page.locator(".waiting-came button").click();
  await answerOn(page, "Run setup again");
  // The page is longer than the window now, and has a bar.
  await expect(page.locator(".work-line")).toHaveCount(1);
  expect(await isLonger()).toBe(true);
  expect(await places.evaluate((seen) => [...seen])).toHaveLength(1);
});

test("inbox_setup: the command that runs is the one that is shown", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo } = await ws.onboard();
  const { id: channel } = await ws.call("channel.create", {
    name: "Growth",
    agents: [margo],
  });
  await ws.open("home");
  await failSetup(ws, channel, "Gift cards", "test -e ../ready");
  await page.locator(".waiting-came button").click();
  await expect(itemOn(page)).toContainText("test -e ../ready");
  await (await answerOn(page, "Run setup again")).click();
  await expect(toast(page)).toContainText("The setup is running again.");
  // It fails again, which is another item that waits.
  await expect(countOn(page)).toHaveText("1 waiting");
});

test("inbox_run: a build is answered in its terminal, and nothing is typed there", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await ws.open("agents");
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks("pnpm run migrate --force");
  await expect(countOn(page)).toHaveText("1 waiting");
  await come(page);
  await expect(itemOn(page)).toContainText("pnpm run migrate --force");
  await expect(itemOn(page).locator("[data-answer]")).toHaveCount(0);
  // A number that is pressed out of habit goes nowhere.
  for (const key of ["1", "2", "y"]) await page.keyboard.press(key);
  await itemOn(page).getByRole("button", { name: "Open terminal" }).click();
  await expect(desk.inUse).toHaveCount(1);
  await desk.reads(/ready\s*$/);
  // It still asks, because going there is no answer.
  await waitsFor(ws, "run_asks");
  // What is typed now is all that is there: a terminal shows what it was sent.
  // Return would leave an empty line.
  await page.keyboard.type("n");
  await desk.reads(/ready\nn\s*$/);
  // That can be the answer, so it doesn't wait any more.
  await expect(countOn(page)).toHaveCount(0);
});

test("inbox_finished: a build that is over is not amber, and gone once it is seen", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await ws.open("agents");
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.answered();
  await run.fire("Stop");
  await run.ends();
  await waitsFor(ws, "run_finished");
  await come(page);
  await expect(heading(page)).toHaveText("Claude Code is finished");
  await expect(listOn(page).locator("[data-waiting]")).toHaveCount(0);
  // It counts, and nobody waits for an answer.
  await expect(countOn(page)).toHaveText("1 to look at");
  await expect(countOn(page).locator("[data-waiting]")).toHaveCount(0);
  // To read about it here is not to have seen it.
  expect((await inboxOf(ws)).count.open).toBe(1);
  await itemOn(page).getByRole("button").first().click();
  await expect(page.locator(".work-panel:not([hidden])")).toBeVisible();
  await expect.poll(async () => (await inboxOf(ws)).count.open).toBe(0);
  await expect(countOn(page)).toHaveCount(0);
});

test("inbox_finished_changes: from what is finished straight to what it has changed", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws);
  const { page } = desk;
  await installTool(ws);
  await ws.open("agents");
  const run = await startRun(ws, desk.project);
  await run.works();
  // It has committed that itself, so nothing is different from the last commit.
  await put(
    made,
    "src/pay.ts",
    "export const pay = 1;\nexport const due = 2;\n",
  );
  await git(made, "add", "src/pay.ts");
  await git(made, "commit", "-q", "-m", "Pay with a card");
  await run.answered();
  await run.fire("Stop");
  await waitsFor(ws, "run_finished");
  await come(page);
  await expect(itemOn(page)).toContainText(
    /Changed since the work began:\s*1 file\s*\+2/,
  );
  const buttons = itemOn(page).locator(".buttons").getByRole("button");
  await expect(buttons).toHaveText([
    "See changes",
    "Open terminal",
    /^Dismiss/,
    /^Later/,
  ]);

  await buttons.first().click();
  // What it said last is beside what it has changed, and the keyboard is in that.
  const isInFront = (tab: Locator) =>
    expect(tab).toHaveAttribute("aria-selected", "true");
  await isInFront(desk.tab("Claude Code"));
  await isInFront(partOf(page, "Changes"));
  await expect(partOf(page, "Changes")).toBeFocused();
  await expect(changeOf(page, "pay.ts")).toBeVisible();
  await expect.poll(async () => (await inboxOf(ws)).count.open).toBe(0);
});

test("inbox_still: nothing that comes in moves anything or takes the keyboard", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  await installTool(ws);
  const { page } = ws;
  const { session, project } = await talkAway(ws);
  await askDecision(ws, session, "Which color?");
  await goHome(ws);
  const button = await answerOn(page, "Choose answer 1");
  await box(page).fill("A text that I have begun");
  const before = await button.boundingBox();

  // It comes before the other one in the engine's list.
  const run = await startRun(ws, project);
  await run.works();
  await run.asks();
  await expect(countOn(page)).toHaveText("2 waiting");
  await expect(listOn(page)).toHaveAccessibleName(
    "Two things are waiting for you",
  );
  expect(await button.boundingBox()).toEqual(before);
  await expect(button).toHaveAttribute("data-ready", "true");
  await expect(box(page)).toBeFocused();
  await expect(linesOn(page)).toHaveCount(0);

  // The list has nothing else that says how urgent the new one is.
  const more = listOn(page).getByRole("button", { name: "Show 1 new" });
  await expect(more.locator("[data-waiting]")).toBeVisible();
  await more.click();
  await expect(heading(page)).toHaveText(
    "Claude Code wants to run this command",
  );
  await expect(itemOn(page)).toBeFocused();
  await expect(linesOn(page)).toContainText(["Which color?"]);
  await expect(box(page)).toHaveValue("A text that I have begun");
});

test("inbox_came: Home that is open stays as it is until the user wants the list", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  await ws.open("home");
  await box(page).fill("A new idea");
  // It stands above the box, and comes once Home knows that nothing is there.
  await expect(page.locator(".home-picture")).toBeVisible();
  const before = await box(page).boundingBox();
  await askDecision(ws, session, "Which color?");
  const came = page.locator(".waiting-came");
  await expect(came).toContainText("One thing is waiting for you");
  expect(await box(page).boundingBox()).toEqual(before);
  await expect(box(page)).toBeFocused();
  await expect(listOn(page)).toHaveCount(0);
  await came.getByRole("button", { name: "Show it" }).click();
  await expect(itemOn(page)).toBeFocused();
  await expect(box(page)).toHaveValue("A new idea");
});

test("inbox_same_number: Home, the top bar and the engine say the same", async ({
  ws,
}) => {
  await quietShell(ws.goober);
  await installTool(ws);
  const { page } = ws;
  const { session, project, margo } = await talkAway(ws);
  const { channel_id } = await ws.call("project.get", { id: project });
  for (const color of ["Which color?", "Which size?"])
    await askDecision(ws, session, color);
  await failSetup(ws, channel_id);
  const run = await startRun(ws, project);
  await run.works();
  await run.asks();
  const { id: other } = await ws.call("session.create", {
    project_id: project,
    title: "Receipts",
    agents: [margo],
  });
  await askToSpend(ws, other);
  const { count, items } = await inboxOf(ws);
  expect(count.open).toBe(5);
  await goHome(ws);
  await expect(countOn(page)).toHaveAttribute("data-waiting-count", "5");
  await expect(listOn(page)).toHaveAccessibleName(
    "Five things are waiting for you",
  );
  const drawn = () =>
    listOn(page)
      .locator("[data-item]")
      .evaluateAll((all) => all.map((it) => it.getAttribute("data-item")));
  expect(await drawn()).toEqual(items.map(({ id }) => id));

  // Somebody who only wants to begin something new, in a small window.
  await toSize(ws, 1024, 700);
  expect(await inView(page, ".home-card textarea")).toBe(true);
  expect(await inView(page, ".home-card button[type=submit]")).toBe(true);
  await toSize(ws, 860, 600);
  expect(await inView(page, ".home-card textarea")).toBe(true);

  // Another one can be opened, and it stays where it is in the list.
  await linesOn(page).last().click();
  await expect(heading(page)).toHaveText("Which size?");
  await expect(itemOn(page)).toBeFocused();
  expect(await drawn()).toEqual(items.map(({ id }) => id));
});

test("inbox_many: the first ones are whole, and the number of the rest is true", async ({
  ws,
}) => {
  const { page } = ws;
  const { margo, session } = await talkAway(ws);
  const { channel_id } = await ws.call("project.get", {
    id: (await ws.call("session.get", { id: session })).project_id,
  });
  // A project has five open ones at the most, and an agent two in a session.
  for (const name of ["One", "Two", "Three", "Four"]) {
    const { id: project_id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id,
      name,
      workspace: { kind: "folder", path: await ws.folder(name) },
    });
    const { id } = await ws.call("session.create", {
      project_id,
      title: name,
      agents: [margo],
    });
    for (const what of ["color", "size"])
      await askDecision(ws, id, `Which ${what} for ${name}?`);
  }
  await toSize(ws, 1024, 700);
  await goHome(ws);
  await expect(listOn(page)).toHaveAccessibleName(
    "Eight things are waiting for you",
  );
  await expect(linesOn(page)).toHaveCount(5);
  // It is longer than the window, and begins at its beginning. The message box
  // has the keyboard and stays where it is, also for whoever types.
  await expect(box(page)).toBeFocused();
  const fromTop = () =>
    page.locator(".screen").evaluate((it) => [it.scrollTop, it.scrollHeight]);
  const [top, height] = await fromTop();
  expect(top).toBe(0);
  expect(height).toBeGreaterThan(700);
  await page.keyboard.type("A new idea");
  await expect(box(page)).toHaveValue("A new idea");
  // What has scrolled is back before the next picture is drawn.
  await page.evaluate(
    () =>
      new Promise((drawn) =>
        requestAnimationFrame(() => requestAnimationFrame(drawn)),
      ),
  );
  expect((await fromTop())[0]).toBe(0);
  expect(await inView(page, ".home-card textarea")).toBe(true);
  await page.getByRole("button", { name: "Show 2 more" }).click();
  await expect(linesOn(page)).toHaveCount(7);
  await page.getByRole("button", { name: "Show fewer" }).click();
  await expect(linesOn(page)).toHaveCount(5);
});

/** Nothing changes its color any more. */
const atRest = (page: Page) =>
  expect
    .poll(() => page.evaluate(() => document.getAnimations().length))
    .toBe(0);

for (const palette of ["dark", "paper", "high_contrast"])
  test(`inbox_a11y: everything has a name and can be reached in ${palette}`, async ({
    ws,
  }) => {
    const { page } = ws;
    const { session, project } = await talkAway(ws);
    const { channel_id } = await ws.call("project.get", { id: project });
    if (palette !== "dark")
      await ws.call("settings.set", {
        key: "look.palette",
        value: palette,
      } as never);
    await askDecision(ws, session, "Which color?");
    await askToSpend(ws, session);
    await failSetup(ws, channel_id);
    await goHome(ws);
    for (const at of [0, 1, 2]) {
      const items = listOn(page).locator("[data-item]");
      const line = items.nth(at);
      const id = await line.getAttribute("data-item");
      if ((await itemOn(page).getAttribute("data-item")) !== id)
        await line.click();
      await expect(itemOn(page)).toHaveAttribute("data-item", id as string);
      const early = itemOn(page).locator("[data-answer]:not([data-ready])");
      await expect(early).toHaveCount(0);
      await atRest(page);
      expect(await violations(page)).toEqual([]);
    }
    await expectReachable(page);
  });
