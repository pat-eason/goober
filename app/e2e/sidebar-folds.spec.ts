// A long sidebar: channels and projects fold, what is folded still says that
// something waits, and the row of the place where the user is can always be seen.

import type { Page } from "@playwright/test";
import { Desk, stacksIn } from "./desk.ts";
import { installTool, startRun, TOOL } from "./tools.ts";
import { expect, test, toSize, violations } from "./workspace.ts";

const names = (page: Page) =>
  page.locator(".tree .tree-item .name").allTextContents();
const project = (page: Page, name: string) =>
  page.locator(".tree-line", {
    has: page.locator(".tree-project", { hasText: name }),
  });
const foldOf = (page: Page, name: string) =>
  page.getByRole("button", { name: new RegExp(`^Sessions in \\W*${name}`) });
const listed = (page: Page, all: string[]) =>
  expect.poll(() => names(page)).toEqual(all);

test("sidebar_folds: a project folds, the row of the open session stays, and what waits is said", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await installTool(ws);
  const other = await desk.another("Receipts");
  const [channel = "", shop = ""] = await names(page);
  await listed(page, [channel, shop, "Receipts", "Payment step"]);
  const row = project(page, shop);
  const button = foldOf(page, shop);

  // The button comes in the place of the mark, so nothing else on the row moves.
  await expect(button).toHaveCSS("opacity", "0");
  const left = async () => (await row.locator(".name").boundingBox())?.x;
  const before = await left();
  await row.hover();
  await expect(button).toHaveCSS("opacity", "1");
  await expect(row.locator(".project-mark")).toHaveCSS("opacity", "0");
  expect(await left()).toBe(before);
  await expect(button).toHaveAttribute("aria-expanded", "true");
  expect(await violations(page)).toEqual([]);
  await button.click();
  await expect(button).toHaveAttribute("aria-expanded", "false");
  await listed(page, [channel, shop, "Payment step"]);
  await page.mouse.move(900, 400);
  await expect(row.locator(".tree-hidden")).toHaveText("1");

  // Another place in the project is a row then, and the one before is not.
  await other.show();
  await listed(page, [channel, shop, "Receipts"]);
  await ws.open("home");
  await listed(page, [channel, shop]);
  await expect(row.locator(".tree-hidden")).toHaveText("2");

  // What waits in one without a row is on the row of the project.
  const run = await startRun(ws, desk.project);
  const { layout, version } = await other.stored();
  await ws.call("work_layout.take", {
    kind: "coding_run",
    ref: run.id,
    place: other.place,
    stack: stacksIn(layout)[0]?.id as string,
    base_version: version,
  });
  await run.works();
  await expect(row.locator(".row-state .unseen")).toHaveText(
    ", a coding agent is at work",
  );
  await run.asks();
  await expect(row.locator(".tree-waiting .unseen")).toHaveText(
    new RegExp(`${TOOL} waits for your answer. Show it$`),
  );

  // It is as it was when the app opens again.
  await ws.restart();
  await listed(ws.page, [channel, shop]);
  const again = project(ws.page, shop);
  await again.hover();
  await foldOf(ws.page, shop).click();
  await listed(ws.page, [channel, shop, "Receipts", "Payment step"]);
  await expect(again.locator(".tree-hidden")).toHaveCount(0);
});

test("sidebar_folds_by_key: the arrows, all at once, and the menu", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const first = await ws.call("project.get", { id: desk.project });
  const second = await ws.call("project.create", {
    agent_reading: false,
    channel_id: first.channel_id,
    name: "Gift cards",
    workspace: { kind: "folder", path: await ws.folder("gifts") },
  });
  await ws.call("session.create", { project_id: second.id, title: "Expiry" });
  await ws.open("home");
  const [channel = "", shop = ""] = await names(page);
  const all = [channel, shop, "Payment step", "Gift cards", "Expiry"];
  await listed(page, all);

  const link = project(page, "Gift cards").getByRole("link").first();
  await link.focus();
  await page.keyboard.press("ArrowLeft");
  await listed(page, all.slice(0, 4));
  await expect(link).toBeFocused();
  // It is folded already.
  await page.keyboard.press("ArrowLeft");
  await listed(page, all.slice(0, 4));
  await page.keyboard.press("ArrowRight");
  await listed(page, all);

  // With Option it is all projects, and the button stays where the pointer is.
  const button = foldOf(page, "Gift cards");
  await project(page, "Gift cards").hover();
  await button.click({ modifiers: ["Alt"] });
  await listed(page, [channel, shop, "Gift cards"]);
  await project(page, "Gift cards").click({ button: "right" });
  await page
    .getByRole("menuitem", { name: "Show sessions of all projects" })
    .click();
  await listed(page, all);

  // And a whole channel, with what is in it.
  await page.locator(".tree-head").hover();
  await page.locator(".tree-head").getByRole("button").click();
  await listed(page, [channel]);
  await page.mouse.move(900, 400);
  await expect(page.locator(".tree-head .tree-hidden")).toHaveText("2");
  // Whoever goes to one of them sees where they are.
  await ws.open("projects", "session", desk.session);
  await listed(page, [channel, shop, "Payment step"]);
});

test("sidebar_shows_the_place: whoever comes in another way sees its row", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  const { channel_id } = await ws.call("project.get", { id: desk.project });
  let last = "";
  for (let i = 1; i <= 12; i++) {
    const { id } = await ws.call("project.create", {
      agent_reading: false,
      channel_id,
      name: `Part ${i}`,
      workspace: { kind: "folder", path: await ws.folder(`part-${i}`) },
    });
    for (const title of ["Plan", "Order"])
      ({ id: last } = await ws.call("session.create", {
        project_id: id,
        title,
      }));
  }
  await toSize(ws, 1280, 720);
  const here = page.locator(".tree [aria-current]");
  await ws.open("projects", "session", last);
  await expect(here).toBeInViewport({ ratio: 1 });
  await ws.open("projects", "session", desk.session);
  await expect(here).toHaveText(/Payment step/);
  await expect(here).toBeInViewport({ ratio: 1 });
  // What the user scrolls to stays there when something comes.
  await page.locator(".tree-list").hover();
  await page.mouse.wheel(0, 5_000);
  await expect(here).not.toBeInViewport();
  await ws.call("session.create", {
    project_id: desk.project,
    title: "Another",
  });
  await expect(
    page.locator(".tree-session", { hasText: "Another" }),
  ).toHaveCount(1);
  await expect(here).not.toBeInViewport();
});
