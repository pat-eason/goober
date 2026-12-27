// The frame around the work: how wide the sidebar is, and what stands below what
// in a conversation.

import type { Locator, Page } from "@playwright/test";
import { expect, test, toSize, type Workspace } from "./workspace.ts";

const KEY = "look.sidebar_width";
const edgeOf = (page: Page): Locator =>
  page.getByRole("separator", { name: "Width of the sidebar" });
const widthOf = async (page: Page): Promise<number> =>
  Math.round((await page.locator(".sidebar").boundingBox())?.width ?? 0);
const stored = async (ws: Workspace): Promise<unknown> =>
  (await ws.call("settings.get", { keys: [KEY] }))[KEY];

/** From its middle, in steps that are all drawn. It is still held after that. */
async function pull(page: Page, by: number): Promise<void> {
  const edge = await edgeOf(page).boundingBox();
  if (edge === null) throw new Error("it has no edge");
  const [x, y] = [edge.x + edge.width / 2, edge.y + 300];
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let step = 1; step <= 10; step++) {
    await page.mouse.move(x + (by * step) / 10, y);
    await page.evaluate(() => new Promise(requestAnimationFrame));
  }
}

test("sidebar_width: with the mouse, on either side, and as it was after a restart", async ({
  ws,
}) => {
  await ws.answered();
  await toSize(ws, 1440, 900);
  expect(await widthOf(ws.page)).toBe(264);
  // Text that is marked is not dragged along in place of the edge.
  await ws.page.keyboard.press("Tab");
  await ws.page.evaluate(() =>
    getSelection()?.selectAllChildren(document.body),
  );
  await pull(ws.page, 60);
  await expect.poll(() => widthOf(ws.page)).toBe(324);
  // Nothing is kept while the user is still choosing.
  expect(await stored(ws)).toBe(264);
  await ws.page.mouse.up();
  await expect.poll(() => stored(ws)).toBe(324);

  await ws.call("settings.set", { key: "look.session_side", value: "right" });
  await expect(ws.page.locator("html")).toHaveAttribute(
    "data-session-side",
    "right",
  );
  await pull(ws.page, -40);
  await ws.page.mouse.up();
  await expect.poll(() => stored(ws)).toBe(364);
  expect(await widthOf(ws.page)).toBe(364);

  await ws.restart();
  await toSize(ws, 1440, 900);
  await expect.poll(() => widthOf(ws.page)).toBe(364);
});

test("sidebar_width: with keys, back again, and never so that the screen has no room", async ({
  ws,
}) => {
  await ws.answered();
  const { page } = ws;
  await toSize(ws, 1440, 900);
  const edge = edgeOf(page);
  await edge.focus();
  await page.keyboard.press("ArrowRight");
  await expect(edge).toHaveAttribute("aria-valuenow", "284");
  await page.keyboard.press("Escape");
  await expect(edge).toHaveAttribute("aria-valuenow", "264");
  expect(await widthOf(page)).toBe(264);
  for (let step = 0; step < 4; step++)
    await page.keyboard.press("Shift+ArrowRight");
  await expect(edge).toHaveAttribute("aria-valuenow", "480");
  await expect.poll(() => stored(ws)).toBe(480);

  // A small window has less for it, and what the user chose is not forgotten.
  await toSize(ws, 900, 700);
  await expect(edge).toHaveAttribute("aria-valuenow", "360");
  expect(await widthOf(page)).toBe(360);
  await toSize(ws, 1440, 900);
  expect(await widthOf(page)).toBe(480);

  await edge.dblclick();
  await expect.poll(() => stored(ws)).toBe(264);
  await expect(edge).toHaveAttribute("aria-valuenow", "264");

  // Somewhere else for whoever doesn't find the edge.
  await ws.open("settings", "appearance");
  const slider = page.getByRole("slider", { name: "Sidebar width" });
  await slider.fill("300");
  await expect.poll(() => widthOf(page)).toBe(300);
});

test("talk_in_one_column: the field is below what was said, and both are in the middle", async ({
  ws,
}) => {
  const { session } = await ws.answered();
  await ws.open("projects", "session", session);
  const { page } = ws;
  for (const width of [1440, 2200, 1000]) {
    await toSize(ws, width, 900);
    const [log, field, message] = await Promise.all(
      [".log", ".talk-end", ".message"].map(async (part) => {
        const box = await page.locator(part).first().boundingBox();
        if (box === null) throw new Error(`no ${part}`);
        return box;
      }),
    );
    if (!log || !field || !message) throw new Error("they are gone");
    const middle = (box: typeof log) => box.x + box.width / 2;
    expect(Math.abs(middle(log) - middle(field)), `${width}`).toBeLessThan(2);
    expect(field.width).toBeLessThanOrEqual(760);
    expect(message.x).toBeGreaterThan(field.x);
    expect(message.x + message.width).toBeLessThanOrEqual(
      field.x + field.width,
    );
  }
});
