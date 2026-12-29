// What waits, on the rows of the sidebar, and that a build that is over goes from
// everywhere once somebody has looked at it. With stand-ins for the provider and
// for the coding tools.

import type { Locator, Page } from "@playwright/test";
import { installTool, type Run, startRun } from "./tools.ts";
import {
  askDecision,
  askToSpend,
  chooseInMenu,
  countOn,
  deskAway,
  failSetup,
  goHome,
  headingOn as heading,
  inboxOf,
  itemOn,
  linesOn,
  listOn,
  talkAway,
  waitsFor,
} from "./waiting.ts";
import { expect, test, violations, type Workspace } from "./workspace.ts";

/** The row of a project, and what it has at its end. */
const rowOf = (page: Page, project: string): Locator =>
  page.locator(".tree-line", { hasText: project });
const markOf = (page: Page, project: string): Locator =>
  rowOf(page, project).locator(".tree-waiting");
const amberIn = (place: Locator): Locator => place.locator("[data-waiting]");

/** Whether something was there at any moment from here on. */
async function watch(page: Page, selector: string, text: string) {
  await page.evaluate(
    ([selector, text]) => {
      const seen = window as unknown as { wasThere: boolean };
      const look = () => {
        for (const row of document.querySelectorAll(".tree-line"))
          if (row.textContent?.includes(text) && row.querySelector(selector))
            seen.wasThere = true;
      };
      seen.wasThere = false;
      look();
      new MutationObserver(look).observe(document.body, {
        childList: true,
        subtree: true,
      });
    },
    [selector, text] as const,
  );
  return () =>
    page.evaluate(() => (window as unknown as { wasThere: boolean }).wasThere);
}

async function finish(ws: Workspace, project: string): Promise<Run> {
  const run = await startRun(ws, project);
  await run.works();
  await run.fire("Stop");
  await run.ends();
  return run;
}
const openRuns = async (ws: Workspace) =>
  (await inboxOf(ws)).items.flatMap(({ about }) => about.run_id ?? []);

test("inbox_rows: what has no row of its own is on that of its project, and leads to it", async ({
  ws,
}) => {
  const { page } = ws;
  const { session, project } = await talkAway(ws);
  const { channel_id } = await ws.call("project.get", { id: project });
  await expect(page.locator(".tree-waiting")).toHaveCount(0);
  await failSetup(ws, channel_id);
  const mark = markOf(page, "Gift cards");
  await expect(mark).toHaveAccessibleName(
    /^.?Gift cards.?: The setup of a workspace failed\. Show it$/,
  );
  await expect(amberIn(mark)).toHaveCount(1);
  // Pulsing is for a tab where somebody waits for an answer.
  expect(
    await mark.evaluate((it) => it.getAnimations({ subtree: true })),
  ).toEqual([]);

  // What waits in a tab is on the row of its session, and nowhere twice.
  const wasThere = await watch(page, ".tree-waiting", "checkout");
  await askDecision(ws, session, "Which color?");
  const tree = page.locator(".tree");
  await expect(amberIn(tree.locator(".tree-session"))).toHaveCount(1);
  await expect(countOn(page)).toHaveText("2 waiting");
  await expect(amberIn(tree)).toHaveCount(2);
  // A mark waits for a moment before it is there. That of the decision would be
  // there before that of something that came later.
  await failSetup(ws, channel_id, "Vouchers");
  await expect(amberIn(markOf(page, "Vouchers"))).toHaveCount(1);
  await expect(amberIn(tree)).toHaveCount(3);
  expect(await wasThere()).toBe(false);
  expect(await violations(page)).toEqual([]);

  await mark.click();
  await expect(heading(page)).toHaveText("The setup of a workspace failed");
  await expect(itemOn(page)).toBeFocused();
  await chooseInMenu(ws, "back");
  await expect(page.locator("h1")).toHaveText("Margo");
});

test("inbox_rows_quiet: a build that is over is no one who waits", async ({
  ws,
}) => {
  const { page } = ws;
  const desk = await deskAway(ws);
  await ws.open("agents");
  const mark = markOf(page, "checkout");
  for (let count = 1; count <= 2; count++) {
    await finish(ws, desk.project);
    await expect(countOn(page)).toHaveText(`${count} to look at`);
  }
  await expect(mark).toHaveAccessibleName(/: Two things to look at\. Show it$/);
  await expect(mark).toContainText("2");
  await expect(amberIn(mark)).toHaveCount(0);

  // One that asks and that nobody has a tab of is on the project as well.
  const run = await startRun(ws, desk.project);
  await run.works();
  await run.asks();
  await expect(mark).toContainText("3");
  await expect(amberIn(mark)).toHaveCount(1);
  // As soon as it has a tab, it is on the row of that session.
  await desk.press("Meta+u");
  await expect(amberIn(page.locator(".tree-session"))).toHaveCount(1);
  await expect(mark).toContainText("2");
  await expect(amberIn(mark)).toHaveCount(0);
});

test("inbox_run_seen_on_open: whoever opens a build has seen it, on every way there", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page, project, session } = desk;
  await ws.open("agents");
  const runs: Run[] = [];
  for (let count = 1; count <= 4; count++) {
    runs.push(await finish(ws, project));
    await expect(countOn(page)).toHaveText(`${count} to look at`);
  }
  // The engine tells every window, and each asks it again.
  const [byKey, byButton, byAddress, byOther] = runs.map(({ id }) => id);
  expect(await openRuns(ws)).toEqual([byKey, byButton, byAddress, byOther]);

  await desk.press("Meta+u");
  await expect(countOn(page)).toHaveText("3 to look at");
  await expect.poll(() => openRuns(ws)).toEqual([byButton, byAddress, byOther]);

  await goHome(ws);
  await expect(heading(page)).toHaveText("Claude Code is finished");
  // To read of it is not to have seen it.
  expect(await openRuns(ws)).toEqual([byButton, byAddress, byOther]);
  await itemOn(page).getByRole("button", { name: "Open terminal" }).click();
  await expect(countOn(page)).toHaveText("2 to look at");
  await expect.poll(() => openRuns(ws)).toEqual([byAddress, byOther]);

  await ws.open("projects", "session", session, "run", byAddress ?? "");
  await expect(countOn(page)).toHaveText("1 to look at");
  await expect.poll(() => openRuns(ws)).toEqual([byOther]);

  // Somebody looks at the last one in another window.
  await ws.call("coding_run.seen", { id: byOther ?? "" });
  await expect(countOn(page)).toHaveCount(0);
});

test("inbox_run_not_seen: a build that is passed on the way to the chat is still on the list", async ({
  ws,
}) => {
  const desk = await deskAway(ws);
  const { page, project, session } = desk;
  const run = await startRun(ws, project);
  await run.works();
  // It is in front there when the user goes somewhere else.
  await ws.open("projects", "session", session, "run", run.id);
  await expect(desk.tab("Claude Code")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await desk.settled();
  await ws.open("agents");
  await run.fire("Stop");
  await run.ends();
  await askToSpend(ws, session);
  await expect(countOn(page)).toHaveText("1 waiting 1 to look at");

  await desk.press("Meta+u");
  await expect(desk.tab("Payment step")).toHaveAttribute(
    "aria-selected",
    "true",
  );
  // Longer than somebody has to look at one until it was seen.
  await page.waitForTimeout(1_000);
  expect(await openRuns(ws)).toEqual([run.id]);
  await ws.open("projects", "session", session, "run", run.id);
  await expect(countOn(page)).toHaveText("1 waiting");
  expect(await openRuns(ws)).toEqual([]);
});

test("inbox_untrusted_text: what somebody else wrote is text and nothing more", async ({
  ws,
}) => {
  const { page } = ws;
  const { session } = await talkAway(ws);
  let alerts = 0;
  page.on("dialog", (dialog) => {
    alerts += 1;
    void dialog.dismiss();
  });
  await askDecision(
    ws,
    session,
    "Is <img src=x onerror=alert(1)> [safe](javascript:alert(1))?",
    [
      "- <b>Yes</b>, see https://example.com/a",
      "- No\u202e, **never**",
      "take: 1 | because: <script>alert(1)</script> says so",
    ],
  );
  await waitsFor(ws, "decision_open");
  await goHome(ws);
  await expect(heading(page)).toHaveText(
    "Is <img src=x onerror=alert(1)> [safe](javascript:alert(1))?",
  );
  await expect(itemOn(page)).toContainText("<b>Yes</b>, see https://example");
  await expect(itemOn(page)).toContainText("No<U+202E>, **never**");
  await expect(itemOn(page)).toContainText("<script>alert(1)</script> says so");
  await expect(listOn(page).locator("img, b, script, strong")).toHaveCount(0);
  // Goober's own ways are within the app.
  await expect(listOn(page).locator('a:not([href^="#/"])')).toHaveCount(0);
  expect(alerts).toBe(0);
});

test("inbox_together: what a restart ends is one line, and each has its own answer", async ({
  ws,
}) => {
  const { page } = ws;
  const { project, session } = await talkAway(ws);
  await installTool(ws);
  const end = async (count: number) => {
    for (let at = 0; at < count; at += 1) {
      const run = await startRun(ws, project);
      await run.works();
      await run.ends();
    }
  };
  const together = (words: string) =>
    listOn(page).getByRole("button", {
      name: new RegExp(`^${words} coding tools ended in the middle of their`),
    });
  const each = linesOn(page).filter({ hasText: "ended in the middle of its" });
  const later = async () => {
    await itemOn(page).getByRole("button", { name: "Later" }).click();
    await page.getByRole("menuitem", { name: /^In an hour/ }).click();
  };
  // Two are read as fast as a line about them. The first one is open.
  await end(2);
  await expect.poll(async () => (await inboxOf(ws)).items.length).toBe(2);
  await goHome(ws);
  await expect(each).toHaveCount(1);
  await expect(itemOn(page)).toHaveCount(1);

  await ws.open("agents");
  await end(2);
  await askDecision(ws, session, "Which color?");
  await waitsFor(ws, "decision_open");
  await expect.poll(async () => (await inboxOf(ws)).items.length).toBe(5);
  await goHome(ws);
  // One is open, and below it is one line for the rest, with whose they were.
  await expect(heading(page)).toContainText("ended in the middle of its work");
  await expect(together("Three more")).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await expect(together("Three more")).toContainText("checkout");
  await expect(each).toHaveCount(0);
  await expect(countOn(page)).toHaveText("1 waiting 4 to look at");
  expect(await violations(page)).toEqual([]);
  // One answer is for one of them, and the next one is open then.
  await later();
  await expect(together("Two more")).toHaveAttribute("aria-expanded", "false");
  await expect(heading(page)).toContainText("ended in the middle of its work");

  // Each can be seen, and what was open stays where it was.
  const at = async () => (await itemOn(page).boundingBox())?.y;
  const before = await at();
  await together("Two more").click();
  await expect(each).toHaveCount(2);
  expect(await at()).toBe(before);
  await expect(together("Two more")).toHaveAttribute("aria-expanded", "true");
  await expect(each.first()).toHaveText(/^checkout/);
  await each.nth(1).click();
  await expect(each).toHaveCount(2);
  await expect(heading(page)).toContainText("ended in the middle of its work");
  expect(await violations(page)).toEqual([]);
  await later();
  await expect.poll(async () => (await inboxOf(ws)).items.length).toBe(3);
  await expect(page.getByText("their work")).toHaveCount(0);
});

test("inbox_dismiss: what the user doesn't need is off the list, one or all of them", async ({
  ws,
}) => {
  const { page } = ws;
  const { project } = await talkAway(ws);
  await installTool(ws);
  const end = async () => {
    const run = await startRun(ws, project);
    await run.works();
    await run.ends();
    return run.id;
  };
  const count = async () => (await inboxOf(ws)).items.length;
  const kinds = async () => (await inboxOf(ws)).items.map(({ kind }) => kind);
  for (let at = 0; at < 5; at += 1) await end();
  await expect.poll(count).toBe(5);
  await goHome(ws);
  const dismiss = itemOn(page).getByRole("button", { name: /^Dismiss/ });
  const first = await itemOn(page).getAttribute("data-item");

  // With a click, and the second half of a double click is not for the next one.
  await dismiss.dblclick();
  await expect.poll(count).toBe(4);
  await expect(
    page.getByRole("paragraph").filter({
      hasText: /^Dismissed\. What it did is still in \W*checkout\W*\.$/,
    }),
  ).toBeVisible();
  await expect(itemOn(page)).toBeFocused();
  await expect(itemOn(page)).not.toHaveAttribute("data-item", first ?? "");
  expect(await violations(page)).toEqual([]);

  // With its key, and nothing that somebody types into the message is one.
  await page.keyboard.press("d");
  await expect.poll(count).toBe(3);
  await page.locator(".home-card textarea").pressSequentially("d");
  expect(await count()).toBe(3);

  // All of them only once they were seen.
  const all = listOn(page).getByRole("button", { name: "Dismiss all three" });
  await expect(all).toHaveCount(0);
  await end();
  await expect.poll(count).toBe(4);
  await page.locator(".home-card textarea").fill("");
  await page.getByRole("button", { name: "Show 1 new" }).click();
  await listOn(page)
    .getByRole("button", { name: /^Three more coding tools ended/ })
    .click();
  await listOn(page).getByRole("button", { name: "Dismiss all four" }).click();
  // Nothing of them stays behind as a line that is over.
  await expect(
    page.getByText("Nothing is waiting for you").first(),
  ).toBeVisible();
  await expect(linesOn(page)).toHaveCount(0);
  expect(await count()).toBe(0);
  // It was only taken off the list. Each can still go on where it was.
  const { items } = await ws.call("coding_run.list", {});
  expect(items.filter(({ can_resume }) => can_resume)).toHaveLength(6);
  expect(await kinds()).toEqual([]);
});

test("inbox_go_on: tools that a restart ended go on from Home, one or all of them", async ({
  ws,
}) => {
  const { page } = ws;
  const { project } = await talkAway(ws);
  await installTool(ws);
  const ended: string[] = [];
  for (let at = 0; at < 5; at += 1) {
    const run = await startRun(ws, project);
    await run.works();
    await run.ends();
    ended.push(run.id);
  }
  const stillOver = async () => {
    const { items } = await ws.call("coding_run.list", {});
    return items.filter(
      ({ id, state }) =>
        ended.includes(id) && ["ended", "lost"].includes(state),
    ).length;
  };
  await expect.poll(async () => (await inboxOf(ws)).items.length).toBe(5);
  await goHome(ws);
  // One is open, and the button is for that one as well.
  await expect(
    listOn(page).getByRole("button", { name: "Go on with all five" }),
  ).toBeVisible();
  expect(await violations(page)).toEqual([]);
  await itemOn(page).getByRole("button", { name: "Go on with it" }).click();
  await expect.poll(stillOver).toBe(4);
  // It is in front, because something has to be typed into it.
  await expect.poll(() => page.evaluate(() => location.hash)).toContain("run/");

  await goHome(ws);
  await listOn(page)
    .getByRole("button", { name: "Go on with all four" })
    .click();
  await expect.poll(stillOver).toBe(0);
  // The user is where they were, and nothing is left on the list.
  await expect(
    page.getByText("Nothing is waiting for you").first(),
  ).toBeVisible();
  await expect(
    page.getByText("Four coding tools are open again.").first(),
  ).toBeVisible();
  expect(await page.evaluate(() => location.hash)).toMatch(/^#\/home/);
  expect((await inboxOf(ws)).items).toEqual([]);
});
