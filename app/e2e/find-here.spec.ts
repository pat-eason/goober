// Command-F: looking for a text in what is in front, whatever that is. For a long
// conversation see long.spec.ts.

import type { Page } from "@playwright/test";
import { Desk } from "./desk.ts";
import {
  changeOf,
  drawerOf,
  fileOf,
  onBranch,
  partOf,
  put,
  toggle,
} from "./drawer.ts";
import { expect, git, test, toSize, violations } from "./workspace.ts";

const boxIn = (page: Page) => page.getByRole("search", { name: "Find" });
const fieldIn = (page: Page) =>
  boxIn(page).getByRole("textbox", { name: "Find" });
const counted = (page: Page, text: string) =>
  expect(boxIn(page).getByRole("status")).toHaveText(text);

/** The text that is marked as the one in front, with all of its line. */
const inFront = (page: Page) =>
  page.evaluate(() => {
    const [range] = CSS.highlights.get("found-front") ?? [];
    if (!(range instanceof Range)) return undefined;
    const row = range.startContainer.parentElement?.closest(".view-line");
    const { top, bottom } = range.getBoundingClientRect();
    const edge = row
      ?.closest('[aria-label^="Text of"], [aria-label^="Changes in"]')
      ?.getBoundingClientRect();
    return {
      found: String(range),
      line: row?.querySelector(".view-text")?.textContent,
      isSeen: !!edge && top >= edge.top && bottom <= edge.bottom,
    };
  });
const marked = (page: Page) =>
  page.evaluate(() => CSS.highlights.get("found")?.size ?? 0);

test("find_in_file: all of its lines, also those that are not drawn, and back to where the keyboard was", async ({
  ws,
}) => {
  const lines = Array.from({ length: 3_000 }, (_, at) => `line ${at + 1}`);
  lines[1_499] = "a Needle and a needle";
  const { desk } = await onBranch(ws, async (main) => {
    await put(main, "long.txt", `${lines.join("\n")}\n`);
    await git(main, "add", "long.txt");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Files").click();
  await fileOf(page, "long.txt").dblclick();
  const text = page.getByRole("region", { name: "Text of long.txt" });
  await text.focus();

  await page.keyboard.press("Meta+f");
  await expect(fieldIn(page)).toBeFocused();
  // Nothing is looked for yet, and nothing is said about it.
  await counted(page, "");
  await page.keyboard.type("needle");
  await counted(page, "1 of 2");
  await expect
    .poll(() => inFront(page))
    .toEqual({ found: "Needle", line: lines[1_499], isSeen: true });
  expect(await marked(page)).toBe(2);
  await page.keyboard.press("Enter");
  await counted(page, "2 of 2");
  await expect.poll(async () => (await inFront(page))?.found).toBe("needle");
  // After the last one comes the first, and back again.
  await page.keyboard.press("Enter");
  await counted(page, "1 of 2");
  await page.keyboard.press("Shift+Enter");
  await counted(page, "2 of 2");

  // Far away from there, and only one of them is right.
  await page.keyboard.press("Meta+a");
  await page.keyboard.type("line 3000");
  await counted(page, "1 of 1");
  await expect.poll(async () => (await inFront(page))?.isSeen).toBe(true);
  await page.keyboard.press("Meta+a");
  await page.keyboard.type("not in there");
  await counted(page, "Not found");
  expect(await marked(page)).toBe(0);

  expect(await violations(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(boxIn(page)).toHaveCount(0);
  await expect(text).toBeFocused();

  // It is there again with what was looked for, or with what is selected.
  await page.keyboard.press("Meta+f");
  await expect(fieldIn(page)).toHaveValue("not in there");
  await page.keyboard.press("Escape");
  // Its words are at the start of it.
  const position = { x: 12, y: 8 };
  const word = text.locator(".view-text", { hasText: "line" }).first();
  await word.dblclick({ position });
  await page.keyboard.press("Meta+f");
  await expect(fieldIn(page)).toHaveValue("line");
});

test("find_in_change: what is gone and what is new, and the marks go on with the next file", async ({
  ws,
}) => {
  const { desk, made } = await onBranch(ws, async (main) => {
    await put(main, "a.txt", "one apple\ntwo\n");
    await put(main, "b.txt", "three\n");
    await git(main, "add", "a.txt", "b.txt");
    await git(main, "commit", "-q", "-m", "Second");
  });
  const { page } = desk;
  await put(made, "a.txt", "one pear, no apple\ntwo\n");
  await put(made, "b.txt", "three apples\n");
  await toSize(ws, 1440, 900);
  await toggle(desk);
  await partOf(page, "Changes").click();
  await changeOf(page, "a.txt").click();
  await expect(
    page.getByRole("region", { name: "Changes in a.txt" }),
  ).toBeVisible();
  await page.keyboard.press("Meta+f");
  await page.keyboard.type("apple");
  await counted(page, "1 of 2");
  expect((await inFront(page))?.line).toBe("one apple");
  await page.keyboard.press("ArrowDown");
  await counted(page, "2 of 2");
  expect((await inFront(page))?.line).toBe("one pear, no apple");
  await page.keyboard.press("Escape");
  await expect(
    drawerOf(page).getByRole("listbox", { name: "Changed files" }),
  ).toBeFocused();
  expect(await marked(page)).toBe(0);
});

test("find_in_terminal: from the newest up, and what is typed next goes to the terminal", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await desk.terminalBy("Meta+t");
  const terminal = desk.terminal("Terminal 1");
  await desk.type("seq -f 'row %g of it' 1 300");
  await desk.reads(/row 300 of it/);

  await page.keyboard.press("Meta+f");
  await expect(fieldIn(page)).toBeFocused();
  await page.keyboard.type("row 2");
  // 2, 20 to 29 and 200 to 299.
  await counted(page, "111 of 111");
  await page.keyboard.press("Enter");
  await counted(page, "110 of 111");
  await page.keyboard.press("Meta+g");
  await counted(page, "109 of 111");
  await page.keyboard.press("Shift+Meta+g");
  await counted(page, "110 of 111");
  // Up from the first one is the last one.
  await page.keyboard.press("Meta+a");
  await page.keyboard.type("row 2 ");
  await counted(page, "1 of 1");
  await desk.reads(/row 2 of it/, terminal);

  await page.keyboard.press("Escape");
  await expect(terminal.locator("textarea")).toBeFocused();
  await desk.type("echo it is $((40 + 2))");
  await desk.reads(/it is 42/);
});

test("find_where_the_keyboard_is: one of two panes, and the search for everything where there is nothing to read", async ({
  ws,
}) => {
  const desk = await Desk.open(ws);
  const { page } = desk;
  await desk.terminalBy("Meta+d");
  await page.keyboard.press("Meta+f");
  await expect(fieldIn(page)).toBeFocused();
  const boxOf = (panel: string) =>
    desk.panels.filter({ has: page.locator(panel) }).getByRole("search");
  await expect(boxOf(".terminal-pane")).toHaveCount(1);
  await page.keyboard.press("Escape");

  // The field for a message belongs to the conversation above it.
  await page.getByRole("textbox", { name: /^Message/ }).click();
  await page.keyboard.press("Meta+f");
  await expect(boxOf(".log")).toHaveCount(1);
  await expect(boxOf(".terminal-pane")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("textbox", { name: /^Message/ })).toBeFocused();

  await page.evaluate(() => {
    location.hash = "#/home";
  });
  await expect(desk.tabs).toHaveCount(0);
  await page.keyboard.press("Meta+f");
  await expect(page.getByRole("combobox", { name: /Search/ })).toBeFocused();
});
